use super::{
    apps::App,
    drawer::Panel,
    timeline::Source,
    ui::{Edge, Rect},
    HEIGHT,
};
use cairo::Context;
use std::{collections::BTreeSet, time::Duration};

const TOGGLE: Rect = Rect(8, 8, 48, 48);
const REFRESH: Rect = Rect(8, 64, 48, 48);
const APPS: Rect = Rect(8, 424, 48, 48);

pub enum Action {
    Drawer(Panel),
    Close(App),
    Refresh,
    Filter(Source),
}

fn slot(edge: Edge, rect: Rect) -> Rect {
    let Rect(x, y, w, h) = rect;
    Rect(x + edge.at(y + h / 2), y, w, h)
}

fn filters(edge: Edge) -> impl Iterator<Item = (Source, Rect)> {
    Source::FILTERS
        .into_iter()
        .enumerate()
        .map(move |(i, source)| {
            (
                source,
                slot(edge, Rect(8, HEIGHT as i32 - 56 * (i as i32 + 1), 48, 48)),
            )
        })
}

const CAPACITY: usize = 3;
const MOTION: Duration = Duration::from_millis(160);

#[derive(Default)]
pub struct Shortcuts {
    // Track open apps separately so an evicted shortcut stays out until reopened.
    open: BTreeSet<App>,
    // Bottom to top, with the starting y of each moving icon.
    items: Vec<(App, i32)>,
    departing: Option<(App, i32)>,
    remaining: Duration,
}

impl Shortcuts {
    fn row(index: usize) -> i32 {
        APPS.1 - 56 * (index as i32 + 1)
    }

    pub fn animating(&self) -> bool {
        !self.remaining.is_zero()
    }

    fn progress(&self) -> f64 {
        let t = 1. - self.remaining.div_duration_f64(MOTION);
        t * t * (3. - 2. * t)
    }

    pub fn update(&mut self, delta: Duration, states: impl IntoIterator<Item = (App, bool)>) {
        self.remaining = self.remaining.saturating_sub(delta);
        for (app, active) in states {
            if active {
                if !self.open.insert(app) {
                    continue;
                }
                self.begin_motion();
                if self.items.len() == CAPACITY {
                    self.items.remove(0);
                }
                let start = Self::row(self.items.len()) - 16;
                let y = self.items.last().map_or(start, |&(_, y)| start.min(y - 56));
                self.items.push((app, y));
                self.departing = None;
            } else if self.open.remove(&app) {
                if let Some(i) = self.items.iter().position(|&(item, _)| item == app) {
                    self.begin_motion();
                    self.departing = Some(self.items.remove(i));
                }
            }
        }
    }

    fn begin_motion(&mut self) {
        // Start from the displayed positions even on consecutive quick taps.
        let t = self.progress();
        for (i, (_, y)) in self.items.iter_mut().enumerate() {
            *y = Self::position(i, *y, t);
        }
        self.remaining = MOTION;
    }

    fn position(index: usize, from: i32, t: f64) -> i32 {
        from + ((Self::row(index) - from) as f64 * t).round() as i32
    }

    fn slots(&self, edge: Edge) -> impl Iterator<Item = (App, Rect)> + '_ {
        let t = self.progress();
        self.items.iter().enumerate().map(move |(i, &(app, from))| {
            let y = Self::position(i, from, t);
            (app, slot(edge, Rect(8, y, 48, 48)))
        })
    }

    fn draw(&self, c: &Context, edge: Edge) -> Result<(), cairo::Error> {
        let scale = 1. - self.progress() * 2.;
        if let Some((app, y)) = self.departing.filter(|_| scale > 0.) {
            slot(edge, Rect(8, y, 48, 48)).draw(c, || {
                c.translate(24., 24.);
                c.scale(scale, scale);
                c.translate(-24., -24.);
                app.icon(c)
            })?;
        }
        for (app, bounds) in self.slots(edge) {
            bounds.draw(c, || app.icon(c))?;
        }
        Ok(())
    }
}

pub fn tap(
    x: i32,
    y: i32,
    edge: Edge,
    reveal: f64,
    panel: Panel,
    shortcuts: &Shortcuts,
) -> Option<Action> {
    if slot(edge, TOGGLE).local(x, y).is_some() {
        return Some(Action::Drawer(if reveal < 0.5 {
            Panel::Timeline
        } else {
            panel
        }));
    }
    if reveal < 0.5 {
        if slot(edge, APPS).local(x, y).is_some() {
            return Some(Action::Drawer(Panel::Apps));
        }
        return shortcuts
            .slots(edge)
            .find_map(|(app, bounds)| bounds.local(x, y).map(|_| Action::Close(app)));
    }
    if panel != Panel::Timeline {
        return None;
    }
    if slot(edge, REFRESH).local(x, y).is_some() {
        return Some(Action::Refresh);
    }
    filters(edge).find_map(|(source, slot)| slot.local(x, y).map(|_| Action::Filter(source)))
}

pub fn draw(
    c: &Context,
    edge: Edge,
    reveal: f64,
    panel: Panel,
    refreshing: Option<f64>,
    shortcuts: &Shortcuts,
) -> Result<(), cairo::Error> {
    super::ui::dithered_paper(c, 0.)?;

    let opacity = reveal.min(1.);
    c.set_source_rgba(1., 1., 1., 0.65 * opacity);
    c.paint()?;
    if opacity < 0.5 {
        c.push_group();
        slot(edge, TOGGLE).draw(c, || timeline_icon(c))?;
        shortcuts.draw(c, edge)?;
        slot(edge, APPS).draw(c, || apps_icon(c))?;
        c.pop_group_to_source()?;
        c.paint_with_alpha(1. - 2. * opacity)?;
    }
    if opacity > 0.5 {
        c.push_group();
        slot(edge, TOGGLE).draw(c, || {
            c.set_source_rgb(0., 0., 0.);
            c.set_line_width(4.);
            c.move_to(12., 12.);
            c.line_to(36., 36.);
            c.move_to(36., 12.);
            c.line_to(12., 36.);
            c.stroke()
        })?;
        if panel == Panel::Timeline {
            slot(edge, REFRESH).draw(c, || refresh_icon(c, refreshing))?;
            for (source, slot) in filters(edge) {
                slot.draw(c, || {
                    c.set_source_rgb(0., 0., 0.);
                    source.draw_icon(c, 24., 24., 1.5)
                })?;
            }
        }
        c.pop_group_to_source()?;
        c.paint_with_alpha(2. * opacity - 1.)?;
    }
    Ok(())
}

// Draw after both panels so the marker straddles the divider.
pub fn draw_filter_indicator(
    c: &Context,
    border: Edge,
    reveal: f64,
    filter: Option<Source>,
) -> Result<(), cairo::Error> {
    if reveal > 0.5 {
        if let Some((_, slot)) = filters(border).find(|(source, _)| Some(*source) == filter) {
            let center = slot.1 + slot.3 / 2;
            let top = center - 18;
            let bottom = center + 18;
            c.set_source_rgba(1. / 3., 1. / 3., 1. / 3., (2. * reveal - 1.).min(1.));
            c.set_line_width(4.);
            c.move_to(border.at(top).into(), top.into());
            c.line_to(border.at(bottom).into(), bottom.into());
            c.stroke()?;
        }
    }
    Ok(())
}

// A smiling pocket carrying three little app tiles.
fn apps_icon(c: &Context) -> Result<(), cairo::Error> {
    for (ink, pad) in [(1., 2.), (0., 0.)] {
        c.set_source_rgb(ink, ink, ink);
        for (x, y, w, h) in [
            (6., 10., 9., 8.),
            (19., 4., 10., 14.),
            (33., 8., 9., 10.),
            (4., 18., 40., 20.),
            (8., 38., 32., 4.),
        ] {
            c.rectangle(x - pad, y - pad, w + 2. * pad, h + 2. * pad);
        }
        c.fill()?;
    }
    c.set_source_rgb(1., 1., 1.);
    c.rectangle(8., 18., 32., 4.);
    c.rectangle(14., 26., 4., 6.);
    c.rectangle(30., 26., 4., 6.);
    c.rectangle(20., 32., 2., 2.);
    c.rectangle(22., 34., 4., 2.);
    c.rectangle(26., 32., 2., 2.);
    c.fill()
}

fn refresh_icon(c: &Context, refreshing: Option<f64>) -> Result<(), cairo::Error> {
    use std::f64::consts::{PI, TAU};
    c.set_source_rgb(0., 0., 0.);
    if refreshing.is_some() {
        c.paint()?;
        c.set_source_rgb(1., 1., 1.);
    }
    c.translate(24., 24.);
    c.rotate(refreshing.unwrap_or_default() * TAU);
    c.set_line_width(4.);
    for _ in 0..2 {
        c.arc(0., 0., 14., PI + 0.25, TAU - 0.55);
        c.stroke()?;
        c.move_to(4., -6.);
        c.line_to(14., -6.);
        c.line_to(14., -16.);
        c.stroke()?;
        c.rotate(PI);
    }
    Ok(())
}

fn timeline_icon(c: &Context) -> Result<(), cairo::Error> {
    // A little messenger with a stepped tail and three trailing feed lines.
    c.move_to(16., 10.);
    for (x, y) in [
        (40., 10.),
        (40., 14.),
        (44., 14.),
        (44., 30.),
        (40., 30.),
        (40., 34.),
        (26., 34.),
        (26., 38.),
        (22., 38.),
        (22., 42.),
        (18., 42.),
        (18., 34.),
        (16., 34.),
        (16., 30.),
        (12., 30.),
        (12., 14.),
        (16., 14.),
    ] {
        c.line_to(x, y);
    }
    c.close_path();
    c.set_source_rgb(1., 1., 1.);
    c.set_line_width(8.);
    c.stroke_preserve()?;
    c.fill_preserve()?;
    c.set_source_rgb(0., 0., 0.);
    c.set_line_width(4.);
    c.stroke()?;
    for x in [22., 32.] {
        c.rectangle(x, 16., 4., 6.);
        c.rectangle(x, 24., 4., 2.);
    }
    c.rectangle(26., 26., 6., 2.);
    for (x, y) in [(2., 14.), (0., 20.), (4., 26.)] {
        c.rectangle(x, y, 8. - x, 4.);
    }
    c.fill()
}
