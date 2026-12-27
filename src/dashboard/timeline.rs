mod icons;

use super::{
    ui::{Edge, Fonts},
    HEIGHT,
};
use cairo::Context;
use chrono::{DateTime, Local, TimeDelta, Timelike};
use std::time::Duration;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Source {
    X,
    Rss,
    Email,
    Weather,
    Calendar,
}

impl Source {
    pub const ALL: [Self; 5] = [
        Self::X,
        Self::Rss,
        Self::Email,
        Self::Weather,
        Self::Calendar,
    ];
}

struct Event {
    time: (u32, u32),
    source: Source,
    title: &'static str,
    detail: &'static str,
}

const SAMPLES: &[Event] = &[
    Event {
        time: (7, 52),
        source: Source::Weather,
        title: "Sunrise",
        detail: "Hilliard, OH",
    },
    Event {
        time: (8, 15),
        source: Source::Rss,
        title: "A field guide to owls",
        detail: "The Birding Journal",
    },
    Event {
        time: (9, 20),
        source: Source::Email,
        title: "Photos from the cabin",
        detail: "Maya Chen",
    },
    Event {
        time: (10, 30),
        source: Source::Calendar,
        title: "Coffee with Sam",
        detail: "Briar Street Café",
    },
    Event {
        time: (11, 8),
        source: Source::X,
        title: "The north trail is open",
        detail: "@metroparks",
    },
    Event {
        time: (13, 40),
        source: Source::Weather,
        title: "Rain starts",
        detail: "Light showers",
    },
    Event {
        time: (15, 10),
        source: Source::Weather,
        title: "Rain stops",
        detail: "Partly cloudy",
    },
    Event {
        time: (17, 14),
        source: Source::Weather,
        title: "Sunset",
        detail: "Hilliard, OH",
    },
    Event {
        time: (18, 30),
        source: Source::Calendar,
        title: "Dinner with Alex",
        detail: "Old Hilliard",
    },
    Event {
        time: (20, 15),
        source: Source::Email,
        title: "Weekend reading list",
        detail: "Jordan Park",
    },
    Event {
        time: (21, 30),
        source: Source::Calendar,
        title: "Evening walk",
        detail: "Heritage Trail",
    },
];

const ROW: i32 = 56;
const CENTER: i32 = 270;
const TOP: i32 = CENTER - 3 * ROW - ROW / 2;
const BOTTOM: i32 = CENTER + 3 * ROW + ROW / 2;

enum Kind {
    Hour,
    Day,
    Event(&'static Event),
}

struct Row {
    at: DateTime<Local>,
    kind: Kind,
}

struct List {
    rows: Vec<Row>,
    hour: i32,
}

impl List {
    fn new(now: DateTime<Local>, filter: Option<Source>) -> Self {
        let start = now - TimeDelta::days(1);
        let end = now + TimeDelta::days(1);
        let hour = now
            - TimeDelta::minutes(now.minute() as i64)
            - TimeDelta::seconds(now.second() as i64)
            - TimeDelta::nanoseconds(now.nanosecond() as i64);
        let mut items = vec![Row {
            at: hour,
            kind: Kind::Hour,
        }];
        for date in start
            .date_naive()
            .iter_days()
            .take_while(|d| *d <= end.date_naive())
        {
            for event in SAMPLES {
                if filter.is_some_and(|s| s != event.source) {
                    continue;
                }
                let (h, m) = event.time;
                let Some(at) = date
                    .and_hms_opt(h, m, 0)
                    .unwrap()
                    .and_local_timezone(Local)
                    .earliest()
                else {
                    continue;
                };
                let scheduled = matches!(event.source, Source::Calendar | Source::Weather);
                if at >= start && at <= end && (scheduled || at <= now) {
                    items.push(Row {
                        at,
                        kind: Kind::Event(event),
                    });
                }
            }
        }
        items.sort_by_key(|item| item.at);
        let mut rows = Vec::new();
        let mut previous = None;
        let mut hour = 0;
        for item in items {
            if previous.is_some_and(|day| day != item.at.date_naive()) {
                rows.push(Row {
                    at: item.at,
                    kind: Kind::Day,
                });
            }
            previous = Some(item.at.date_naive());
            if matches!(item.kind, Kind::Hour) {
                hour = rows.len() as i32;
            }
            rows.push(item);
        }
        Self { rows, hour }
    }

    fn clamp(&self, offset: i32) -> i32 {
        // Keep the hour centered even when a filter has few results.
        let before = self.hour * ROW;
        let after = (self.rows.len() as i32 - self.hour - 1) * ROW;
        offset.clamp((3 * ROW - before).min(0), (after - 3 * ROW).max(0))
    }

    fn first_y(&self, offset: i32) -> i32 {
        CENTER - self.hour * ROW - self.clamp(offset)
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

// Fraction of the journey traveled by (top, bottom), every 30 ms.
// The top whips out first, then the bottom swings through and springs back.
const BEAT: Duration = Duration::from_millis(30);
const OPEN: &[(f64, f64)] = &[
    (0., 0.),
    (0.76, 0.),
    (0.94, 0.),
    (1.04, 0.10),
    (1.09, 0.65),
    (1.08, 0.86),
    (1.04, 1.),
    (1.01, 1.06),
    (1., 1.09),
    (1., 1.06),
    (1., 1.025),
    (1., 1.),
];
const CLOSE: &[(f64, f64)] = &[
    (0., 0.),
    (0.26, 0.),
    (0.54, 0.),
    (0.76, 0.05),
    (1., 0.52),
    (1., 0.80),
    (1., 1.),
];

#[derive(Default)]
pub struct Timeline {
    pub filter: Option<Source>,
    open: bool,
    offset: i32,
    from: (f64, f64),
    changed_at: Duration,
}

impl Timeline {
    pub fn toggle(&mut self, now: Duration) {
        self.from = self.reveal(now);
        self.changed_at = now;
        self.open = !self.open;
        if self.open {
            self.filter = None;
            self.offset = 0;
        }
    }

    pub fn toggle_filter(&mut self, source: Source) {
        self.offset = 0;
        self.filter = (self.filter != Some(source)).then_some(source);
    }

    fn keyframes(&self) -> &'static [(f64, f64)] {
        if self.open {
            OPEN
        } else {
            CLOSE
        }
    }

    pub fn animating(&self, now: Duration) -> bool {
        (self.open || self.from != (0., 0.))
            && now - self.changed_at < BEAT * (self.keyframes().len() - 1) as u32
    }

    pub fn reveal(&self, now: Duration) -> (f64, f64) {
        let frames = self.keyframes();
        let t = (now - self.changed_at).as_secs_f64() / BEAT.as_secs_f64();
        let end = if self.open { 1. } else { 0. };
        let i = t as usize;
        if i >= frames.len() - 1 {
            return (end, end);
        }
        let travel = |from: f64, a: f64, b: f64| from + (end - from) * (a + (b - a) * t.fract());
        (
            travel(self.from.0, frames[i].0, frames[i + 1].0),
            travel(self.from.1, frames[i].1, frames[i + 1].1),
        )
    }

    pub fn scroll(&mut self, y: i32, delta: i32, now: DateTime<Local>) {
        if self.open && (61..HEIGHT as i32).contains(&y) {
            let list = List::new(now, self.filter);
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
        let list = List::new(now, self.filter);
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
        let (left, _, right, _) = c.clip_extents()?;
        c.rectangle(left, TOP.into(), right - left, (BOTTOM - TOP).into());
        c.clip();
        for (i, row) in list.rows.iter().enumerate() {
            let center = first_y + i as i32 * ROW;
            if center + ROW / 2 <= TOP || center - ROW / 2 >= BOTTOM {
                continue;
            }
            let x = edge.at(center) as f64;
            let y = center as f64;
            c.set_source_rgb(0., 0., 0.);
            let event = match row.kind {
                Kind::Hour => {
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
                c.move_to(edge.at(center - 40) as f64 + 92.5, y - 40.);
                c.line_to(edge.at(center - 16) as f64 + 92.5, y - 16.);
                c.stroke()?;
            }
            c.set_source_rgb(0., 0., 0.);
            c.move_to(x + 16., y + 6.);
            c.show_text(&row.at.format("%H:%M").to_string())?;
            event.source.draw_icon(c, x + 92., y, 1.)?;
            c.move_to(x + 120., y - 4.);
            c.show_text(event.title)?;
            c.set_source_rgb(1. / 3., 1. / 3., 1. / 3.);
            c.move_to(x + 120., y + 16.);
            c.show_text(event.detail)?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn samples_are_chronological_and_every_source_can_be_isolated() {
        let mut timeline = Timeline::default();
        let now = Local::now();
        for source in Source::ALL {
            timeline.toggle_filter(source);
            let list = List::new(now, timeline.filter);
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
    fn hour_anchor_and_rolling_day_limits() {
        let now = "2026-12-27T13:48:00"
            .parse::<chrono::NaiveDateTime>()
            .unwrap()
            .and_local_timezone(Local)
            .unwrap();
        let list = List::new(now, None);
        assert_eq!(list.rows[list.hour as usize].at.hour(), 13);
        assert_eq!(list.first_y(0) + list.hour * ROW, CENTER);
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
                assert!(row.at <= now || matches!(e.source, Source::Weather | Source::Calendar));
            }
        }
    }

    #[test]
    fn scroll_is_bounded_and_reopening_recenters() {
        let mut timeline = Timeline::default();
        let now = Local::now();
        timeline.toggle(Duration::ZERO);
        timeline.scroll(32, ROW, now);
        assert_eq!(timeline.offset, 0);
        timeline.scroll(200, i32::MIN, now);
        assert!(timeline.offset < 0);
        timeline.scroll(200, i32::MAX, now);
        assert!(timeline.offset > 0);
        timeline.toggle(Duration::from_secs(1));
        timeline.toggle(Duration::from_secs(2));
        assert_eq!(timeline.offset, 0);
        timeline.scroll(200, ROW, now);
        timeline.toggle_filter(Source::Email);
        assert_eq!(timeline.offset, 0);
    }

    #[test]
    fn drawer_overshoots_settles_and_reverses_without_a_jump() {
        let mut timeline = Timeline::default();
        timeline.toggle(Duration::ZERO);
        assert!(timeline.animating(Duration::ZERO));
        let (top, bottom) = timeline.reveal(BEAT * 2);
        assert!(top > 0.9 && bottom == 0.);
        assert!(timeline.reveal(BEAT * 4).0 > 1.);
        assert!(timeline.reveal(BEAT * 8).1 > 1.);
        let settled = BEAT * 11;
        assert_eq!(timeline.reveal(settled), (1., 1.));
        assert!(!timeline.animating(settled));

        timeline.toggle(settled);
        let mid_close = settled + BEAT * 3;
        let before = timeline.reveal(mid_close);
        assert!(before.0 < before.1);
        timeline.toggle(mid_close);
        assert_eq!(timeline.reveal(mid_close), before);
        assert_eq!(timeline.reveal(mid_close + settled), (1., 1.));
    }
}
