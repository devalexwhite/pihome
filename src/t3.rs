// T3's CLI is project-scoped. Use its v2 read model for a single snapshot
// across projects, and leave all writes to the running T3 service.
use crate::{
    dashboard::t3::{Action, Chat, Question, Reply, Session, State},
    settings::T3Endpoint,
};
use rusqlite::{Connection, OpenFlags};
use serde_json::Value;
use std::{
    env,
    io::Write,
    path::PathBuf,
    process::{Command, Stdio},
    sync::mpsc,
    thread,
};

pub use linked::{oauth_finish, oauth_start, PendingOAuth};

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

enum Job {
    Action(Action),
    Endpoints(Vec<T3Endpoint>),
}

pub struct Host {
    jobs: mpsc::Sender<Job>,
    replies: mpsc::Receiver<Reply>,
    endpoints: Vec<T3Endpoint>,
}
impl Host {
    pub fn new(initial: Vec<T3Endpoint>) -> Self {
        let (jobs, rx) = mpsc::channel();
        let (tx, replies) = mpsc::channel();
        let mut worker_endpoints = initial.clone();
        thread::spawn(move || {
            let mut device = String::new();
            for job in rx {
                let job = match job {
                    Job::Endpoints(next) => {
                        worker_endpoints = next;
                        continue;
                    }
                    Job::Action(action) => action,
                };
                let has_remote = worker_endpoints.iter().any(|e| !e.token.is_empty())
                    || linked::env_endpoint().is_some();
                let reply = match job {
                    Action::Install => Reply::Installed(install().is_ok()),
                    _ if executable().is_none() && !has_remote => Reply::Missing,
                    Action::List => {
                        if device.is_empty() {
                            device = cli(&["environment", "name"], None)
                                .unwrap_or_default()
                                .trim()
                                .trim_end_matches(" (the machine name)")
                                .to_owned();
                            if device.is_empty() {
                                device = std::fs::read_to_string("/etc/hostname")
                                    .unwrap_or_default()
                                    .trim()
                                    .to_owned();
                            }
                        }
                        Reply::List(list(&device, &worker_endpoints).ok())
                    }
                    Action::Read(mut s) => {
                        let chat = read(&mut s, &worker_endpoints).ok();
                        Reply::Chat(s, chat)
                    }
                    Action::Answer(s, id, text) => {
                        Reply::Answered(s.clone(), answer(&s, &id, &text, &worker_endpoints).is_ok())
                    }
                };
                if tx.send(reply).is_err() {
                    break;
                }
            }
        });
        Self {
            jobs,
            replies,
            endpoints: initial,
        }
    }
    pub fn sync(&mut self, module: &mut crate::dashboard::t3::Module, endpoints: &[T3Endpoint]) {
        if self.endpoints != endpoints {
            self.endpoints = endpoints.to_vec();
            let _ = self.jobs.send(Job::Endpoints(self.endpoints.clone()));
        }
        for reply in self.replies.try_iter() {
            module.receive(reply)
        }
        if let Some(job) = module.request() {
            let _ = self.jobs.send(Job::Action(job));
        }
    }
}

fn executable() -> Option<PathBuf> {
    let mut dirs: Vec<_> = env::split_paths(&env::var_os("PATH").unwrap_or_default()).collect();
    if let Some(home) = env::var_os("HOME") {
        dirs.push(PathBuf::from(home).join(".local/bin"))
    }
    dirs.into_iter()
        .filter(|p| p.is_absolute())
        .map(|p| p.join("t3"))
        .find(|p| p.is_file())
}
fn cli(args: &[&str], input: Option<&str>) -> Result<String> {
    let mut child = Command::new("timeout")
        .arg("15")
        .arg(executable().ok_or("Missing T3")?)
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()?;
    if let Some(input) = input {
        child.stdin.take().unwrap().write_all(input.as_bytes())?
    }
    let out = child.wait_with_output()?;
    if !out.status.success() {
        return Err("T3 unavailable".into());
    }
    Ok(String::from_utf8(out.stdout)?)
}
fn install() -> Result<()> {
    let script = Command::new("curl")
        .args([
            "-q",
            "-fsSL",
            "--proto",
            "=https",
            "--max-time",
            "45",
            "https://t3.codes/install.sh",
        ])
        .output()?;
    if !script.status.success() {
        return Err("Download failed".into());
    }
    let mut file = tempfile::NamedTempFile::new()?;
    file.write_all(&script.stdout)?;
    if !Command::new("timeout")
        .args(["180", "sh"])
        .arg(file.path())
        .stdin(Stdio::null())
        .status()?
        .success()
    {
        return Err("Installation failed".into());
    }
    cli(&["--version"], None)?;
    Ok(())
}
fn db() -> Result<Connection> {
    let home = env::var_os("T3CODE_HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(env::var_os("HOME").unwrap_or_default()).join(".t3"));
    Ok(Connection::open_with_flags(
        home.join("userdata/statev2.sqlite"),
        OpenFlags::SQLITE_OPEN_READ_ONLY,
    )?)
}
fn token_for(endpoint_url: &str, endpoints: &[T3Endpoint]) -> Option<String> {
    endpoints
        .iter()
        .find(|e| e.url == endpoint_url && !e.token.is_empty())
        .map(|e| e.token.clone())
        .or_else(|| {
            linked::env_endpoint()
                .filter(|e| e.url == endpoint_url)
                .map(|e| e.token)
        })
}

fn list(device: &str, endpoints: &[T3Endpoint]) -> Result<Vec<Session>> {
    let local = local_sessions(device);
    let mut sessions = match (local, linked::sessions(endpoints)) {
        (Ok(mut local), Ok(remote)) => {
            for s in remote {
                if !local.iter().any(|existing| existing.id == s.id) {
                    local.push(s);
                }
            }
            local
        }
        (Ok(local), Err(_)) => local,
        (Err(_), Ok(remote)) => remote,
        (Err(e), Err(_)) => return Err(e),
    };
    sessions.sort_by_key(|s| s.state);
    Ok(sessions)
}

const SESSION_QUERY: &str = "SELECT t.thread_id,t.title,r.status,json_extract(t.payload_json,'$.pullRequests'),
        EXISTS(SELECT 1 FROM orchestration_v2_projection_runtime_requests q WHERE q.thread_id=t.thread_id AND q.resolved_at IS NULL AND q.status NOT IN ('resolved','cancelled','failed'))
        FROM orchestration_v2_projection_threads t
        JOIN orchestration_v2_projection_runs r ON r.run_id=(SELECT run_id FROM orchestration_v2_projection_runs WHERE thread_id=t.thread_id ORDER BY ordinal DESC LIMIT 1)
        WHERE t.archived_at IS NULL AND t.deleted_at IS NULL AND json_extract(t.payload_json,'$.settledAt') IS NULL
        AND json_extract(t.payload_json,'$.movedTo') IS NULL";

fn session(row: &rusqlite::Row, device: &str) -> rusqlite::Result<Session> {
    let prs: Value =
        serde_json::from_str(row.get_ref(3)?.as_str_or_null()?.unwrap_or("[]")).unwrap_or_default();
    let pr = prs
        .as_array()
        .and_then(|a| {
            a.iter()
                .find(|p| !matches!(p["snapshot"]["state"].as_str(), Some("merged" | "closed")))
        })
        .and_then(|p| p["number"].as_u64());

    Ok(Session {
        id: row.get(0)?,
        title: row.get(1)?,
        device: device.into(),
        state: State::classify(row.get_ref(2)?.as_str()?, row.get(4)?, pr).unwrap_or(State::Idle),
        pr,
        environment: None,
        endpoint: None,
    })
}

fn local_sessions(device: &str) -> Result<Vec<Session>> {
    let db = db()?;
    let mut stmt = db.prepare(&format!("{SESSION_QUERY} ORDER BY t.updated_at DESC"))?;
    let mut sessions = vec![];
    let mut rows = stmt.query([])?;
    while let Some(row) = rows.next()? {
        let s = session(row, device)?;
        if s.state != State::Idle {
            sessions.push(s);
        }
    }
    Ok(sessions)
}
fn read(s: &mut Session, endpoints: &[T3Endpoint]) -> Result<Chat> {
    if let Some(url) = s.endpoint.as_deref() {
        let token = token_for(url, endpoints).ok_or("Missing T3 token")?;
        return linked::read(s, &token);
    }
    let db = db()?;
    let db = db.unchecked_transaction()?;
    let current = db.query_row(
        &format!("{SESSION_QUERY} AND t.thread_id=?"),
        [&s.id],
        |row| session(row, &s.device),
    );
    match current {
        Ok(current) => *s = current,
        Err(rusqlite::Error::QueryReturnedNoRows) => s.state = State::Idle,
        Err(e) => return Err(e.into()),
    }
    let mut stmt=db.prepare("SELECT role,json_extract(payload_json,'$.text') FROM orchestration_v2_projection_messages WHERE thread_id=? AND role IN ('user','assistant') ORDER BY created_at DESC LIMIT 100")?;
    let mut messages = stmt
        .query_map([&s.id], |r| {
            Ok((r.get::<_, String>(0)? == "user", r.get::<_, String>(1)?))
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    messages.reverse();
    Ok(Chat {
        messages,
        question: question(&db, &s.id)?,
    })
}
fn question(db: &Connection, id: &str) -> Result<Option<Question>> {
    let mut stmt=db.prepare("SELECT q.runtime_request_id,i.payload_json FROM orchestration_v2_projection_runtime_requests q
        JOIN orchestration_v2_projection_turn_items i ON i.thread_id=q.thread_id AND i.type='user_input_request' AND json_extract(i.payload_json,'$.requestId')=q.runtime_request_id
        WHERE q.thread_id=? AND q.resolved_at IS NULL AND q.status NOT IN ('resolved','cancelled','failed') AND q.kind='user_input'
        AND json_extract(q.payload_json,'$.responseCapability.type')='message'")?;
    let mut rows = stmt.query([id])?;
    let Some(row) = rows.next()? else {
        return Ok(None);
    };
    let v: Value = serde_json::from_str(row.get_ref(1)?.as_str()?)?;
    let q = Question::parse(row.get(0)?, &v);
    if rows.next()?.is_some() {
        return Ok(None);
    }
    Ok(q)
}
fn answer(s: &Session, id: &str, text: &str, endpoints: &[T3Endpoint]) -> Result<()> {
    if text.trim().is_empty() {
        return Err("Empty answer".into());
    }
    if let Some(url) = s.endpoint.as_deref() {
        let token = token_for(url, endpoints).ok_or("Missing T3 token")?;
        return linked::answer(s, &token, id, text);
    }
    // Revalidate immediately before sending. A normal send to an idle
    // thread would start a new turn.
    if question(&db()?, &s.id)?.as_ref().map(|q| q.id.as_str()) != Some(id) {
        return Err("Question changed".into());
    }
    cli(&["thread", "send", &s.id, "-"], Some(text))?;
    Ok(())
}
mod linked;
