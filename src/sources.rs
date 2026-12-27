use crate::{
    dashboard::{
        landscape::Conditions,
        timeline::{Event, Source},
        Dashboard,
    },
    settings::{Config, Status},
};
use chrono::{DateTime, Local, TimeDelta};
use serde_json::Value;
use std::{
    io::Write,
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

fn label(s: &str) -> String {
    let clean = s
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .replace('\0', "");
    if clean.chars().count() > 27 {
        format!("{}…", clean.chars().take(26).collect::<String>())
    } else {
        clean
    }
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
                source: Source::Rss,
                at: e.published.or(e.updated)?.with_timezone(&Local),
                title: e.title?.content,
                detail: detail.clone(),
            })
        })
        .collect())
}

fn rows(items: &Value, source: Source, handle: &str) -> Result<Vec<Event>> {
    let items = items.as_array().ok_or("Unexpected response")?;
    let mut events = Vec::new();
    for item in items {
        let (time, title, detail) = match source {
            Source::X => ("created_at", &item["text"], Some(handle)),
            Source::Email => (
                "created_at",
                if item["name"].as_str().is_some_and(|s| !s.is_empty()) {
                    &item["name"]
                } else {
                    &item["summary"]
                },
                item["creator"]["name"].as_str(),
            ),
            Source::Calendar => (
                "starts_at",
                &item["title"],
                item["location"]
                    .as_str()
                    .filter(|s| !s.is_empty())
                    .or(item["calendar"]["name"].as_str()),
            ),
            _ => unreachable!(),
        };
        let Some(at) = item[time]
            .as_str()
            .and_then(|s| DateTime::parse_from_rfc3339(s).ok())
        else {
            continue;
        };
        events.push(Event {
            at: at.with_timezone(&Local),
            source,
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
    let args = match day {
        Some(day) => ["event", "day", day],
        None => ["box", "view", "imbox"],
    };
    let mut cmd = Command::new("timeout");
    cmd.args(["15", "hey", "--json"]).args(args);

    let output = cmd.output().map_err(|_| "Install timeout and HEY CLI")?;
    if output.status.code() == Some(127) {
        return Err("Install HEY CLI on PiHome");
    }
    if !output.status.success() {
        return Err("Check HEY login or token");
    }
    let mut json: Value =
        serde_json::from_slice(&output.stdout).map_err(|_| "Invalid HEY response")?;
    Ok(json["data"].take())
}

#[derive(Default)]
struct Reading {
    events: Vec<Event>,
    conditions: Option<Conditions>,
    failed_feeds: usize,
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
            let mut failed_feeds = 0;
            for link in &c.rss {
                match get(link, None).and_then(|raw| feed(&raw)) {
                    Ok(entries) => events.extend(entries),
                    Err(_) => failed_feeds += 1,
                }
            }
            return Ok(Reading {
                events,
                failed_feeds,
                ..Default::default()
            });
        }
        Source::Email => events = rows(&hey(c, None)?["postings"], source, "")?,
        Source::Calendar => {
            let today = Local::now().date_naive();
            for i in -1..=1 {
                let date = (today + TimeDelta::days(i)).to_string();
                events.extend(rows(&hey(c, Some(&date))?, source, "")?);
            }
        }
        Source::X => {
            let mut url = url::Url::parse("https://api.x.com/2/tweets/search/recent").unwrap();
            url.query_pairs_mut()
                .append_pair("query", &format!("from:{}", c.x))
                .append_pair("tweet.fields", "created_at")
                .append_pair("max_results", "20");
            let data: Value = serde_json::from_slice(&get(url.as_str(), Some(&c.x_token))?)
                .map_err(|_| "Invalid X response")?;
            if data["meta"]["result_count"] != 0 {
                events = rows(&data["data"], source, &format!("@{}", c.x))?;
            }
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
}

impl Source {
    fn name(self) -> &'static str {
        match self {
            Self::Weather => "Weather",
            Self::X => "X",
            Self::Rss => "RSS",
            Self::Email => "HEY Email",
            Self::Calendar => "HEY Calendar",
        }
    }
    fn enabled(self, c: &Config) -> bool {
        match self {
            Self::Weather => true,
            Self::X => !c.x.is_empty(),
            Self::Rss => !c.rss.is_empty(),
            Self::Email => c.email,
            Self::Calendar => c.calendar,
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
                        let minutes = if !result.as_ref().is_ok_and(|r| r.failed_feeds == 0) {
                            if source == Source::Weather {
                                1
                            } else {
                                5
                            }
                        } else if source == Source::Weather {
                            config.weather.refresh
                        } else {
                            15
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
                        match recv.recv_timeout(Duration::from_secs(minutes * 60)) {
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
                w.schedule(new, &self.status);
            }
        }
        self.reset_weather |= old.weather.latitude != new.weather.latitude
            || old.weather.longitude != new.weather.longitude;
    }
    pub fn poll(&mut self, d: &mut Dashboard) -> Option<Conditions> {
        let mut weather = std::mem::take(&mut self.reset_weather).then(Conditions::default);
        for Update {
            source,
            revision,
            result,
        } in self.updates.try_iter()
        {
            if !self
                .workers
                .iter()
                .any(|w| w.source == source && w.revision == revision)
            {
                continue;
            }
            let status = match result {
                Ok(Reading {
                    mut events,
                    conditions,
                    failed_feeds,
                }) => {
                    if conditions.is_some() {
                        weather = conditions
                    }
                    d.timeline.events.retain(|e| e.source != source);
                    for e in &mut events {
                        e.title = label(&e.title);
                        e.detail = label(&e.detail);
                    }
                    d.timeline.events.extend(events);
                    if failed_feeds == 0 {
                        format!("Updated {}", Local::now().format("%H:%M"))
                    } else {
                        format!("Unavailable feeds: {failed_feeds}")
                    }
                }
                Err(msg) => {
                    // A stale forecast or message should not look newly fetched.
                    d.timeline.events.retain(|e| e.source != source);
                    msg.to_owned()
                }
            };
            self.status.lock().unwrap().insert(source.name(), status);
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
        let _ = self.tx.send((self.revision, config.clone()));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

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
    fn provider_rows_keep_source_time_and_only_display_fields() {
        let t = "2026-12-27T15:00:00-05:00";
        for (source, item, title, detail) in [
            (
                Source::X,
                json!({"text":"Post","created_at":t}),
                "Post",
                "@author",
            ),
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
            let events = rows(&json!([item]), source, "@author").unwrap();
            assert_eq!(events[0].at, DateTime::parse_from_rfc3339(t).unwrap());
            assert_eq!(events[0].title, title);
            assert_eq!(events[0].detail, detail);
            assert_eq!(events[0].source, source);
        }
        assert!(rows(&json!([{}]), Source::Email, "").is_err());
        assert_eq!(label("line\n two\0"), "line two");
    }
}
