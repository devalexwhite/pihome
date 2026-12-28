mod icons;

use super::{
    ui::{Edge, Fonts},
    HEIGHT,
};
use cairo::Context;
use chrono::{DateTime, Local, TimeDelta};
use std::time::Duration;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Source {
    Rss,
    Email,
    Weather,
    Calendar,
    VerseByDawn,
}

impl Source {
    pub const ALL: [Self; 5] = [
        Self::Rss,
        Self::Email,
        Self::Weather,
        Self::Calendar,
        Self::VerseByDawn,
    ];
}

#[derive(Clone, Debug)]
pub struct Event {
    pub at: DateTime<Local>,
    pub source: Source,
    pub title: String,
    pub detail: String,
}

const ROW: i32 = 56;
const CENTER: i32 = 270;
const TOP: i32 = CENTER - 3 * ROW - ROW / 2;
const BOTTOM: i32 = CENTER + 3 * ROW + ROW / 2;

enum Kind<'a> {
    Now,
    Day,
    Event(&'a Event),
}

struct Row<'a> {
    at: DateTime<Local>,
    kind: Kind<'a>,
}

struct List<'a> {
    rows: Vec<Row<'a>>,
    now: i32,
}

impl<'a> List<'a> {
    fn new(now: DateTime<Local>, filter: Option<Source>, events: &'a [Event]) -> Self {
        let start = now - TimeDelta::days(1);
        let end = now + TimeDelta::days(1);
        let mut items = vec![Row {
            at: now,
            kind: Kind::Now,
        }];
        for event in events {
            let at = event.at;
            let scheduled = matches!(
                event.source,
                Source::Calendar | Source::Weather | Source::VerseByDawn
            );
            if filter.is_none_or(|s| s == event.source)
                && at >= start
                && at <= end
                && (scheduled || at <= now)
            {
                items.push(Row {
                    at,
                    kind: Kind::Event(event),
                });
            }
        }
        items.sort_by_key(|item| item.at);
        let mut rows = Vec::new();
        let mut previous = None;
        let mut now_index = 0;
        for item in items {
            if previous.is_some_and(|day| day != item.at.date_naive()) {
                rows.push(Row {
                    at: item.at,
                    kind: Kind::Day,
                });
            }
            previous = Some(item.at.date_naive());
            if matches!(item.kind, Kind::Now) {
                now_index = rows.len() as i32;
            }
            rows.push(item);
        }
        Self {
            rows,
            now: now_index,
        }
    }

    fn clamp(&self, offset: i32) -> i32 {
        // Keep the current time centered even when a filter has few results.
        let before = self.now * ROW;
        let after = (self.rows.len() as i32 - self.now - 1) * ROW;
        offset.clamp((3 * ROW - before).min(0), (after - 3 * ROW).max(0))
    }

    fn first_y(&self, offset: i32) -> i32 {
        CENTER - self.now * ROW - self.clamp(offset)
    }
}

fn day_label(at: DateTime<Local>, now: DateTime<Local>) -> &'static str {
    match (at.date_naive() - now.date_naive()).num_days() {
        -1 => "Yesterday",
        0 => "Today",
        1 => "Tomorrow",
        _ => "Other day",
    }
}

#[derive(Default)]
enum Refresh {
    #[default]
    Idle,
    Requested,
    Waiting,
    Finished {
        failed: bool,
        show_at: Duration,
    },
}

// A short wind-up, a snap forward and two smaller rebounds, in 30 ms beats.
fn spring(seconds: f64) -> f64 {
    const POSES: [f64; 11] = [0., -3., -5., 4., 13., 10., 3., -3., -2., 1., 0.];
    let beat = seconds.max(0.) / 0.03;
    let i = beat as usize;
    if i + 1 >= POSES.len() {
        return 0.;
    }
    (POSES[i] + (POSES[i + 1] - POSES[i]) * beat.fract()).round()
}

#[derive(Default)]
pub struct Timeline {
    pub filter: Option<Source>,
    offset: i32,
    refresh: Refresh,
    started: Duration,
    age: Duration,
    pub events: Vec<Event>,
}
impl Timeline {
    pub fn refresh(&mut self, now: Duration) {
        if self.refresh_seconds().is_none() {
            self.refresh = Refresh::Requested;
            self.started = now;
            self.age = Duration::ZERO;
        }
    }

    pub fn take_request(&mut self) -> bool {
        if matches!(self.refresh, Refresh::Requested) {
            self.refresh = Refresh::Waiting;
            return true;
        }
        false
    }

    pub fn finish_refresh(&mut self, now: Duration, failed: bool) {
        if matches!(self.refresh, Refresh::Waiting) {
            self.refresh = Refresh::Finished {
                failed,
                show_at: (now - self.started).max(Duration::from_millis(720)),
            };
        }
    }

    pub fn update(&mut self, now: Duration) {
        self.age = now - self.started;
        if let Refresh::Finished { failed, show_at } = self.refresh {
            if self.age >= show_at + Duration::from_millis(if failed { 3500 } else { 1100 }) {
                self.refresh = Refresh::Idle;
            }
        }
    }

    pub fn refresh_seconds(&self) -> Option<f64> {
        match self.refresh {
            Refresh::Idle => None,
            Refresh::Finished { show_at, .. } if self.age >= show_at => None,
            _ => Some(self.age.as_secs_f64()),
        }
    }

    pub fn animating(&self) -> bool {
        !matches!(self.refresh, Refresh::Idle)
    }

    pub fn reset(&mut self) {
        self.filter = None;
        self.offset = 0;
    }
    pub fn toggle_filter(&mut self, source: Source) {
        self.offset = 0;
        self.filter = (self.filter != Some(source)).then_some(source);
    }

    pub fn scroll(&mut self, y: i32, delta: i32, now: DateTime<Local>) {
        if (61..HEIGHT as i32).contains(&y) {
            let list = List::new(now, self.filter, &self.events);
            self.offset = list.clamp(self.offset.saturating_add(delta));
        }
    }

    pub fn draw(
        &self,
        c: &Context,
        fonts: &Fonts,
        edge: Edge,
        now: DateTime<Local>,
    ) -> Result<(), cairo::Error> {
        let list = List::new(now, self.filter, &self.events);
        let first_y = list.first_y(self.offset);
        c.set_source_rgb(1., 1., 1.);
        c.paint()?;
        c.set_source_rgb(0., 0., 0.);
        c.set_line_width(1.);
        c.move_to(0.5, 0.);
        c.line_to(edge.bottom as f64 + 0.5, HEIGHT.into());
        c.stroke()?;
        c.rectangle((edge.at(60) + 16).into(), 60., 368., 1.);
        c.fill()?;
        let header = edge.at(32) as f64;
        c.set_font_face(&fonts.primary);
        c.set_font_size(48.);
        c.move_to(header + 16., 44.);
        c.show_text("Timeline")?;

        c.set_font_face(&fonts.secondary);
        c.set_font_size(16.);
        let motion = if let Some(seconds) = self.refresh_seconds() {
            c.move_to(header + 244., 38.);
            c.show_text("Refreshing")?;
            for i in 0..3 {
                let hop = spring(seconds % 0.72 - i as f64 * 0.09);
                c.rectangle(header + 350. + i as f64 * 12., 33. - hop, 6., 6.);
            }
            c.fill()?;
            seconds
        } else if let Refresh::Finished { failed, show_at } = self.refresh {
            let status = if failed {
                "Some sources failed"
            } else {
                "Updated"
            };
            c.move_to(header + 384. - c.text_extents(status)?.x_advance(), 38.);
            c.show_text(status)?;
            (self.age - show_at).as_secs_f64()
        } else {
            -1.
        };
        let (left, _, right, _) = c.clip_extents()?;
        c.rectangle(left, TOP.into(), right - left, (BOTTOM - TOP).into());
        c.clip();
        if list.rows.len() == 1 {
            c.set_source_rgb(0.33, 0.33, 0.33);
            c.move_to((edge.at(328) + 16).into(), 328.);
            c.show_text("No events in this window")?;
        }
        let row_shift = |center: i32| {
            let delay = (center - TOP) as f64 / ROW as f64 * 0.045;
            spring(motion - delay)
        };
        for (i, row) in list.rows.iter().enumerate() {
            let center = first_y + i as i32 * ROW;
            if center + ROW / 2 <= TOP || center - ROW / 2 >= BOTTOM {
                continue;
            }
            let x = edge.at(center) as f64 + row_shift(center);
            let y = center as f64;
            c.set_source_rgb(0., 0., 0.);
            let event = match row.kind {
                Kind::Now => {
                    c.rectangle(x + 16., y - 14., 64., 28.);
                    c.rectangle(x + 80., y, 24., 1.);
                    c.rectangle(x + 164., y, 220., 1.);
                    c.fill()?;
                    c.move_to(x + 120., y + 6.);
                    c.show_text("Now")?;
                    c.set_source_rgb(1., 1., 1.);
                    c.move_to(x + 23., y + 6.);
                    c.show_text(&row.at.format("%H:%M").to_string())?;
                    continue;
                }
                Kind::Day => {
                    c.set_source_rgb(0.93, 0.93, 0.93);
                    c.rectangle(x + 16., y - 16., 368., 32.);
                    c.fill()?;
                    c.set_source_rgb(0., 0., 0.);
                    c.move_to(x + 24., y + 6.);
                    c.show_text(&format!(
                        "{} · {}",
                        day_label(row.at, now),
                        row.at.format("%a, %b %-d")
                    ))?;
                    continue;
                }
                Kind::Event(event) => event,
            };
            if i > 0 && center - ROW >= TOP && matches!(list.rows[i - 1].kind, Kind::Event(_)) {
                c.set_source_rgb(0.75, 0.75, 0.75);
                c.move_to(
                    edge.at(center - 40) as f64 + 92.5 + row_shift(center - ROW),
                    y - 40.,
                );
                c.line_to(
                    edge.at(center - 16) as f64 + 92.5 + row_shift(center),
                    y - 16.,
                );
                c.stroke()?;
            }
            c.set_source_rgb(0., 0., 0.);
            c.move_to(x + 16., y + 6.);
            c.show_text(&row.at.format("%H:%M").to_string())?;
            event.source.draw_icon(c, x + 92., y, 1.)?;
            c.move_to(x + 120., y - 4.);
            c.show_text(&event.title)?;
            c.set_source_rgb(1. / 3., 1. / 3., 1. / 3.);
            c.move_to(x + 120., y + 16.);
            c.show_text(&event.detail)?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture(now: DateTime<Local>) -> Vec<Event> {
        (-24i64..=24)
            .map(|h| Event {
                at: now + TimeDelta::hours(h),
                source: Source::ALL[h.rem_euclid(Source::ALL.len() as i64) as usize],
                title: String::new(),
                detail: String::new(),
            })
            .collect()
    }
    #[test]
    fn events_are_chronological_and_every_source_can_be_isolated() {
        let mut timeline = Timeline::default();
        let now = Local::now();
        timeline.events = fixture(now);
        for source in Source::ALL {
            timeline.toggle_filter(source);
            let list = List::new(now, timeline.filter, &timeline.events);
            assert!(list.rows.iter().map(|r| r.at).is_sorted());
            for row in list.rows {
                if let Kind::Event(e) = row.kind {
                    assert_eq!(e.source, source);
                }
            }
            timeline.toggle_filter(source);
            assert_eq!(timeline.filter, None);
        }
    }

    #[test]
    fn now_anchor_and_rolling_day_limits() {
        let now = "2026-12-27T13:48:00"
            .parse::<chrono::NaiveDateTime>()
            .unwrap()
            .and_local_timezone(Local)
            .unwrap();
        let events = fixture(now);
        let list = List::new(now, None, &events);
        assert_eq!(list.rows[list.now as usize].at, now);
        assert_eq!(list.first_y(0) + list.now * ROW, CENTER);
        assert_eq!(list.first_y(i32::MIN), CENTER - 3 * ROW);
        assert_eq!(
            list.first_y(i32::MAX) + (list.rows.len() as i32 - 1) * ROW,
            CENTER + 3 * ROW
        );
        assert!(list.rows.first().unwrap().at.date_naive() < now.date_naive());
        assert!(list.rows.last().unwrap().at.date_naive() > now.date_naive());
        for row in list.rows {
            assert!((row.at - now).abs() <= TimeDelta::days(1));
            if let Kind::Event(e) = row.kind {
                assert!(
                    row.at <= now
                        || matches!(
                            e.source,
                            Source::Weather | Source::Calendar | Source::VerseByDawn
                        )
                );
            }
        }
    }

    #[test]
    fn exact_time_splits_events_within_the_same_hour() {
        let now = "2026-12-27T13:48:00"
            .parse::<chrono::NaiveDateTime>()
            .unwrap()
            .and_local_timezone(Local)
            .unwrap();
        let events = vec![
            Event {
                at: now - TimeDelta::minutes(20),
                source: Source::Email,
                title: "Earlier this hour".into(),
                detail: String::new(),
            },
            Event {
                at: now + TimeDelta::minutes(7),
                source: Source::Calendar,
                title: "Later this hour".into(),
                detail: String::new(),
            },
        ];
        let list = List::new(now, None, &events);
        assert_eq!(list.now, 1);
        assert_eq!(list.rows[0].at, now - TimeDelta::minutes(20));
        assert_eq!(list.rows[1].at, now);
        assert_eq!(list.rows[2].at, now + TimeDelta::minutes(7));
    }

    #[test]
    fn scroll_is_bounded_and_reopening_recenters() {
        let mut timeline = Timeline::default();
        let now = Local::now();
        timeline.events = fixture(now);
        timeline.reset();
        timeline.scroll(32, ROW, now);
        assert_eq!(timeline.offset, 0);
        timeline.scroll(200, i32::MIN, now);
        assert!(timeline.offset < 0);
        timeline.scroll(200, i32::MAX, now);
        assert!(timeline.offset > 0);

        timeline.reset();
        assert_eq!(timeline.offset, 0);
        timeline.scroll(200, ROW, now);
        timeline.toggle_filter(Source::Email);
        assert_eq!(timeline.offset, 0);
    }
}
