//! Google credentials and refresh tokens stay in gog's local keyring.
use super::{calendar, cli_command, message, Config, Content, Event, Reading, Result, Source};
use chrono::{DateTime, Local, NaiveDate, NaiveDateTime, TimeDelta, TimeZone};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::HashSet;

#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub struct Calendar {
    account: String,
    id: String,
    name: String,
}

pub fn validate(c: &Config) -> Result<()> {
    let valid = |s: &str| {
        !s.is_empty()
            && !s.starts_with('-')
            && s.len() <= 512
            && !s.chars().any(|ch| ch.is_control() || ch.is_whitespace())
    };
    let mut accounts = HashSet::new();
    let mut calendars = HashSet::new();
    if c.gmail.len() > 16
        || c.google_calendars.len() > 64
        || c.gmail
            .iter()
            .any(|a| !valid(a) || !a.contains('@') || !accounts.insert(a))
        || c.google_calendars.iter().any(|cal| {
            !valid(&cal.account)
                || !cal.account.contains('@')
                || !valid(&cal.id)
                || cal.name.len() > 512
                || !calendars.insert((&cal.account, &cal.id))
        })
    {
        return Err("Check Google accounts and calendars (up to 16 inboxes and 64 calendars).");
    }
    Ok(())
}

fn gog(account: Option<&str>, args: &[&str]) -> Result<Value> {
    let mut cmd = cli_command();
    cmd.args(["30", "gog", "--no-input", "--json"]);
    if let Some(account) = account {
        cmd.arg(format!("--account={account}"));
    }
    let output = cmd.args(args).output().map_err(|_| "Cannot run timeout")?;
    match output.status.code() {
        Some(0) => serde_json::from_slice(&output.stdout).map_err(|_| "Invalid gog response"),
        Some(127) => Err("Install gog on PiHome to connect Google."),
        Some(124) => Err("Google request timed out."),
        _ => Err("Check Google access with gog auth list --check on PiHome."),
    }
}

fn list<'a>(data: &'a Value, key: &str) -> Result<&'a [Value]> {
    match data.get(key) {
        Some(Value::Null) => Ok(&[]),
        Some(Value::Array(items)) => Ok(items),
        _ => Err("Unexpected gog response"),
    }
}

pub fn discover() -> Result<Value> {
    let data = gog(None, &["auth", "list"])?;
    let mut gmail = Vec::new();
    let mut calendars = Vec::new();
    let mut failed = Vec::new();
    for item in list(&data, "accounts")? {
        let Some(account) = item["email"].as_str() else {
            continue;
        };
        let has = |service: &str| {
            item["services"]
                .as_array()
                .is_none_or(|s| s.is_empty() || s.iter().any(|v| v == service))
        };
        if has("gmail") && !gmail.contains(&account) {
            gmail.push(account);
        }
        if !has("calendar") {
            continue;
        }
        let response = gog(Some(account), &["calendar", "calendars", "--all"]);
        let Ok(items) = response
            .as_ref()
            .map_err(|e| *e)
            .and_then(|v| list(v, "calendars"))
        else {
            failed.push(account);
            continue;
        };
        for cal in items {
            let Some(id) = cal["id"].as_str() else {
                continue;
            };
            if cal["accessRole"] == "freeBusyReader" {
                continue;
            }
            let name = cal["summaryOverride"]
                .as_str()
                .or(cal["summary"].as_str())
                .unwrap_or(id);
            calendars.push(Calendar {
                account: account.into(),
                id: id.into(),
                name: name.into(),
            });
        }
    }
    Ok(json!({"gmail":gmail,"google_calendars":calendars,"failed":failed}))
}

fn inbox(data: &Value, account: &str) -> Result<Vec<Event>> {
    list(data, "messages")?
        .iter()
        .map(|m| {
            let at = m["internalDateIso"]
                .as_str()
                .and_then(|s| DateTime::parse_from_rfc3339(s).ok())
                .map(|dt| dt.with_timezone(&Local))
                .or_else(|| {
                    NaiveDateTime::parse_from_str(m["date"].as_str()?, "%Y-%m-%d %H:%M")
                        .ok()
                        .map(|dt| dt.and_utc().with_timezone(&Local))
                })
                .ok_or("Invalid Gmail timestamp")?;
            Ok(Event {
                source: Source::Gmail,
                at,
                title: m["subject"]
                    .as_str()
                    .filter(|s| !s.is_empty())
                    .unwrap_or("(No subject)")
                    .into(),
                detail: m["from"].as_str().unwrap_or(account).into(),
                content: Content {
                    topic: None,
                    body: format!("Inbox: {account}\n{}", message(m)),
                },
            })
        })
        .collect()
}

fn appointments(data: &Value, cal: &Calendar) -> Result<Vec<Event>> {
    list(data, "events")?
        .iter()
        .filter(|e| e["status"] != "cancelled")
        .map(|e| {
            let start = &e["start"];
            let at = if let Some(date) = start["date"].as_str() {
                NaiveDate::parse_from_str(date, "%Y-%m-%d")
                    .ok()
                    .and_then(|d| d.and_hms_opt(0, 0, 0))
                    .and_then(|d| Local.from_local_datetime(&d).earliest())
            } else {
                start["dateTime"]
                    .as_str()
                    .and_then(|s| DateTime::parse_from_rfc3339(s).ok())
                    .map(|dt| dt.with_timezone(&Local))
            }
            .ok_or("Invalid Google Calendar timestamp")?;
            let fields = json!({"ends_at":e["end"]["dateTime"],"all_day":start["date"].is_string(),
            "location":e["location"],"description":e["description"],"link":e["hangoutLink"]});
            Ok(Event {
                source: Source::GoogleCalendar,
                at,
                title: e["summary"].as_str().unwrap_or("(No title)").into(),
                detail: e["location"]
                    .as_str()
                    .filter(|s| !s.is_empty())
                    .unwrap_or(&cal.name)
                    .into(),
                content: Content {
                    topic: None,
                    body: format!(
                        "Calendar: {} ({})\n{}",
                        cal.name,
                        cal.account,
                        calendar(&fields, at)
                    ),
                },
            })
        })
        .collect()
}

pub(super) fn fetch(source: Source, c: &Config) -> Result<Reading> {
    let mut reading = Reading::default();
    let mut last_error = None;
    let mut add = |result: Result<Vec<Event>>| match result {
        Ok(events) => reading.events.extend(events),
        Err(e) => {
            reading.unavailable += 1;
            last_error = Some(e);
        }
    };
    let count = if source == Source::Gmail {
        for account in &c.gmail {
            add(gog(
                Some(account),
                &[
                    "gmail",
                    "messages",
                    "search",
                    "in:inbox newer_than:1d",
                    "--max=50",
                    "--include-body",
                    "--include-recipients",
                    "--timezone=UTC",
                ],
            )
            .and_then(|data| inbox(&data, account)));
        }
        c.gmail.len()
    } else {
        let now = Local::now();
        let from = (now - TimeDelta::days(1)).to_rfc3339();
        let to = (now + TimeDelta::days(1)).to_rfc3339();
        for cal in &c.google_calendars {
            add(gog(
                Some(&cal.account),
                &[
                    "calendar",
                    "events",
                    &cal.id,
                    "--from",
                    &from,
                    "--to",
                    &to,
                    "--max=250",
                ],
            )
            .and_then(|data| appointments(&data, cal)));
        }
        c.google_calendars.len()
    };
    if let Some(err) = last_error.filter(|_| reading.unavailable == count) {
        return Err(err);
    }
    Ok(reading)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn family() -> Calendar {
        Calendar {
            account: "me@example.com".into(),
            id: "family@example.com".into(),
            name: "Family".into(),
        }
    }

    #[test]
    fn gmail_prefers_received_time_and_includes_inbox_in_detail() {
        let data = json!({"messages":[{"date":"2026-01-01 00:00","internalDateIso":"2026-01-02T12:05:00+01:00",
            "from":"Ana","body":"Hello","subject":"Lunch"}]});
        let events = inbox(&data, "me@example.com").unwrap();
        let event = &events[0];
        assert_eq!(event.at.to_utc().to_rfc3339(), "2026-01-02T11:05:00+00:00");
        assert_eq!(event.detail, "Ana");
        assert!(event.content.body.contains("me@example.com"));
        assert!(event.content.body.ends_with("Hello"));
        assert!(inbox(&json!({"messages":null}), "me@example.com")
            .unwrap()
            .is_empty());
    }

    #[test]
    fn all_day_dates_are_local_and_cancelled_instances_are_hidden() {
        let data = json!({"events":[{"status":"cancelled"},
            {"start":{"date":"2026-05-04"},"summary":"Trip"},
            {"start":{"dateTime":"2026-05-04T09:15:00-04:00"},"location":"Park"}]});
        let events = appointments(&data, &family()).unwrap();
        assert_eq!(events.len(), 2);
        assert_eq!(events[0].at.format("%F %R").to_string(), "2026-05-04 00:00");
        assert!(events[0].content.body.contains("All day"));
        assert_eq!(events[0].detail, "Family");
        assert_eq!(events[1].detail, "Park");
        assert_eq!(events[1].at.to_utc().format("%R").to_string(), "13:15");
    }

    #[test]
    fn selections_round_trip_and_refresh_independently() {
        let old = Config::default();
        let mut c = old.clone();
        c.gmail.push("me@example.com".into());
        assert!(c.changed(&old, Source::Gmail));
        assert!(!c.changed(&old, Source::GoogleCalendar));
        assert!(!c.changed(&old, Source::Email));
        c.google_calendars.push(family());
        assert!(validate(&c).is_ok());
        let saved: Config = serde_json::from_value(serde_json::to_value(&c).unwrap()).unwrap();
        assert!(saved == c);
        c.google_calendars.push(family());
        assert!(validate(&c).is_err());
        c.google_calendars[1].id = "--all".into();
        assert!(validate(&c).is_err());
    }
}
