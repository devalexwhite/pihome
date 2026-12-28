// Optional external MCP access. T3 Connect sign-in alone does not authorize
// an outside application to read other machines.
use super::*;
use serde_json::json;

fn call(name: &str, args: Value) -> Result<Value> {
    let endpoint = url::Url::parse(&env::var("PIHOME_T3_MCP_URL")?)?;
    if endpoint.scheme() != "https"
        && !(endpoint.scheme() == "http"
            && matches!(
                endpoint.host_str(),
                Some("localhost" | "127.0.0.1" | "[::1]")
            ))
    {
        return Err("Expected HTTPS or loopback MCP endpoint".into());
    }
    let token =
        std::fs::read_to_string(env::var_os("PIHOME_T3_TOKEN_FILE").ok_or("No MCP access")?)?;
    let token = token.trim();
    if token.is_empty() || token.contains(['\r', '\n']) {
        return Err("Invalid token".into());
    }
    let body = json!({"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":name,"arguments":args}});
    let mut file = tempfile::NamedTempFile::new()?;
    serde_json::to_writer(&mut file, &body)?;
    let mut child = Command::new("curl")
        .args([
            "-q",
            "-fsS",
            "--max-time",
            "6",
            "-H",
            "@-",
            "-H",
            "Content-Type: application/json",
            "-H",
            "Accept: application/json, text/event-stream",
            "--data-binary",
        ])
        .arg(format!("@{}", file.path().display()))
        .arg(endpoint.as_str())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()?;
    writeln!(child.stdin.take().unwrap(), "Authorization: Bearer {token}")?;
    let out = child.wait_with_output()?;
    if !out.status.success() {
        return Err("MCP unavailable".into());
    }
    let body = String::from_utf8(out.stdout)?;
    let data = body
        .lines()
        .find_map(|l| l.strip_prefix("data:"))
        .unwrap_or(&body);
    let v: Value = serde_json::from_str(data)?;
    let result = &v["result"];
    if result.is_null() || result["isError"] == true {
        return Err("MCP error".into());
    }
    if !result["structuredContent"].is_null() {
        return Ok(result["structuredContent"].clone());
    }
    Ok(serde_json::from_str(
        result["content"][0]["text"]
            .as_str()
            .ok_or("Missing response")?,
    )?)
}
fn open_pr(t: &Value) -> Option<u64> {
    t["pullRequests"]
        .as_array()
        .and_then(|prs| {
            prs.iter()
                .find(|p| p["state"] == "open" || p["state"].is_null())
        })
        .and_then(|p| p["number"].as_u64())
}
pub(super) fn sessions() -> Result<Vec<Session>> {
    let mut sessions = vec![];
    let links = call("t3_environment_links", json!({}))?;
    // The endpoint's own machine isn't included in its list of peers.
    let host =
        json!({"environmentId":links["environmentId"],"label":"T3 host","status":"reachable"});
    for link in std::iter::once(&host).chain(links["links"].as_array().ok_or("No links")?) {
        if link["status"] != "reachable" {
            continue;
        }
        let env = link["environmentId"].as_str().ok_or("No device")?;
        let mut cursor = 0;
        while let Ok(page) = call(
            "t3_thread_list",
            json!({"environmentId":env,"allProjects":true,"settled":false,"limit":100,"cursor":cursor}),
        ) {
            for t in page["threads"].as_array().ok_or("No threads")? {
                if !t["movedTo"].is_null() {
                    continue;
                }
                let pr = open_pr(t);
                if let Some(state) = State::classify(
                    t["status"].as_str().unwrap_or(""),
                    t["waitingForInput"] == true,
                    pr,
                ) {
                    sessions.push(Session {
                        id: t["threadId"].as_str().ok_or("No id")?.into(),
                        device: link["label"].as_str().unwrap_or("—").into(),
                        title: t["title"].as_str().unwrap_or("—").into(),
                        environment: Some(env.into()),
                        pr,
                        state,
                    });
                }
            }
            let Some(next) = page["nextCursor"].as_u64().filter(|n| *n > cursor) else {
                break;
            };
            cursor = next;
        }
    }
    Ok(sessions)
}
pub(super) fn read(s: &mut Session) -> Result<Chat> {
    let args =
        json!({"environmentId":s.environment,"threadId":s.id,"limit":100,"maxCharsPerItem":20000});
    let v = call("t3_thread_read", args.clone())?;
    let thread = &v["thread"];
    if let Some(title) = thread["title"].as_str() {
        s.title = title.into();
    }
    if let Some(status) = thread["status"].as_str() {
        s.pr = open_pr(thread);
        s.state = State::classify(
            status,
            thread["pendingRequestCount"].as_u64().unwrap_or(0) > 0,
            s.pr,
        )
        .unwrap_or(State::Idle);
    }
    let messages = v["items"]
        .as_array()
        .ok_or("Missing messages")?
        .iter()
        .rev()
        .filter_map(|i| {
            let user = match i["type"].as_str()? {
                "user_message" | "user" => true,
                "assistant_message" | "assistant" => false,
                _ => return None,
            };
            Some((user, i["text"].as_str()?.into()))
        })
        .collect();
    let mut question = None;
    if let Some([id]) = v["thread"]["pendingQuestionRequestIds"]
        .as_array()
        .map(Vec::as_slice)
    {
        let mut activity = args;
        activity["view"] = json!("activity");
        let items = call("t3_thread_read", activity)?;
        if let Some(item) = items["items"].as_array().and_then(|a| {
            a.iter().find(|i| {
                i["type"] == "user_input_request"
                    && i["status"] != "completed"
                    && i["status"] != "cancelled"
            })
        }) {
            question = Question::parse(id.as_str().ok_or("No question id")?.into(), item);
        }
    }
    Ok(Chat { messages, question })
}
pub(super) fn answer(s: &Session, id: &str, text: &str) -> Result<()> {
    if read(&mut s.clone())?
        .question
        .as_ref()
        .map(|q| q.id.as_str())
        != Some(id)
    {
        return Err("Question changed".into());
    }
    call(
        "t3_thread_send",
        json!({"environmentId":s.environment,"threadId":s.id,"message":text}),
    )?;
    Ok(())
}
