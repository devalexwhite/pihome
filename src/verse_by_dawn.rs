use crate::dashboard::timeline::{Event, Source};
use chrono::{DateTime, Local, NaiveDate, TimeDelta, TimeZone};
use serde::Deserialize;
use std::{
    io::Write,
    process::{Command, Stdio},
};

pub const DEFAULT_BASE_URL: &str = "https://versebydawn.com";

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct DailyResponse {
    #[serde(default)]
    pub date: String,
    #[serde(default)]
    pub label: String,
    pub verse: Verse,
    #[serde(default)]
    pub plans: Vec<ReadingPlan>,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct Verse {
    #[serde(default)]
    pub date: String,
    pub reference: String,
    pub text: String,
    #[serde(default)]
    pub reflection: String,
    #[serde(default)]
    pub translation: String,
    #[serde(default)]
    pub url: String,
    #[serde(default)]
    pub image_url: String,
    #[serde(default)]
    pub related: Vec<RelatedVerse>,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct RelatedVerse {
    pub reference: String,
    pub text: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct ReadingPlan {
    pub id: String,
    pub title: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub days: u32,
    #[serde(default)]
    pub completed: u32,
    #[serde(default)]
    pub total: u32,
    #[serde(default)]
    pub complete: bool,
    #[serde(default)]
    pub completed_today: bool,
    #[serde(default)]
    pub completed_today_count: u32,
    #[serde(default)]
    pub current_day: u32,
    #[serde(default)]
    pub next_reading: Option<NextReading>,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct NextReading {
    pub number: u32,
    pub references: String,
    #[serde(default)]
    pub url: Option<String>,
}

pub fn effective_base_url(configured: &str) -> &str {
    let trimmed = configured.trim().trim_end_matches('/');
    if trimmed.is_empty() {
        DEFAULT_BASE_URL
    } else {
        trimmed
    }
}

pub fn valid_base_url(link: &str) -> bool {
    let trimmed = link.trim();
    if trimmed.is_empty() {
        return true;
    }
    url::Url::parse(trimmed).is_ok_and(|u| {
        let allowed = u.scheme() == "https"
            || (u.scheme() == "http"
                && matches!(u.host_str(), Some("localhost" | "127.0.0.1" | "[::1]")));
        allowed
            && u.host().is_some()
            && u.username().is_empty()
            && u.password().is_none()
            && u.query().is_none()
            && u.fragment().is_none()
    })
}

pub fn parse_daily(raw: &[u8]) -> Result<DailyResponse, &'static str> {
    let data: DailyResponse =
        serde_json::from_slice(raw).map_err(|_| "Invalid Verse by Dawn response")?;
    if data.verse.reference.trim().is_empty() || data.verse.text.trim().is_empty() {
        return Err("Missing verse in response");
    }
    Ok(data)
}

pub fn fetch(base_url: &str, token: &str) -> Result<DailyResponse, &'static str> {
    let token = token.trim();
    if token.is_empty() {
        return Err("Add Verse by Dawn token");
    }
    if !valid_base_url(base_url) {
        return Err("Invalid Verse by Dawn URL");
    }
    let endpoint = format!("{}/api/daily", effective_base_url(base_url));
    let allow_http = url::Url::parse(&endpoint).is_ok_and(|u| {
        u.scheme() == "http" && matches!(u.host_str(), Some("localhost" | "127.0.0.1" | "[::1]"))
    });
    let proto = if allow_http { "=http,https" } else { "=https" };

    let mut cmd = Command::new("curl");
    cmd.args([
        "-q",
        "-sS",
        "--globoff",
        "--proto",
        proto,
        "--max-time",
        "12",
        "--max-filesize",
        "1048576",
        "-A",
        "PiHome/0.1",
        "-H",
        "Accept: application/json",
        "--header",
        "@-",
        "-w",
        "\n%{http_code}",
        "--",
        &endpoint,
    ])
    .stdin(Stdio::piped())
    .stdout(Stdio::piped())
    .stderr(Stdio::null());

    let mut child = cmd.spawn().map_err(|_| "Install curl")?;
    if let Some(mut stdin) = child.stdin.take() {
        let _ = writeln!(stdin, "Authorization: Bearer {token}");
    }
    let output = child.wait_with_output().map_err(|_| "Request failed")?;
    if !output.status.success() {
        return Err(match output.status.code() {
            Some(28) => "Verse by Dawn timed out",
            _ => "Verse by Dawn unavailable",
        });
    }

    let raw = &output.stdout;
    let Some(split) = raw.iter().rposition(|&b| b == b'\n') else {
        return Err("Verse by Dawn unavailable");
    };
    let body = &raw[..split];
    let code = std::str::from_utf8(&raw[split + 1..])
        .ok()
        .and_then(|s| s.trim().parse::<u16>().ok())
        .ok_or("Verse by Dawn unavailable")?;

    match code {
        200 => parse_daily(body),
        401 | 403 => Err("Invalid Verse by Dawn token"),
        429 => Err("Verse by Dawn rate limited"),
        500..=599 => Err("Verse by Dawn server error"),
        _ => Err("Verse by Dawn unavailable"),
    }
}

fn morning_anchor(date_str: &str, now: DateTime<Local>) -> DateTime<Local> {
    let date = NaiveDate::parse_from_str(date_str.trim(), "%Y-%m-%d")
        .ok()
        .unwrap_or_else(|| now.date_naive());
    date.and_hms_opt(6, 0, 0)
        .and_then(|dt| Local.from_local_datetime(&dt).earliest())
        .unwrap_or(now)
}

pub fn plan_title(plan: &ReadingPlan) -> String {
    if plan.completed_today || plan.complete {
        format!("✓ {}", plan.title.trim())
    } else {
        plan.title.trim().to_owned()
    }
}

pub fn plan_detail(plan: &ReadingPlan) -> String {
    let total = if plan.total > 0 {
        plan.total
    } else {
        plan.days
    };
    if plan.complete {
        return format!("Complete · {}/{}", plan.completed, total);
    }
    if let Some(next) = &plan.next_reading {
        let refs = next.references.trim();
        if plan.completed_today {
            if refs.is_empty() {
                format!("Done · Day {} ({}/{})", next.number, plan.completed, total)
            } else {
                format!(
                    "Done · D{} {} ({}/{})",
                    next.number, refs, plan.completed, total
                )
            }
        } else if refs.is_empty() {
            format!("Day {} · {}/{}", next.number, plan.completed, total)
        } else {
            format!(
                "Day {} {} · {}/{}",
                next.number, refs, plan.completed, total
            )
        }
    } else if plan.completed_today {
        format!("Done today · {}/{}", plan.completed, total)
    } else if plan.current_day > 0 {
        format!("Day {} · {}/{}", plan.current_day, plan.completed, total)
    } else {
        format!("{}/{} completed", plan.completed, total)
    }
}

pub fn timeline_events(daily: &DailyResponse, now: DateTime<Local>) -> Vec<Event> {
    let date_str = if daily.date.trim().is_empty() {
        &daily.verse.date
    } else {
        &daily.date
    };
    let anchor = morning_anchor(date_str, now);
    let mut events = Vec::with_capacity(1 + daily.plans.len());

    let verse_title = if daily.verse.translation.trim().is_empty() {
        daily.verse.reference.trim().to_owned()
    } else {
        format!(
            "{} · {}",
            daily.verse.reference.trim(),
            daily.verse.translation.trim()
        )
    };
    events.push(Event {
        at: anchor,
        source: Source::VerseByDawn,
        content: Default::default(),
        title: verse_title,
        detail: daily.verse.text.trim().to_owned(),
    });

    for plan in &daily.plans {
        events.push(Event {
            at: anchor + TimeDelta::hours(12),
            source: Source::VerseByDawn,
            content: Default::default(),
            title: plan_title(plan),
            detail: plan_detail(plan),
        });
    }

    events
}

/// Duration until the next periodic refresh or local midnight day rollover (+5s buffer).
pub fn next_refresh_wait(now: DateTime<Local>, max_minutes: u64) -> std::time::Duration {
    let max_wait = std::time::Duration::from_secs(max_minutes * 60);
    let tomorrow = now.date_naive() + TimeDelta::days(1);
    let Some(midnight) = tomorrow
        .and_hms_opt(0, 0, 5)
        .and_then(|dt| Local.from_local_datetime(&dt).earliest())
    else {
        return max_wait;
    };
    let until_rollover = (midnight - now).num_seconds().max(5) as u64;
    max_wait.min(std::time::Duration::from_secs(until_rollover))
}

#[cfg(test)]
mod tests {
    use super::*;
    use tiny_http::{Header, Response, Server};

    const SAMPLE_JSON: &str = r#"{
        "date": "2026-12-27",
        "label": "December 27, 2026",
        "verse": {
            "date": "2026-12-27",
            "reference": "Psalms 46:10",
            "text": "Be still, and know that I am God. I will be exalted among the nations.",
            "reflection": "Pause in the middle of the noise.",
            "translation": "WEBC",
            "url": "/verse/2026-12-27",
            "image_url": "/verse/2026-12-27/image.jpg",
            "related": [
                { "reference": "Isaiah 30:15", "text": "In quietness and in confidence shall be your strength." }
            ]
        },
        "plans": [
            {
                "id": "john",
                "title": "The Gospel of John",
                "description": "21 chapters in 21 days",
                "days": 21,
                "completed": 1,
                "total": 21,
                "complete": false,
                "completed_today": true,
                "completed_today_count": 1,
                "current_day": 2,
                "next_reading": {
                    "number": 2,
                    "references": "John 2",
                    "url": "https://versebydawn.com/plans/john/2"
                }
            },
            {
                "id": "proverbs",
                "title": "Proverbs",
                "days": 31,
                "completed": 4,
                "total": 31,
                "complete": false,
                "completed_today": false,
                "completed_today_count": 0,
                "current_day": 5,
                "next_reading": {
                    "number": 5,
                    "references": "Proverbs 5"
                }
            },
            {
                "id": "jude",
                "title": "Jude",
                "days": 1,
                "completed": 1,
                "total": 1,
                "complete": true,
                "completed_today": true,
                "completed_today_count": 1,
                "current_day": 1,
                "next_reading": null
            }
        ]
    }"#;

    #[test]
    fn parses_daily_payload_with_completed_and_pending_plans() {
        let daily = parse_daily(SAMPLE_JSON.as_bytes()).unwrap();
        assert_eq!(daily.date, "2026-12-27");
        assert_eq!(daily.label, "December 27, 2026");
        assert_eq!(daily.verse.reference, "Psalms 46:10");
        assert_eq!(daily.verse.translation, "WEBC");
        assert_eq!(daily.verse.related.len(), 1);
        assert_eq!(daily.plans.len(), 3);
        assert!(daily.plans[0].completed_today);
        assert_eq!(
            daily.plans[0].next_reading.as_ref().unwrap().references,
            "John 2"
        );
        assert!(daily.plans[1].next_reading.as_ref().unwrap().url.is_none());
        assert!(daily.plans[2].complete);
        assert!(daily.plans[2].next_reading.is_none());
    }

    #[test]
    fn rejects_invalid_or_incomplete_payloads() {
        assert!(parse_daily(b"not json").is_err());
        assert!(parse_daily(br#"{"verse":{"reference":"","text":"Hi"}}"#).is_err());
        assert!(parse_daily(br#"{"verse":{"reference":"John 1:1","text":""}}"#).is_err());
    }

    #[test]
    fn builds_timeline_events_for_verse_and_reading_plans() {
        let daily = parse_daily(SAMPLE_JSON.as_bytes()).unwrap();
        let now = "2026-12-27T13:48:00"
            .parse::<chrono::NaiveDateTime>()
            .unwrap()
            .and_local_timezone(Local)
            .unwrap();
        let events = timeline_events(&daily, now);
        assert_eq!(events.len(), 4);
        assert_eq!(events[0].source, Source::VerseByDawn);
        assert_eq!(events[0].title, "Psalms 46:10 · WEBC");
        assert!(events[0].detail.starts_with("Be still"));
        assert_eq!(events[0].at.format("%H:%M").to_string(), "06:00");

        assert_eq!(events[1].title, "✓ The Gospel of John");
        assert_eq!(events[1].detail, "Done · D2 John 2 (1/21)");
        assert_eq!(events[1].at.format("%H:%M").to_string(), "18:00");

        assert_eq!(events[2].title, "Proverbs");
        assert_eq!(events[2].detail, "Day 5 Proverbs 5 · 4/31");
        assert_eq!(events[2].at.format("%H:%M").to_string(), "18:00");

        assert_eq!(events[3].title, "✓ Jude");
        assert_eq!(events[3].detail, "Complete · 1/1");
        assert_eq!(events[3].at.format("%H:%M").to_string(), "18:00");
    }

    #[test]
    fn validates_base_urls_and_defaults_to_versebydawn_com() {
        assert_eq!(effective_base_url(""), DEFAULT_BASE_URL);
        assert_eq!(
            effective_base_url("https://versebydawn.com/"),
            "https://versebydawn.com"
        );
        assert!(valid_base_url(""));
        assert!(valid_base_url("https://versebydawn.com"));
        assert!(valid_base_url("http://127.0.0.1:4000"));
        assert!(!valid_base_url("http://example.com"));
        assert!(!valid_base_url("https://user:pass@versebydawn.com"));
        assert!(!valid_base_url("file:///etc/passwd"));
    }

    #[test]
    fn fetch_sends_bearer_token_and_handles_200_and_401() {
        let server = Server::http("127.0.0.1:0").unwrap();
        let base = format!("http://{}", server.server_addr());
        let handle = std::thread::spawn(move || {
            for _ in 0..2 {
                let req = server.recv().unwrap();
                assert_eq!(req.url(), "/api/daily");
                let auth = req
                    .headers()
                    .iter()
                    .find(|h| h.field.equiv("Authorization"))
                    .map(|h| h.value.as_str().to_owned());
                if auth.as_deref() == Some("Bearer vbd_good_token") {
                    let mut resp = Response::from_string(SAMPLE_JSON).with_status_code(200);
                    resp.add_header(
                        Header::from_bytes("Content-Type", "application/json").unwrap(),
                    );
                    req.respond(resp).unwrap();
                } else {
                    req.respond(Response::from_string("Unauthorized").with_status_code(401))
                        .unwrap();
                }
            }
        });

        assert_eq!(fetch(&base, ""), Err("Add Verse by Dawn token"));
        let ok = fetch(&base, "vbd_good_token").unwrap();
        assert_eq!(ok.verse.reference, "Psalms 46:10");
        assert_eq!(
            fetch(&base, "vbd_bad_token"),
            Err("Invalid Verse by Dawn token")
        );
        handle.join().unwrap();
    }

    #[test]
    fn next_refresh_wait_shortens_near_midnight() {
        let late = "2026-12-27T23:55:00"
            .parse::<chrono::NaiveDateTime>()
            .unwrap()
            .and_local_timezone(Local)
            .unwrap();
        assert_eq!(
            next_refresh_wait(late, 15),
            std::time::Duration::from_secs(305)
        );
        let midday = "2026-12-27T12:00:00"
            .parse::<chrono::NaiveDateTime>()
            .unwrap()
            .and_local_timezone(Local)
            .unwrap();
        assert_eq!(
            next_refresh_wait(midday, 15),
            std::time::Duration::from_secs(900)
        );
    }
}
