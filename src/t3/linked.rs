// T3 outside-agent MCP access (https://t3.codes/docs/outside-agents).
// Connects to one or more T3 hosts over MCP with OAuth tokens saved in
// PiHome's settings (or optional PIHOME_T3_MCP_URL / PIHOME_T3_TOKEN_FILE),
// and includes each host's reachable linked environments.
use super::*;
use crate::settings::T3Endpoint;
use serde_json::json;
use std::{
    collections::HashMap,
    sync::{Mutex, OnceLock},
    time::{Duration, Instant},
};

const MCP_PROTOCOL_VERSION: &str = "2025-06-18";

struct McpSession {
    id: String,
    protocol_version: String,
}

fn session_cache() -> &'static Mutex<HashMap<(String, String), McpSession>> {
    static CACHE: OnceLock<Mutex<HashMap<(String, String), McpSession>>> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(HashMap::new()))
}

pub struct PendingOAuth {
    pub mcp_url: String,
    pub resource: String,
    pub token_endpoint: String,
    pub redirect_uri: String,
    pub client_id: String,
    pub verifier: String,
    pub state: String,
    pub started: Instant,
}

fn base64url(bytes: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let b0 = chunk[0] as u32;
        let b1 = *chunk.get(1).unwrap_or(&0) as u32;
        let b2 = *chunk.get(2).unwrap_or(&0) as u32;
        let n = (b0 << 16) | (b1 << 8) | b2;
        out.push(TABLE[((n >> 18) & 63) as usize] as char);
        out.push(TABLE[((n >> 12) & 63) as usize] as char);
        if chunk.len() > 1 {
            out.push(TABLE[((n >> 6) & 63) as usize] as char);
        }
        if chunk.len() > 2 {
            out.push(TABLE[(n & 63) as usize] as char);
        }
    }
    out
}

fn random_hex(len_bytes: usize) -> String {
    let mut bytes = vec![0u8; len_bytes];
    getrandom::fill(&mut bytes).expect("OS random source");
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn pkce_challenge(verifier: &str) -> String {
    base64url(&openssl::sha::sha256(verifier.as_bytes()))
}

fn allowed_url(url: &url::Url) -> bool {
    (url.scheme() == "https"
        || (url.scheme() == "http"
            && matches!(url.host_str(), Some("localhost" | "127.0.0.1" | "[::1]"))))
        && url.host().is_some()
        && url.username().is_empty()
        && url.password().is_none()
}

pub fn normalize_mcp_url(raw: &str) -> std::result::Result<String, &'static str> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err("Enter a T3 MCP URL");
    }
    let mut url = url::Url::parse(trimmed).map_err(|_| "Invalid T3 MCP URL")?;
    if !allowed_url(&url) || url.query().is_some() || url.fragment().is_some() {
        return Err("Use an HTTPS or localhost T3 MCP URL");
    }
    if url.path().is_empty() || url.path() == "/" {
        url.set_path("/mcp");
    }
    Ok(url.to_string())
}

fn curl_json(
    url: &str,
    method: Option<&str>,
    content_type: Option<&str>,
    body: Option<&[u8]>,
) -> std::result::Result<Value, &'static str> {
    let parsed = url::Url::parse(url).map_err(|_| "Invalid OAuth URL")?;
    if !allowed_url(&parsed) {
        return Err("Untrusted OAuth URL");
    }
    let mut cmd = Command::new("curl");
    cmd.args(["-q", "-fsS", "--max-time", "10", "-A", "PiHome/0.1"]);
    if let Some(m) = method {
        cmd.args(["-X", m]);
    }
    if let Some(ct) = content_type {
        cmd.args(["-H", &format!("Content-Type: {ct}")]);
    }
    let _temp;
    if let Some(bytes) = body {
        let mut file = tempfile::NamedTempFile::new().map_err(|_| "Temp file failed")?;
        file.write_all(bytes).map_err(|_| "Temp write failed")?;
        cmd.args(["--data-binary", &format!("@{}", file.path().display())]);
        _temp = Some(file);
    }
    let out = cmd
        .arg(parsed.as_str())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .output()
        .map_err(|_| "Could not reach T3 host")?;
    if !out.status.success() {
        return Err("T3 OAuth request failed");
    }
    serde_json::from_slice(&out.stdout).map_err(|_| "Invalid T3 OAuth response")
}

pub fn oauth_start(
    raw_url: &str,
    redirect_uri: &str,
) -> std::result::Result<(String, PendingOAuth), &'static str> {
    let mcp_url = normalize_mcp_url(raw_url)?;
    let redirect = url::Url::parse(redirect_uri).map_err(|_| "Invalid callback URL")?;
    if !allowed_url(&redirect) {
        return Err("T3 OAuth requires HTTPS on Pi or localhost preview");
    }
    let parsed_mcp = url::Url::parse(&mcp_url).map_err(|_| "Invalid T3 MCP URL")?;
    let origin = parsed_mcp.origin().ascii_serialization();

    let (resource, auth_origin) = match curl_json(
        &format!("{origin}/.well-known/oauth-protected-resource"),
        None,
        None,
        None,
    ) {
        Ok(meta) => {
            let res = meta["resource"].as_str().unwrap_or(&mcp_url).to_owned();
            let server = meta["authorization_servers"]
                .as_array()
                .and_then(|a| a.first())
                .and_then(Value::as_str)
                .unwrap_or(&origin)
                .trim_end_matches('/')
                .to_owned();
            (res, server)
        }
        Err(_) => (mcp_url.clone(), origin),
    };

    let auth_meta = curl_json(
        &format!("{auth_origin}/.well-known/oauth-authorization-server"),
        None,
        None,
        None,
    )
    .map_err(|_| "Could not read T3 OAuth metadata")?;
    let authorization_endpoint = auth_meta["authorization_endpoint"]
        .as_str()
        .ok_or("Missing T3 authorization endpoint")?;
    let token_endpoint = auth_meta["token_endpoint"]
        .as_str()
        .ok_or("Missing T3 token endpoint")?
        .to_owned();
    let registration_endpoint = auth_meta["registration_endpoint"]
        .as_str()
        .ok_or("Missing T3 registration endpoint")?;

    let reg_body = serde_json::to_vec(&json!({
        "client_name": "PiHome",
        "redirect_uris": [redirect_uri],
        "grant_types": ["authorization_code"],
        "response_types": ["code"],
        "token_endpoint_auth_method": "none",
    }))
    .map_err(|_| "Registration encoding failed")?;
    let reg = curl_json(
        registration_endpoint,
        Some("POST"),
        Some("application/json"),
        Some(&reg_body),
    )
    .map_err(|_| "Could not register PiHome with T3")?;
    let client_id = reg["client_id"]
        .as_str()
        .filter(|s| !s.is_empty())
        .ok_or("Missing T3 client_id")?
        .to_owned();

    let verifier = random_hex(32);
    let state = random_hex(16);
    let challenge = pkce_challenge(&verifier);

    let mut authorize =
        url::Url::parse(authorization_endpoint).map_err(|_| "Invalid authorization URL")?;
    if !allowed_url(&authorize) {
        return Err("Untrusted authorization URL");
    }
    authorize
        .query_pairs_mut()
        .append_pair("response_type", "code")
        .append_pair("client_id", &client_id)
        .append_pair("redirect_uri", redirect_uri)
        .append_pair("scope", "orchestration:read orchestration:operate")
        .append_pair("state", &state)
        .append_pair("code_challenge", &challenge)
        .append_pair("code_challenge_method", "S256")
        .append_pair("resource", &resource);

    let pending = PendingOAuth {
        mcp_url,
        resource,
        token_endpoint,
        redirect_uri: redirect_uri.to_owned(),
        client_id,
        verifier,
        state,
        started: Instant::now(),
    };
    Ok((authorize.to_string(), pending))
}

pub fn oauth_finish(
    pending: &PendingOAuth,
    code: &str,
    state: &str,
) -> std::result::Result<T3Endpoint, &'static str> {
    if pending.started.elapsed() > Duration::from_secs(300) {
        return Err("T3 sign-in expired");
    }
    if state.is_empty() || state != pending.state || code.is_empty() {
        return Err("Invalid T3 sign-in state");
    }
    let form = url::form_urlencoded::Serializer::new(String::new())
        .append_pair("grant_type", "authorization_code")
        .append_pair("code", code)
        .append_pair("redirect_uri", &pending.redirect_uri)
        .append_pair("client_id", &pending.client_id)
        .append_pair("code_verifier", &pending.verifier)
        .append_pair("resource", &pending.resource)
        .finish();
    let token_resp = curl_json(
        &pending.token_endpoint,
        Some("POST"),
        Some("application/x-www-form-urlencoded"),
        Some(form.as_bytes()),
    )
    .map_err(|_| "Could not exchange T3 authorization code")?;
    let token = token_resp["access_token"]
        .as_str()
        .filter(|s| !s.is_empty() && s.bytes().all(|b| b.is_ascii_graphic()))
        .ok_or("Missing T3 access token")?
        .to_owned();
    let fallback_label = url::Url::parse(&pending.mcp_url)
        .ok()
        .and_then(|u| u.host_str().map(str::to_owned))
        .unwrap_or_else(|| "T3 host".into());
    let label = host_label(&pending.mcp_url, &token).unwrap_or(fallback_label);
    Ok(T3Endpoint {
        url: pending.mcp_url.clone(),
        label: label.chars().take(80).collect(),
        token,
    })
}

pub(super) fn env_endpoint() -> Option<T3Endpoint> {
    let url = normalize_mcp_url(&env::var("PIHOME_T3_MCP_URL").ok()?).ok()?;
    let token = std::fs::read_to_string(env::var_os("PIHOME_T3_TOKEN_FILE")?)
        .ok()?
        .trim()
        .to_owned();
    if token.is_empty() || !token.bytes().all(|b| b.is_ascii_graphic()) {
        return None;
    }
    let label = url::Url::parse(&url)
        .ok()
        .and_then(|u| u.host_str().map(str::to_owned))
        .unwrap_or_else(|| "T3 host".into());
    Some(T3Endpoint { url, label, token })
}

fn parse_header(headers: &str, name: &str) -> Option<String> {
    headers.lines().rev().find_map(|line| {
        let (k, v) = line.split_once(':')?;
        if k.trim().eq_ignore_ascii_case(name) {
            let value = v.trim();
            if !value.is_empty() && !value.contains(['\r', '\n']) {
                return Some(value.to_owned());
            }
        }
        None
    })
}

fn post_mcp(
    endpoint: &url::Url,
    token: &str,
    session: Option<&McpSession>,
    body: &Value,
) -> Result<(String, String)> {
    let mut body_file = tempfile::NamedTempFile::new()?;
    serde_json::to_writer(&mut body_file, body)?;
    let header_file = tempfile::NamedTempFile::new()?;
    let mut child = Command::new("curl")
        .args([
            "-q",
            "-fsS",
            "--max-time",
            "6",
            "-D",
        ])
        .arg(header_file.path())
        .args([
            "-H",
            "@-",
            "-H",
            "Content-Type: application/json",
            "-H",
            "Accept: application/json, text/event-stream",
            "--data-binary",
        ])
        .arg(format!("@{}", body_file.path().display()))
        .arg(endpoint.as_str())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()?;
    {
        let mut stdin = child.stdin.take().unwrap();
        writeln!(stdin, "Authorization: Bearer {token}")?;
        if let Some(s) = session {
            writeln!(stdin, "Mcp-Session-Id: {}", s.id)?;
            writeln!(stdin, "Mcp-Protocol-Version: {}", s.protocol_version)?;
        }
    }
    let out = child.wait_with_output()?;
    if !out.status.success() {
        return Err("MCP unavailable".into());
    }
    let headers = std::fs::read_to_string(header_file.path()).unwrap_or_default();
    let body = String::from_utf8(out.stdout)?;
    Ok((headers, body))
}

fn initialize(endpoint: &url::Url, token: &str) -> Result<McpSession> {
    let body = json!({
        "jsonrpc": "2.0",
        "id": 1,
        "method": "initialize",
        "params": {
            "protocolVersion": MCP_PROTOCOL_VERSION,
            "capabilities": {},
            "clientInfo": {
                "name": "PiHome",
                "version": env!("CARGO_PKG_VERSION"),
            },
        },
    });
    let (headers, resp_body) = post_mcp(endpoint, token, None, &body)?;
    let data = resp_body
        .lines()
        .find_map(|l| l.strip_prefix("data:"))
        .unwrap_or(&resp_body);
    let v: Value = serde_json::from_str(data)?;
    if v["result"].is_null() {
        return Err("MCP initialize failed".into());
    }
    let id = parse_header(&headers, "mcp-session-id").ok_or("Missing Mcp-Session-Id")?;
    let protocol_version = parse_header(&headers, "mcp-protocol-version")
        .or_else(|| v["result"]["protocolVersion"].as_str().map(str::to_owned))
        .unwrap_or_else(|| MCP_PROTOCOL_VERSION.into());
    Ok(McpSession {
        id,
        protocol_version,
    })
}

fn call_once(
    endpoint: &url::Url,
    token: &str,
    session: &McpSession,
    name: &str,
    args: &Value,
) -> Result<Value> {
    let body = json!({"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":name,"arguments":args}});
    let (_headers, resp_body) = post_mcp(endpoint, token, Some(session), &body)?;
    let data = resp_body
        .lines()
        .find_map(|l| l.strip_prefix("data:"))
        .unwrap_or(&resp_body);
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

fn call(endpoint_url: &str, token: &str, name: &str, args: Value) -> Result<Value> {
    let endpoint = url::Url::parse(endpoint_url)?;
    if !allowed_url(&endpoint) {
        return Err("Expected HTTPS or loopback MCP endpoint".into());
    }
    let token = token.trim();
    if token.is_empty() || token.contains(['\r', '\n']) {
        return Err("Invalid token".into());
    }
    let key = (endpoint_url.to_owned(), token.to_owned());
    let cached = session_cache()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .get(&key)
        .map(|s| McpSession {
            id: s.id.clone(),
            protocol_version: s.protocol_version.clone(),
        });
    if let Some(session) = cached {
        if let Ok(result) = call_once(&endpoint, token, &session, name, &args) {
            return Ok(result);
        }
        session_cache()
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(&key);
    }
    let session = initialize(&endpoint, token)?;
    let result = call_once(&endpoint, token, &session, name, &args)?;
    session_cache()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .insert(key, session);
    Ok(result)
}

fn host_label(endpoint: &str, token: &str) -> Option<String> {
    call(endpoint, token, "t3_environment_read", json!({}))
        .ok()
        .and_then(|v| {
            v["label"]
                .as_str()
                .filter(|s| !s.trim().is_empty())
                .map(|s| s.trim().to_owned())
        })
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

fn sessions_from_endpoint(endpoint: &T3Endpoint) -> Result<Vec<Session>> {
    let mut sessions = vec![];
    let links = call(&endpoint.url, &endpoint.token, "t3_environment_links", json!({}))?;
    let label = host_label(&endpoint.url, &endpoint.token)
        .filter(|s| !s.is_empty())
        .or_else(|| (!endpoint.label.is_empty()).then(|| endpoint.label.clone()))
        .unwrap_or_else(|| "T3 host".into());
    // The endpoint's own machine isn't included in its list of peers.
    let host = json!({"environmentId":links["environmentId"],"label":label,"status":"reachable"});
    for link in std::iter::once(&host).chain(links["links"].as_array().ok_or("No links")?) {
        if link["status"] != "reachable" {
            continue;
        }
        let env = link["environmentId"].as_str().ok_or("No device")?;
        let mut cursor = 0;
        while let Ok(page) = call(
            &endpoint.url,
            &endpoint.token,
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
                        endpoint: Some(endpoint.url.clone()),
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

pub(super) fn sessions(configured: &[T3Endpoint]) -> Result<Vec<Session>> {
    let mut all: Vec<T3Endpoint> = configured
        .iter()
        .filter(|e| !e.token.is_empty())
        .cloned()
        .collect();
    if let Some(env_ep) = env_endpoint() {
        if !all.iter().any(|e| e.url == env_ep.url) {
            all.push(env_ep);
        }
    }
    if all.is_empty() {
        return Err("No MCP endpoints".into());
    }
    let mut sessions = vec![];
    let mut any_ok = false;
    let mut last_err = None;
    for ep in &all {
        match sessions_from_endpoint(ep) {
            Ok(found) => {
                any_ok = true;
                for s in found {
                    if !sessions
                        .iter()
                        .any(|existing: &Session| existing.id == s.id && existing.environment == s.environment)
                    {
                        sessions.push(s);
                    }
                }
            }
            Err(e) => last_err = Some(e),
        }
    }
    if any_ok {
        Ok(sessions)
    } else {
        Err(last_err.unwrap_or_else(|| "MCP unavailable".into()))
    }
}

pub(super) fn read(s: &mut Session, token: &str) -> Result<Chat> {
    let endpoint = s.endpoint.as_deref().ok_or("Missing endpoint")?;
    let args =
        json!({"environmentId":s.environment,"threadId":s.id,"limit":100,"maxCharsPerItem":20000});
    let v = call(endpoint, token, "t3_thread_read", args.clone())?;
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
        let items = call(endpoint, token, "t3_thread_read", activity)?;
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

pub(super) fn answer(s: &Session, token: &str, id: &str, text: &str) -> Result<()> {
    let endpoint = s.endpoint.as_deref().ok_or("Missing endpoint")?;
    if read(&mut s.clone(), token)?
        .question
        .as_ref()
        .map(|q| q.id.as_str())
        != Some(id)
    {
        return Err("Question changed".into());
    }
    call(
        endpoint,
        token,
        "t3_thread_send",
        json!({"environmentId":s.environment,"threadId":s.id,"message":text}),
    )?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalizes_mcp_urls_and_rejects_plain_remote_http() {
        assert_eq!(
            normalize_mcp_url("https://prod-abc.t3coderelay.com").unwrap(),
            "https://prod-abc.t3coderelay.com/mcp"
        );
        assert_eq!(
            normalize_mcp_url("https://prod-abc.t3coderelay.com/mcp").unwrap(),
            "https://prod-abc.t3coderelay.com/mcp"
        );
        assert_eq!(
            normalize_mcp_url("http://127.0.0.1:3773").unwrap(),
            "http://127.0.0.1:3773/mcp"
        );
        assert!(normalize_mcp_url("http://192.168.1.10:3773/mcp").is_err());
        assert!(normalize_mcp_url("https://user:pass@example.com/mcp").is_err());
    }

    #[test]
    fn pkce_challenge_matches_rfc7636_vector() {
        // RFC 7636 Appendix B test vector
        assert_eq!(
            pkce_challenge("dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk"),
            "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM"
        );
    }

    #[test]
    fn parses_mcp_session_headers_case_insensitively() {
        let headers = "HTTP/2 200\r\ncontent-type: application/json\r\nMCP-Session-Id: abc-123\r\nmcp-protocol-version: 2025-06-18\r\n\r\n";
        assert_eq!(
            parse_header(headers, "mcp-session-id").as_deref(),
            Some("abc-123")
        );
        assert_eq!(
            parse_header(headers, "mcp-protocol-version").as_deref(),
            Some("2025-06-18")
        );
    }

    #[test]
    fn call_initializes_session_reuses_it_and_reinitializes_on_expiry() {
        use std::io::{BufRead, BufReader, Read};
        use std::net::TcpListener;

        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let server = thread::spawn(move || {
            let mut active_session = String::new();
            let mut init_count = 0usize;
            for step in 0..5 {
                let (mut stream, _) = listener.accept().unwrap();
                let mut reader = BufReader::new(stream.try_clone().unwrap());
                let mut req_line = String::new();
                reader.read_line(&mut req_line).unwrap();
                let mut content_len = 0usize;
                let mut session_hdr = None;
                loop {
                    let mut line = String::new();
                    reader.read_line(&mut line).unwrap();
                    if line == "\r\n" || line.is_empty() {
                        break;
                    }
                    if let Some((k, v)) = line.split_once(':') {
                        if k.eq_ignore_ascii_case("content-length") {
                            content_len = v.trim().parse().unwrap_or(0);
                        } else if k.eq_ignore_ascii_case("mcp-session-id") {
                            session_hdr = Some(v.trim().to_owned());
                        }
                    }
                }
                let mut body = vec![0u8; content_len];
                reader.read_exact(&mut body).unwrap();
                let req: Value = serde_json::from_slice(&body).unwrap();
                let method = req["method"].as_str().unwrap_or("");

                if method == "initialize" {
                    init_count += 1;
                    active_session = format!("sess-{init_count}");
                    let resp = json!({
                        "jsonrpc": "2.0",
                        "id": 1,
                        "result": {"protocolVersion": "2025-06-18", "capabilities": {}}
                    })
                    .to_string();
                    let wire = format!(
                        "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nMcp-Session-Id: {active_session}\r\nMcp-Protocol-Version: 2025-06-18\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{resp}",
                        resp.len()
                    );
                    stream.write_all(wire.as_bytes()).unwrap();
                } else if step == 2 {
                    // Simulate expired session on the third request so call() must re-initialize.
                    let resp = r#"{"jsonrpc":"2.0","id":1,"error":{"code":-32600,"message":"Session expired"}}"#;
                    let wire = format!(
                        "HTTP/1.1 400 Bad Request\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{resp}",
                        resp.len()
                    );
                    stream.write_all(wire.as_bytes()).unwrap();
                } else if session_hdr.as_deref() == Some(active_session.as_str()) {
                    let resp = json!({
                        "jsonrpc": "2.0",
                        "id": 1,
                        "result": {"structuredContent": {"ok": true, "session": active_session}, "isError": false}
                    })
                    .to_string();
                    let wire = format!(
                        "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{resp}",
                        resp.len()
                    );
                    stream.write_all(wire.as_bytes()).unwrap();
                } else {
                    let resp = r#"{"jsonrpc":"2.0","id":1,"error":{"code":-32600,"message":"MCP-Session-Id header is required"}}"#;
                    let wire = format!(
                        "HTTP/1.1 400 Bad Request\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{resp}",
                        resp.len()
                    );
                    stream.write_all(wire.as_bytes()).unwrap();
                }
            }
            init_count
        });

        let url = format!("http://{addr}/mcp");
        let first = call(&url, "test-token", "t3_environment_links", json!({})).unwrap();
        assert_eq!(first["session"], "sess-1");

        // Second call hits simulated expiry on sess-1, re-initializes to sess-2, and succeeds.
        let second = call(&url, "test-token", "t3_environment_links", json!({})).unwrap();
        assert_eq!(second["session"], "sess-2");

        assert_eq!(server.join().unwrap(), 2);
    }
}
