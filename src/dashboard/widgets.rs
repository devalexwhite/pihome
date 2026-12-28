use super::{ui::Rect, HEIGHT, WIDTH};
use cairo::{Context, Extend, Filter, Format, ImageSurface, SurfacePattern};
use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, f64::consts::TAU, time::Duration};

pub const HOLD_DURATION: Duration = Duration::from_millis(400);
pub const DRAG_SLOP: i32 = 8;
const MARGIN: i32 = 16;
const LAUNCHER_WIDTH: i32 = 64;
const PAD: i32 = 12;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Widget {
    Clock,
    Chess,
    FreeCell,
    TomatoTimer,
    T3,
    VerseByDawn,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Point {
    pub x: i32,
    pub y: i32,
}

pub type Layout = BTreeMap<Widget, Point>;

pub fn clamp(x: i32, y: i32, w: i32, h: i32) -> Point {
    let max_x = (WIDTH as i32 - LAUNCHER_WIDTH - MARGIN - w).max(MARGIN);
    let max_y = (HEIGHT as i32 - MARGIN - h).max(MARGIN);
    Point {
        x: x.clamp(MARGIN, max_x),
        y: y.clamp(MARGIN, max_y),
    }
}

pub fn snap_and_clamp(x: i32, y: i32, w: i32, h: i32) -> Point {
    let snap = |v: i32| (v + 2).div_euclid(4) * 4;
    clamp(snap(x), snap(y), w, h)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DragState {
    Pending {
        widget: Widget,
        pressed_at: Duration,
        start_x: i32,
        start_y: i32,
        offset_x: i32,
        offset_y: i32,
    },
    Dragging {
        widget: Widget,
        started_at: Duration,
        x: i32,
        y: i32,
        offset_x: i32,
        offset_y: i32,
    },
}

impl DragState {
    pub fn arm(widget: Widget, pressed_at: Duration, x: i32, y: i32, bounds: Rect) -> Self {
        Self::Pending {
            widget,
            pressed_at,
            start_x: x,
            start_y: y,
            offset_x: x - bounds.0,
            offset_y: y - bounds.1,
        }
    }

    pub fn update(&mut self, elapsed: Duration) -> Option<Widget> {
        if let Self::Pending {
            widget,
            pressed_at,
            start_x,
            start_y,
            offset_x,
            offset_y,
        } = *self
        {
            if elapsed.saturating_sub(pressed_at) >= HOLD_DURATION {
                *self = Self::Dragging {
                    widget,
                    started_at: elapsed,
                    x: start_x - offset_x,
                    y: start_y - offset_y,
                    offset_x,
                    offset_y,
                };
                return Some(widget);
            }
        }
        None
    }

    pub fn dragging_widget(&self) -> Option<(Widget, i32, i32, Duration)> {
        match *self {
            Self::Dragging {
                widget,
                started_at,
                x,
                y,
                ..
            } => Some((widget, x, y, started_at)),
            Self::Pending { .. } => None,
        }
    }
}

pub fn wiggle(elapsed: Duration, amplitude: f64) -> (f64, f64) {
    let t = elapsed.as_secs_f64();
    let ease = 1. - (1. - (t / 0.12).min(1.)).powi(3);
    (ease, (t * TAU * 5.5).sin() * amplitude * ease)
}

pub fn draw_wiggling(
    c: &Context,
    rect: Rect,
    elapsed_dragging: Duration,
    dark: bool,
    draw_widget: impl FnOnce() -> Result<(), cairo::Error>,
) -> Result<(), cairo::Error> {
    let Rect(x, y, w, h) = rect;
    let (ease, angle) = wiggle(elapsed_dragging, (12.0 / w.max(1) as f64).clamp(0.03, 0.06));

    c.save()?;
    c.translate(x as f64 + w as f64 / 2., y as f64 + h as f64 / 2.);
    c.rotate(angle);
    c.translate(-(w as f64) / 2., -(h as f64) / 2.);

    draw_dithered_pad(c, w, h, ease, dark)?;

    c.save()?;
    c.rectangle(0., 0., w.into(), h.into());
    c.clip();
    let result = draw_widget();
    c.restore()?;
    c.restore()?;
    result
}

fn draw_dithered_pad(
    c: &Context,
    w: i32,
    h: i32,
    alpha: f64,
    dark: bool,
) -> Result<(), cairo::Error> {
    let tile = ImageSurface::create(Format::ARgb32, 2, 2)?;
    let dots = Context::new(&tile)?;
    if dark {
        dots.set_source_rgba(0., 0., 0., 0.88 * alpha);
        dots.rectangle(0., 0., 1., 1.);
        dots.rectangle(1., 1., 1., 1.);
        dots.fill()?;
        dots.set_source_rgba(1., 1., 1., 0.28 * alpha);
        dots.rectangle(1., 0., 1., 1.);
        dots.rectangle(0., 1., 1., 1.);
        dots.fill()?;
    } else {
        dots.set_source_rgba(1., 1., 1., 0.92 * alpha);
        dots.rectangle(0., 0., 1., 1.);
        dots.rectangle(1., 1., 1., 1.);
        dots.fill()?;
        dots.set_source_rgba(0., 0., 0., 0.22 * alpha);
        dots.rectangle(1., 0., 1., 1.);
        dots.rectangle(0., 1., 1., 1.);
        dots.fill()?;
    }
    let pattern = SurfacePattern::create(tile);
    pattern.set_extend(Extend::Repeat);
    pattern.set_filter(Filter::Nearest);
    c.set_source(&pattern)?;
    c.rectangle(
        (-PAD).into(),
        (-PAD).into(),
        (w + PAD * 2).into(),
        (h + PAD * 2).into(),
    );
    c.fill()?;

    let ink = if dark { 1. } else { 0. };
    c.set_source_rgba(ink, ink, ink, 0.85 * alpha);
    c.set_line_width(1.);
    c.rectangle(
        -PAD as f64 + 0.5,
        -PAD as f64 + 0.5,
        (w + PAD * 2 - 1) as f64,
        (h + PAD * 2 - 1) as f64,
    );
    c.stroke()
}
