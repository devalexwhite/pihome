pub mod google;
use crate::{
    dashboard::{
        landscape::Conditions,
        timeline::{Content, Event, Source},
        Dashboard,
    },
    settings::{Config, Status},
};
use chrono::{DateTime, Local, NaiveDate, TimeDelta, TimeZone};
use serde_json::Value;
use std::{
    env,
    io::Write,
    path::Path,
    process::{Command, Stdio},
    sync::mpsc::{self, Receiver, Sender},
    thread,
    time::Duration,
};

type Result<T> = std::result::Result<T, &'static str>;

pub fn get(url: &str, token: Option<&str>) -> Result<Vec<u8>> {
    let mut cmd = Command::new("curl");
    cmd.args([
        "-q",
        "-fs",
        "--globoff",
        "--proto",
        "=https",
        "--max-time",
        "12",
        "--max-filesize",
        "4194304",
        "-A",
        "PiHome/0.1",
    ]);
    if token.is_some() {
        cmd.args(["--header", "@-"]).stdin(Stdio::piped());
    } else {
        cmd.args(["-L", "--max-redirs", "4"]);
    }
    let mut child = cmd
        .args(["--", url])
        .stdout(Stdio::piped())
        .spawn()
        .map_err(|_| "Install curl")?;
    if let Some(token) = token {
        let _ = writeln!(child.stdin.take().unwrap(), "Authorization: Bearer {token}");
    }
    let output = child.wait_with_output().map_err(|_| "Request failed")?;
    output
        .status
        .success()
        .then_some(output.stdout)
        .ok_or("Could not fetch data")
}

fn plain(value: &str) -> String {
    if !value.contains('<') && !value.contains('&') {
        return value.to_owned();
    }
    html2text::from_read(value.as_bytes(), 62).unwrap_or_else(|_| value.to_owned())
}

fn contact(v: &Value) -> String {
    if let Some(list) = v.as_array() {
        return list
            .iter()
            .map(contact)
            .filter(|s| !s.is_empty())
            .collect::<Vec<_>>()
            .join(", ");
    }
    let name = v["name"].as_str().or(v.as_str()).unwrap_or("");
    match v["email_address"].as_str() {
        Some(addr) if name.is_empty() => addr.into(),
        Some(addr) if !addr.is_empty() => format!("{name} <{addr}>"),
        _ => name.into(),
    }
}

fn message(v: &Value) -> String {
    let mut lines = Vec::new();
    let sender = if v["sender"].is_null() {
        &v["creator"]
    } else {
        &v["sender"]
    };
    for (label, field, key) in [
        ("From", "from", ""),
        ("To", "to", "directly"),
        ("CC", "cc", "copied"),
        ("BCC", "bcc", "blindcopied"),
    ] {
        let addr = [&v[field], &v["recipients"][field], &v["addressed"][key]]
            .into_iter()
            .chain((field == "from").then_some(sender))
            .map(contact)
            .find(|s| !s.is_empty())
            .unwrap_or_else(|| "—".into());
        lines.push(format!("{label}: {addr}"));
    }
    lines.push(String::new());
    lines.push(if let Some(html) = v["content"].as_str() {
        plain(html)
    } else {
        v["body"]
            .as_str()
            .or(v["summary"].as_str())
            .unwrap_or("Message unavailable")
            .into()
    });
    lines.join("\n")
}

fn calendar(v: &Value, at: DateTime<Local>) -> String {
    let end = v["ends_at"]
        .as_str()
        .and_then(|s| DateTime::parse_from_rfc3339(s).ok())
        .map(|dt| dt.with_timezone(&Local));
    let time = if v["all_day"] == true {
        "All day".into()
    } else {
        let mut t = at.format("%H:%M").to_string();
        if let Some(end) = end {
            let fmt = if end.date_naive() == at.date_naive() {
                "%H:%M"
            } else {
                "%a, %b %-d %Y %H:%M"
            };
            t.push_str(&format!(" – {}", end.format(fmt)))
        }
        t
    };
    let location = v["location"]
        .as_str()
        .filter(|s| !s.is_empty())
        .unwrap_or("—");
    let notes = ["description", "notes", "details"]
        .iter()
        .find_map(|k| v[*k].as_str())
        .unwrap_or("—");
    let mut text = format!("Time: {time}\nLocation: {location}\n\n{}", plain(notes));
    if let Some(link) = v["link"].as_str() {
        text.push_str(&format!("\n{link}"))
    }
    text
}

fn feed(raw: &[u8]) -> Result<Vec<Event>> {
    let feed = feed_rs::parser::parse(raw).map_err(|_| "Invalid RSS or Atom feed")?;
    let detail = feed
        .title
        .map(|s| s.content)
        .unwrap_or_else(|| "RSS".into());
    Ok(feed
        .entries
        .into_iter()
        .filter_map(|e| {
            Some(Event {
                content: Content {
                    body: plain(
                        e.content
                            .and_then(|c| c.body)
                            .or_else(|| e.summary.map(|s| s.content))
                            .as_deref()
                            .unwrap_or(""),
                    ),
                    topic: None,
                },
                source: Source::Rss,
                at: e.published.or(e.updated)?.with_timezone(&Local),
                title: e.title?.content,
                detail: detail.clone(),
            })
        })
        .collect())
}

fn rows(items: &Value, source: Source) -> Result<Vec<Event>> {
    if items.is_null() {
        return Ok(Vec::new());
    }
    let items = items.as_array().ok_or("Unexpected response")?;
    let mut events = Vec::new();
    for item in items {
        let (at, title, detail) = match source {
            Source::Email => {
                let at = ["active_at", "updated_at", "created_at"]
                    .into_iter()
                    .find_map(|field| {
                        item[field]
                            .as_str()
                            .and_then(|s| DateTime::parse_from_rfc3339(s).ok())
                    })
                    .map(|dt| dt.with_timezone(&Local));
                let title = if item["name"].as_str().is_some_and(|s| !s.is_empty()) {
                    &item["name"]
                } else {
                    item.get("subject").unwrap_or(&item["summary"])
                };
                (at, title, item["creator"]["name"].as_str())
            }
            Source::Calendar => {
                let starts = item["starts_at"].as_str();
                let at = if item["all_day"] == true {
                    starts
                        .and_then(|s| s.get(..10))
                        .and_then(|d| NaiveDate::parse_from_str(d, "%Y-%m-%d").ok())
                        .and_then(|d| d.and_hms_opt(0, 0, 0))
                        .and_then(|dt| Local.from_local_datetime(&dt).earliest())
                } else {
                    None
                }
                .or_else(|| {
                    starts
                        .and_then(|s| DateTime::parse_from_rfc3339(s).ok())
                        .map(|dt| dt.with_timezone(&Local))
                });
                let detail = item["location"]
                    .as_str()
                    .filter(|s| !s.is_empty())
                    .or(item["calendar"]["name"].as_str());
                (at, &item["title"], detail)
            }
            _ => unreachable!(),
        };
        let Some(at) = at else {
            continue;
        };
        events.push(Event {
            at,
            source,
            content: if source == Source::Calendar {
                Content {
                    body: calendar(item, at),
                    topic: None,
                }
            } else {
                Content {
                    body: message(item),
                    topic: item["topic_id"]
                        .as_u64()
                        .filter(|_| item["body"].is_null() && item["content"].is_null()),
                }
            },
            title: title.as_str().unwrap_or("—").into(),
            detail: detail.unwrap_or("HEY").into(),
        });
    }
    if !items.is_empty() && events.is_empty() {
        return Err("Missing event times");
    }
    Ok(events)
}

fn hey(config: &Config, day: Option<&str>) -> Result<Value> {
    // With a supplied bearer token the phone can set up both sources without
    // installing a CLI on the Pi. Otherwise use HEY's refreshable local login.
    if !config.hey_token.is_empty() {
        let path = match day {
            Some(day) => format!("calendar/days/{day}"),
            None => "imbox".into(),
        };
        let raw = get(
            &format!("https://app.hey.com/{path}.json"),
            Some(&config.hey_token),
        )
        .map_err(|_| "Check HEY access token")?;
        let mut json: Value = serde_json::from_slice(&raw).map_err(|_| "Invalid HEY response")?;
        if day.is_some() {
            let events = json
                .get_mut("recordings")
                .and_then(|r| r.get_mut("Calendar::Event"))
                .map(Value::take)
                .unwrap_or_default();
            if events.is_null() {
                return Ok(Value::Array(Vec::new()));
            }
            return Ok(events);
        }
        return Ok(json);
    }
    hey_cli(cli_command(), day)
}
pub(crate) fn cli_command() -> Command {
    let mut cmd = Command::new("timeout");
    if let Some(home) = env::home_dir() {
        let path = env::var_os("PATH").unwrap_or_else(|| "/usr/local/bin:/usr/bin:/bin".into());
        add_cli_paths(&mut cmd, &home, &path);
    }
    cmd
}

fn read_message(token: &str, topic: u64) -> Result<String> {
    let data = if token.is_empty() {
        let entries = run_hey(cli_command(), ["thread", "read", &topic.to_string()])?;
        entries
            .as_array()
            .and_then(|a| {
                a.iter()
                    .rev()
                    .find(|e| e["kind"].as_str().is_none_or(|k| k == "message"))
            })
            .cloned()
            .ok_or("Message unavailable")?
    } else {
        let read = |path: String| -> Result<Value> {
            serde_json::from_slice(&get(
                &format!("https://app.hey.com/{path}.json"),
                Some(token),
            )?)
            .map_err(|_| "Invalid message")
        };
        let entries = read(format!("topics/{topic}/entries"))?;
        let id = entries
            .as_array()
            .and_then(|a| a.iter().find(|e| e["kind"] == "message"))
            .and_then(|e| e["id"].as_u64())
            .ok_or("Message unavailable")?;
        read(format!("messages/{id}"))?
    };
    Ok(message(&data))
}

// The systemd user service doesn't source the desktop user's shell profile.
// Keep PATH precedence, then try common user/package-manager install locations
// including HEY's installer and mise shims.
fn add_cli_paths(cmd: &mut Command, home: &Path, path: &std::ffi::OsStr) {
    let dirs = [
        home.join("bin"),
        home.join(".local/bin"),
        home.join(".local/share/mise/shims"),
        home.join("go/bin"),
        Path::new("/usr/local/bin").to_path_buf(),
        Path::new("/home/linuxbrew/.linuxbrew/bin").to_path_buf(),
        Path::new("/opt/homebrew/bin").to_path_buf(),
    ];
    if let Ok(path) = env::join_paths(env::split_paths(path).chain(dirs)) {
        cmd.env("PATH", path);
    }
}

fn hey_cli(cmd: Command, day: Option<&str>) -> Result<Value> {
    let args = match day {
        Some(day) => ["event", "day", day],
        None => ["box", "view", "imbox"],
    };
    run_hey(cmd, args)
}
fn run_hey(mut cmd: Command, args: [&str; 3]) -> Result<Value> {
    cmd.args(["15", "hey", "--json"]).args(args);

    let output = cmd.output().map_err(|_| "Cannot run timeout")?;
    match output.status.code() {
        Some(0) => {}
        Some(3) => return Err("Run hey auth login as the PiHome user"),
        Some(124) => return Err("HEY request timed out"),
        Some(126) => return Err("Cannot execute HEY CLI"),
        Some(127) => return Err("Install HEY CLI on PiHome"),
        _ => return Err("HEY failed · run hey doctor"),
    }
    let mut json: Value =
        serde_json::from_slice(&output.stdout).map_err(|_| "Invalid HEY response")?;
    Ok(json["data"].take())
}

#[derive(Default)]
struct Reading {
    events: Vec<Event>,
    conditions: Option<Conditions>,
    daily_verse: Option<crate::verse_by_dawn::DailyResponse>,
    unavailable: usize,
}

fn fetch(source: Source, c: &Config) -> Result<Reading> {
    let mut events = Vec::new();
    match source {
        Source::Weather => {
            let (conditions, events) = crate::weather::fetch(&c.weather)?;
            return Ok(Reading {
                events,
                conditions: Some(conditions),
                ..Default::default()
            });
        }
        Source::Rss => {
            let mut unavailable = 0;
            for link in &c.rss {
                match get(link, None).and_then(|raw| feed(&raw)) {
                    Ok(entries) => events.extend(entries),
                    Err(_) => unavailable += 1,
                }
            }
            return Ok(Reading {
                events,
                unavailable,
                ..Default::default()
            });
        }
        Source::Gmail | Source::GoogleCalendar => return google::fetch(source, c),
        Source::Email => events = rows(&hey(c, None)?["postings"], source)?,
        Source::Calendar => {
            let today = Local::now().date_naive();
            for i in -1..=1 {
                let date = (today + TimeDelta::days(i)).to_string();
                for event in rows(&hey(c, Some(&date))?, source)? {
                    if !events.iter().any(|existing| {
                        existing.at == event.at
                            && existing.title == event.title
                            && existing.detail == event.detail
                    }) {
                        events.push(event);
                    }
                }
            }
        }
        Source::VerseByDawn => {
            let daily = crate::verse_by_dawn::fetch(&c.verse_by_dawn_url, &c.verse_by_dawn_token)?;
            let events = crate::verse_by_dawn::timeline_events(&daily, Local::now());
            return Ok(Reading {
                events,
                daily_verse: Some(daily),
                ..Default::default()
            });
        }
    }
    Ok(Reading {
        events,
        ..Default::default()
    })
}

struct Update {
    source: Source,
    revision: u64,
    result: Result<Reading>,
}

struct Worker {
    source: Source,
    revision: u64,
    tx: Sender<(u64, Config)>,
    pending: bool,
    failed: bool,
}

impl Source {
    const ALL: [Self; 7] = [
        Self::Rss,
        Self::Email,
        Self::Weather,
        Self::Calendar,
        Self::VerseByDawn,
        Self::Gmail,
        Self::GoogleCalendar,
    ];
    fn name(self) -> &'static str {
        match self {
            Self::Weather => "Weather",
            Self::Rss => "RSS",
            Self::Gmail => "Gmail",
            Self::GoogleCalendar => "Google Calendar",
            Self::Email => "HEY Email",
            Self::Calendar => "HEY Calendar",
            Self::VerseByDawn => "Verse by Dawn",
        }
    }
    fn enabled(self, c: &Config) -> bool {
        match self {
            Self::Weather => true,
            Self::Rss => !c.rss.is_empty(),
            Self::Gmail => !c.gmail.is_empty(),
            Self::GoogleCalendar => !c.google_calendars.is_empty(),
            Self::Email => c.email,
            Self::Calendar => c.calendar,
            Self::VerseByDawn => !c.verse_by_dawn_token.is_empty(),
        }
    }
}

pub struct Sources {
    workers: Vec<Worker>,
    updates: Receiver<Update>,
    status: Status,
    reset_weather: bool,
}

impl Sources {
    pub fn new(config: &Config, status: Status) -> Self {
        let (tx, updates) = mpsc::channel();
        let mut workers = Vec::new();
        for source in Source::ALL {
            let (send, recv) = mpsc::channel();
            let results = tx.clone();
            thread::spawn(move || {
                let Ok(mut job) = recv.recv() else { return };
                loop {
                    let (revision, ref config) = job;
                    if source.enabled(config) {
                        let result = fetch(source, config);
                        let wait = if !result.as_ref().is_ok_and(|r| r.unavailable == 0) {
                            Duration::from_secs(if source == Source::Weather { 60 } else { 300 })
                        } else if source == Source::Weather {
                            Duration::from_secs(config.weather.refresh * 60)
                        } else if source == Source::VerseByDawn {
                            crate::verse_by_dawn::next_refresh_wait(Local::now(), 15)
                        } else {
                            Duration::from_secs(15 * 60)
                        };
                        if results
                            .send(Update {
                                source,
                                revision,
                                result,
                            })
                            .is_err()
                        {
                            return;
                        }
                        match recv.recv_timeout(wait) {
                            Err(mpsc::RecvTimeoutError::Timeout) => continue,
                            Err(_) => return,
                            Ok(next) => job = next,
                        }
                    } else if let Ok(next) = recv.recv() {
                        job = next
                    } else {
                        return;
                    }
                    if let Some(last) = recv.try_iter().last() {
                        job = last
                    }
                }
            });
            let mut worker = Worker {
                source,
                revision: 0,
                tx: send,
                pending: false,
                failed: false,
            };
            worker.schedule(config, &status);
            workers.push(worker);
        }
        Self {
            workers,
            updates,
            status,
            reset_weather: false,
        }
    }
    pub fn change(&mut self, old: &Config, new: &Config, d: &mut Dashboard) {
        for w in &mut self.workers {
            if new.changed(old, w.source) {
                d.timeline.events.retain(|e| e.source != w.source);
                if w.source == Source::VerseByDawn {
                    if new.verse_by_dawn_token.is_empty() {
                        d.verse.set_unconfigured();
                    } else {
                        d.verse.set_loading();
                        if old.verse_by_dawn_token.is_empty() {
                            d.verse.open = true;
                        }
                    }
                }
                w.schedule(new, &self.status);
            }
        }
        self.reset_weather |= old.weather.latitude != new.weather.latitude
            || old.weather.longitude != new.weather.longitude;
    }
    pub fn poll(
        &mut self,
        d: &mut Dashboard,
        config: &Config,
        now: Duration,
    ) -> Option<Conditions> {
        if let Some((topic, send)) = d.timeline.mail_request.take() {
            let token = config.hey_token.clone();
            if config.email {
                thread::spawn(move || {
                    let _ = send.send(read_message(&token, topic));
                });
            }
        }
        if d.timeline.take_request() {
            for worker in &mut self.workers {
                if worker.source.enabled(config) {
                    worker.schedule(config, &self.status);
                }
            }
        }
        if d.verse.take_retry() {
            if let Some(worker) = self
                .workers
                .iter_mut()
                .find(|w| w.source == Source::VerseByDawn)
            {
                if worker.source.enabled(config) {
                    worker.schedule(config, &self.status);
                } else {
                    d.verse.set_unconfigured();
                }
            }
        }
        let mut weather = std::mem::take(&mut self.reset_weather).then(Conditions::default);
        for Update {
            source,
            revision,
            result,
        } in self.updates.try_iter()
        {
            let Some(worker) = self
                .workers
                .iter_mut()
                .find(|w| w.source == source && w.revision == revision)
            else {
                continue;
            };
            worker.pending = false;
            worker.failed = !result.as_ref().is_ok_and(|r| r.unavailable == 0);
            let status = match result {
                Ok(Reading {
                    events,
                    conditions,
                    daily_verse,
                    unavailable,
                }) => {
                    if conditions.is_some() {
                        weather = conditions
                    }
                    if let Some(daily) = daily_verse {
                        d.verse.set_data(daily);
                    }
                    d.timeline.events.retain(|e| e.source != source);
                    d.timeline.events.extend(events);
                    if unavailable == 0 {
                        format!("Updated {}", Local::now().format("%H:%M"))
                    } else {
                        format!("Unavailable: {unavailable}")
                    }
                }
                Err(msg) => {
                    // A stale forecast or message should not look newly fetched.
                    d.timeline.events.retain(|e| e.source != source);
                    if source == Source::VerseByDawn {
                        d.verse.set_error(msg);
                    }
                    msg.to_owned()
                }
            };
            self.status.lock().unwrap().insert(source.name(), status);
        }
        if !self.workers.iter().any(|w| w.pending) {
            d.timeline
                .finish_refresh(now, self.workers.iter().any(|w| w.failed));
        }
        weather
    }
}
impl Worker {
    fn schedule(&mut self, config: &Config, status: &Status) {
        self.revision += 1;
        status.lock().unwrap().insert(
            self.source.name(),
            if self.source.enabled(config) {
                "Updating…"
            } else {
                "Off"
            }
            .into(),
        );
        self.failed = self.tx.send((self.revision, config.clone())).is_err();
        self.pending = self.source.enabled(config) && !self.failed;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn service_finds_hey_in_user_and_mise_locations() {
        use std::{fs, os::unix::fs::PermissionsExt};
        for dir in ["bin", ".local/bin", ".local/share/mise/shims"] {
            let home = tempfile::tempdir().unwrap();
            let bin = home.path().join(dir);
            fs::create_dir_all(&bin).unwrap();
            let cli = bin.join("hey");
            fs::write(
                &cli,
                r#"#!/bin/sh
case "$*" in
  "--json box view imbox") echo '{"data":{"postings":[{"name":"Hello"}]}}' ;;
  "--json event day 2026-12-27") echo '{"data":[{"title":"Lunch"}]}' ;;
  *) exit 3 ;;
esac
"#,
            )
            .unwrap();
            fs::set_permissions(cli, fs::Permissions::from_mode(0o700)).unwrap();
            let run = |day| {
                let mut cmd = Command::new("/usr/bin/timeout");
                add_cli_paths(&mut cmd, home.path(), home.path().as_os_str());
                hey_cli(cmd, day)
            };
            assert_eq!(run(None).unwrap()["postings"][0]["name"], "Hello");
            assert_eq!(run(Some("2026-12-27")).unwrap()[0]["title"], "Lunch");
            assert_eq!(
                run(Some("other")),
                Err("Run hey auth login as the PiHome user")
            );
        }
    }

    #[test]
    fn filtered_refresh_waits_for_current_revisions_and_handles_failure() {
        let config = Config {
            calendar: true,
            email: true,
            rss: vec!["https://example.org/feed".into()],
            ..Default::default()
        };
        let (tx, updates) = mpsc::channel();
        let (jobs, requests) = mpsc::channel();
        let mut sources = Sources {
            workers: Source::ALL
                .into_iter()
                .map(|source| Worker {
                    source,
                    revision: 0,
                    tx: jobs.clone(),
                    pending: false,
                    failed: false,
                })
                .collect(),
            updates,
            status: Default::default(),
            reset_weather: false,
        };
        let mut d = Dashboard::new(crate::weather::HILLIARD).unwrap();
        d.tap(768, 32);
        let start = Duration::from_secs(1);
        d.update(start, None);
        d.tap(368, 448);
        d.tap(368, 88);
        sources.poll(&mut d, &config, start);
        assert_eq!(requests.try_iter().count(), 4);
        d.tap(368, 88);
        for source in Source::ALL {
            tx.send(Update {
                source,
                revision: if source == Source::Email { 0 } else { 1 },
                result: Ok(Reading::default()),
            })
            .unwrap();
        }
        let later = start * 3;
        sources.poll(&mut d, &config, later);
        d.update(later, None);
        assert_eq!(requests.try_iter().count(), 0);
        assert!(d.timeline.refresh_seconds().is_some());
        tx.send(Update {
            source: Source::Email,
            revision: 1,
            result: Err("Offline"),
        })
        .unwrap();
        sources.poll(&mut d, &config, later);
        assert!(d.timeline.refresh_seconds().is_none());
        assert_eq!(d.timeline.filter, Some(Source::Rss));
        d.update(later + Duration::from_secs(4), None);
        assert!(!d.animating());
    }

    #[test]
    fn rss_uses_publication_time_and_feed_title() {
        let xml = br#"<rss version="2.0"><channel><title>Field notes</title>
        <item><title>Tracks</title><pubDate>Tue, 01 Dec 2026 10:00:00 GMT</pubDate></item>
        </channel></rss>"#;
        let events = feed(xml).unwrap();
        assert_eq!(events.len(), 1);
        assert_eq!(events[0].detail, "Field notes");
        assert_eq!(
            events[0].at.to_utc().to_rfc3339(),
            "2026-12-01T10:00:00+00:00"
        );
        assert!(feed(b"invalid").is_err());
    }

    #[test]
    fn provider_rows_keep_source_time_and_display_fields() {
        let t = "2026-12-27T15:00:00-05:00";
        for (source, item, title, detail) in [
            (
                Source::Email,
                json!({"name":"Subject","creator":{"name":"Sender"},"summary":"Private preview","created_at":t}),
                "Subject",
                "Sender",
            ),
            (
                Source::Calendar,
                json!({"title":"Meeting","calendar":{"name":"Work"},"starts_at":t}),
                "Meeting",
                "Work",
            ),
        ] {
            let events = rows(&json!([item]), source).unwrap();
            assert_eq!(events[0].at, DateTime::parse_from_rfc3339(t).unwrap());
            assert_eq!(events[0].title, title);
            assert_eq!(events[0].detail, detail);
            assert_eq!(events[0].source, source);
        }
        let active = rows(
            &json!([{"name":"Thread","creator":{"name":"Sender"},"created_at":"2026-12-20T10:00:00Z","active_at":t}]),
            Source::Email,
        )
        .unwrap();
        assert_eq!(active[0].at, DateTime::parse_from_rfc3339(t).unwrap());
        let all_day = rows(
            &json!([{"title":"Holiday","all_day":true,"starts_at":"2026-12-27T00:00:00Z"}]),
            Source::Calendar,
        )
        .unwrap();
        assert_eq!(
            all_day[0].at.date_naive(),
            NaiveDate::from_ymd_opt(2026, 12, 27).unwrap()
        );
        assert!(rows(&Value::Null, Source::Email).unwrap().is_empty());
        assert!(rows(&json!([{}]), Source::Email).is_err());
        assert_eq!(
            crate::dashboard::timeline::label("line\n two\0"),
            "line two"
        );
    }
}

#[test]
fn message_includes_addresses_and_readable_body() {
    let data = serde_json::json!({"creator":{"name":"Lee","email_address":"lee@example.org"},"addressed":{"directly":["to@example.org"],"copied":["cc@example.org"],"blindcopied":["hidden@example.org"]},"content":"<p>Hello &amp; welcome</p>"});
    let body = message(&data);
    for text in [
        "From: Lee <lee@example.org>",
        "To: to@example.org",
        "CC: cc@example.org",
        "BCC: hidden@example.org",
        "Hello & welcome",
    ] {
        assert!(body.contains(text), "{body}");
    }
}
