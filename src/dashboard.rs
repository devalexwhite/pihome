pub mod chess;
mod clock;
mod dialog;
mod drawer;
mod launcher;
pub mod settings;
pub mod t3;
pub mod timeline;
mod tomato_timer;
pub mod verse;
pub mod widgets;
use launcher::Action;
use std::time::Duration;
use timeline::Timeline;
use tomato_timer::TomatoTimer;
use ui::{Edge, Rect};
use widgets::{DragState, Layout, Point, Widget, DRAG_SLOP};
const DRAWER_WIDTH: i32 = WIDTH as i32 / 2;
const SLIDE: Duration = Duration::from_millis(360);

#[derive(Default)]
struct Slide {
    position: Duration,
    opening: bool,
}

impl Slide {
    fn advance(&mut self, delta: Duration) {
        self.position = if self.opening {
            self.position.saturating_add(delta).min(SLIDE)
        } else {
            self.position.saturating_sub(delta)
        };
    }

    fn progress(&self) -> f64 {
        let t = self.position.as_secs_f64() / SLIDE.as_secs_f64();
        t * t * (3. - 2. * t)
    }

    fn timer_bounds(&self, timer: &TomatoTimer, available: i32, anchor: Option<Point>) -> Rect {
        if timer.finished() {
            // Keep both completion buttons on the visible side of the drawer.
            let width = available.min(400);
            Rect(
                (available - width).min(200),
                -292 + (418. * self.progress()).round() as i32,
                width,
                292,
            )
        } else {
            let (w, h) = (240, 68);
            let p = anchor.map_or(
                Point {
                    x: 16,
                    y: HEIGHT as i32 - 84,
                },
                |pt| widgets::clamp(pt.x, pt.y, w, h),
            );
            let remaining = 1. - self.progress();
            let y = if p.y + h / 2 < HEIGHT as i32 / 2 {
                p.y - ((p.y + h) as f64 * remaining).round() as i32
            } else {
                p.y + ((HEIGHT as i32 - p.y) as f64 * remaining).round() as i32
            };
            Rect(p.x, y, w, h)
        }
    }
}
pub mod landscape;
mod ui;

use cairo::{Context, Format, ImageSurface};
use chrono::{DateTime, Local};
use std::error::Error;
use sunrise::Coordinates;

pub const WIDTH: u32 = 800;
pub const HEIGHT: u32 = 480;

pub struct Dashboard {
    slide: Slide,
    pub chess: chess::Module,
    pub t3: t3::Module,
    pub verse: verse::Module,
    drawer: drawer::Drawer,
    pub settings: settings::Settings,
    show_settings: bool,
    pub timeline: Timeline,
    timer: Option<TomatoTimer>,
    elapsed: Duration,
    pub location: Coordinates,
    fonts: ui::Fonts,
    landscape: landscape::Landscape,
    layout: Layout,
    layout_dirty: bool,
    drag: Option<DragState>,
    pointer: Option<(i32, i32, i32)>,
}

impl Dashboard {
    pub fn new(location: Coordinates) -> Result<Self, Box<dyn Error>> {
        Ok(Self {
            slide: Slide::default(),
            chess: Default::default(),
            t3: Default::default(),
            verse: Default::default(),
            drawer: Default::default(),
            settings: Default::default(),
            show_settings: false,
            timeline: Timeline::default(),
            timer: None,
            elapsed: Duration::ZERO,
            location,
            fonts: ui::Fonts::load()?,
            landscape: landscape::Landscape::new()?,
            layout: Layout::new(),
            layout_dirty: false,
            drag: None,
            pointer: None,
        })
    }

    pub fn set_layout(&mut self, layout: Layout) {
        self.layout = layout;
        self.layout_dirty = false;
    }

    pub fn take_layout_change(&mut self) -> Option<Layout> {
        self.layout_dirty.then(|| {
            self.layout_dirty = false;
            self.layout.clone()
        })
    }

    fn clock_bounds(&self) -> Rect {
        let (w, h) = (clock::WIDTH as i32, clock::HEIGHT as i32);
        let p = self
            .layout
            .get(&Widget::Clock)
            .map_or(Point { x: 16, y: 16 }, |pt| {
                widgets::clamp(pt.x, pt.y, w, h)
            });
        Rect(p.x, p.y, w, h)
    }

    fn t3_bounds(&self) -> Rect {
        self.t3
            .panel_bounds(self.layout.get(&Widget::T3).map(|p| (p.x, p.y)))
    }

    fn verse_bounds(&self) -> Rect {
        self.verse
            .panel_bounds(self.layout.get(&Widget::VerseByDawn).map(|p| (p.x, p.y)))
    }

    fn chess_bounds(&self) -> Rect {
        let anchor = self.layout.get(&Widget::Chess).copied().unwrap_or_else(|| {
            // Give the clock a full module gap, yielding it as the timer slides in.
            let gap = if self.layout.contains_key(&Widget::TomatoTimer) {
                16
            } else {
                (16. * (1. - self.slide.progress())).round() as i32
            };
            Point {
                x: 16,
                y: 16 + clock::HEIGHT as i32 + gap,
            }
        });
        self.chess.bounds(anchor)
    }

    fn widget_size(&self, widget: Widget) -> (i32, i32) {
        match widget {
            Widget::Chess => chess::SIZE,
            Widget::Clock => (clock::WIDTH as i32, clock::HEIGHT as i32),
            Widget::TomatoTimer => (240, 68),
            Widget::T3 => self.t3.panel_size(),
            Widget::VerseByDawn => self.verse.panel_size(),
        }
    }

    pub fn update(&mut self, elapsed: std::time::Duration, weather: Option<landscape::Conditions>) {
        self.slide.advance(elapsed.saturating_sub(self.elapsed));
        self.elapsed = elapsed;
        self.timeline.update(elapsed);
        self.chess.update(elapsed);
        self.t3.update(elapsed);
        self.verse.update(elapsed);
        if !self.slide.opening && self.slide.position.is_zero() {
            self.timer = None;
        }
        if let Some(timer) = &mut self.timer {
            if self.slide.opening {
                timer.update(elapsed);
            }
        }
        if let Some(drag) = &mut self.drag {
            match drag.update(elapsed) {
                Some(Widget::T3) => self.t3.cancel_press(),
                Some(Widget::VerseByDawn) => self.verse.cancel_press(),
                _ => {}
            }
        }
        self.landscape.update(elapsed, weather);
    }

    pub fn animating(&self) -> bool {
        let target = if self.slide.opening {
            SLIDE
        } else {
            Duration::ZERO
        };
        self.drawer.animating(self.elapsed)
            || (self.drawer.open && !self.show_settings && self.timeline.animating())
            || self.t3.animating()
            || self.verse.animating()
            || self.chess.animating()
            || self.slide.position != target
            || self.drag.is_some()
            || self
                .timer
                .as_ref()
                .is_some_and(|timer| timer.animating(self.elapsed))
    }

    fn launcher_bounds(&self) -> (Edge, f64) {
        let (top, bottom) = self.drawer.reveal(self.elapsed);
        let left =
            |progress: f64| WIDTH as i32 - 64 - (progress * DRAWER_WIDTH as f64).round() as i32;
        (
            Edge {
                top: left(top),
                bottom: left(bottom),
            },
            (top + bottom) / 2.,
        )
    }

    pub fn tap(&mut self, x: i32, y: i32) {
        self.pointer = Some((x, y, y));
        self.drag = None;
        if self.timeline.dialog.modal() {
            self.timeline.dialog.tap_modal(x, y);
            return;
        }
        if self.t3.modal() {
            self.t3.tap_modal(x, y);
            return;
        }
        if self.verse.modal() {
            self.verse.dialog.tap_modal(x, y);
            return;
        }
        let (bar, reveal) = self.launcher_bounds();
        if self.chess_bounds().local(x, y).is_none() {
            self.chess.close_menu();
        }
        let left = bar.at(y);
        if (left..left + 64).contains(&x) {
            match launcher::tap(x, y, bar, reveal, self.show_settings) {
                Some(action @ (Action::ToggleTimeline | Action::Settings)) => {
                    if !self.drawer.open {
                        self.show_settings = matches!(action, Action::Settings);
                        self.timeline.reset();
                    }
                    self.drawer.toggle(self.elapsed)
                }
                Some(Action::Refresh) => self.timeline.refresh(self.elapsed),
                Some(Action::Filter(source)) => self.timeline.toggle_filter(source),
                Some(Action::VerseByDawn) => self.verse.toggle(),
                Some(Action::Chess) => self.chess.toggle(),
                Some(Action::T3) => self.t3.toggle(),
                Some(Action::TomatoTimer) => {
                    self.slide.opening = !self.slide.opening;
                    if self.slide.opening {
                        self.timer = Some(TomatoTimer::default());
                    }
                }
                None => {}
            }
            return;
        }
        if self.settings_open() && x >= left + 64 {
            self.settings.tap(x - left - 64, y);
            return;
        }
        if self.drawer.open && !self.show_settings && x >= left + 64 {
            self.timeline.press(x, y, Local::now());
            return;
        }
        if x >= left {
            return;
        }
        let finished = self.timer.as_ref().is_some_and(TomatoTimer::finished);
        if reveal == 0. && (!finished || self.chess.raised()) {
            let bounds = self.chess_bounds();
            if let Some((lx, ly)) = bounds.local(x, y) {
                if self.chess.press(lx, ly) {
                    self.drag = Some(DragState::arm(Widget::Chess, self.elapsed, x, y, bounds));
                }
                return;
            }
            if self.chess.raised() {
                return;
            }
        }
        if finished {
            if let Some(timer) = &mut self.timer {
                let bounds = self.slide.timer_bounds(
                    timer,
                    bar.top.min(bar.bottom),
                    self.layout.get(&Widget::TomatoTimer).copied(),
                );
                if let Some((lx, ly)) = bounds.local(x, y) {
                    timer.tap(lx, ly, self.elapsed, bounds.2);
                }
            }
            return;
        }
        if reveal == 0. {
            if self.slide.opening {
                if let Some(timer) = &self.timer {
                    let bounds = self.slide.timer_bounds(
                        timer,
                        bar.top.min(bar.bottom),
                        self.layout.get(&Widget::TomatoTimer).copied(),
                    );
                    if bounds.local(x, y).is_some() {
                        self.drag = Some(DragState::arm(
                            Widget::TomatoTimer,
                            self.elapsed,
                            x,
                            y,
                            bounds,
                        ));
                        return;
                    }
                }
            }
            let t3_bounds = self.t3_bounds();
            if self.t3.tap_panel_in(t3_bounds, x, y) {
                self.drag = Some(DragState::arm(Widget::T3, self.elapsed, x, y, t3_bounds));
                return;
            }
            let verse_bounds = self.verse_bounds();
            if self.verse.tap_panel_in(verse_bounds, x, y) {
                self.drag = Some(DragState::arm(
                    Widget::VerseByDawn,
                    self.elapsed,
                    x,
                    y,
                    verse_bounds,
                ));
                return;
            }
            let clock_bounds = self.clock_bounds();
            if clock_bounds.local(x, y).is_some() {
                self.drag = Some(DragState::arm(
                    Widget::Clock,
                    self.elapsed,
                    x,
                    y,
                    clock_bounds,
                ));
            }
        } else if self.slide.opening {
            if let Some(timer) = &mut self.timer {
                let bounds = self.slide.timer_bounds(
                    timer,
                    bar.top.min(bar.bottom),
                    self.layout.get(&Widget::TomatoTimer).copied(),
                );
                if let Some((lx, ly)) = bounds.local(x, y) {
                    timer.tap(lx, ly, self.elapsed, bounds.2);
                }
            }
        }
    }

    pub fn pointer_move(&mut self, x: i32, y: i32, now: DateTime<Local>) {
        if let Some(drag) = &mut self.drag {
            match drag {
                DragState::Dragging {
                    widget,
                    x: wx,
                    y: wy,
                    offset_x,
                    offset_y,
                    ..
                } => {
                    let (w, h) = match *widget {
                        Widget::Chess => chess::SIZE,
                        Widget::Clock => (clock::WIDTH as i32, clock::HEIGHT as i32),
                        Widget::TomatoTimer => (240, 68),
                        Widget::T3 => self.t3.panel_size(),
                        Widget::VerseByDawn => self.verse.panel_size(),
                    };
                    let p = widgets::clamp(x - *offset_x, y - *offset_y, w, h);
                    *wx = p.x;
                    *wy = p.y;
                    return;
                }
                DragState::Pending {
                    start_x, start_y, ..
                } => {
                    if start_x.abs_diff(x) <= DRAG_SLOP as u32
                        && start_y.abs_diff(y) <= DRAG_SLOP as u32
                    {
                        return;
                    }
                    self.drag = None;
                }
            }
        }
        let bounds = self.chess_bounds();
        if self.chess.drag(x - bounds.0, y - bounds.1) {
            return;
        }
        if !self.timeline.moving(x, y) {
            return;
        }
        if let Some((sx, sy, last_y)) = &mut self.pointer {
            let delta = *last_y - y;
            *last_y = y;
            if delta != 0 {
                let (sx, sy) = (*sx, *sy);
                self.scroll(sx, sy, delta, now);
            }
        }
    }

    pub fn release(&mut self, x: i32, y: i32) {
        self.pointer = None;
        if self.timeline.release(x, y) {
            self.verse.dialog.open(x, y);
        }
        let chess = self.chess_bounds();
        self.chess.release(x - chess.0, y - chess.1);
        let t3_bounds = self.t3_bounds();
        let verse_bounds = self.verse_bounds();
        match self.drag.take() {
            Some(DragState::Dragging {
                widget,
                x: wx,
                y: wy,
                offset_x,
                offset_y,
                ..
            }) => {
                let (w, h) = self.widget_size(widget);
                let (raw_x, raw_y) = if x >= 0 && y >= 0 {
                    (x - offset_x, y - offset_y)
                } else {
                    (wx, wy)
                };
                let p = widgets::snap_and_clamp(raw_x, raw_y, w, h);
                self.layout.insert(widget, p);
                self.layout_dirty = true;
                self.t3.cancel_press();
                self.verse.cancel_press();
            }
            Some(DragState::Pending {
                widget,
                start_x,
                start_y,
                ..
            }) => match widget {
                Widget::TomatoTimer => {
                    if start_x.abs_diff(x) <= DRAG_SLOP as u32
                        && start_y.abs_diff(y) <= DRAG_SLOP as u32
                    {
                        let (bar, _) = self.launcher_bounds();
                        if let Some(timer) = &mut self.timer {
                            let bounds = self.slide.timer_bounds(
                                timer,
                                bar.top.min(bar.bottom),
                                self.layout.get(&Widget::TomatoTimer).copied(),
                            );
                            if let Some((lx, ly)) = bounds.local(x, y) {
                                timer.tap(lx, ly, self.elapsed, bounds.2);
                            }
                        }
                    }
                }
                Widget::T3 => self.t3.release_in(t3_bounds, x, y),
                Widget::VerseByDawn => self.verse.release_in(verse_bounds, x, y),
                Widget::Clock | Widget::Chess => {}
            },
            None => {
                self.t3.release_in(t3_bounds, x, y);
                self.verse.release_in(verse_bounds, x, y);
            }
        }
    }

    pub fn timer_active(&self) -> bool {
        self.timer.as_ref().is_some_and(TomatoTimer::active)
    }

    pub fn settings_open(&self) -> bool {
        self.show_settings && self.drawer.open
    }
    pub fn scroll(&mut self, x: i32, y: i32, delta: i32, now: DateTime<Local>) {
        if self.timeline.dialog.modal() {
            self.timeline.dialog.scroll(delta);
            return;
        }
        if self.t3.modal() {
            self.t3.scroll(delta);
            return;
        }
        if self.verse.modal() {
            self.verse.dialog.scroll(delta);
            return;
        }
        let (bar, reveal) = self.launcher_bounds();
        if reveal == 0.
            && !self.chess.raised()
            && self.chess_bounds().local(x, y).is_none()
            && !self.timer.as_ref().is_some_and(TomatoTimer::finished)
        {
            self.t3.scroll_panel_in(self.t3_bounds(), x, y, delta);
        }
        if !self.show_settings
            && self.drawer.open
            && (0..HEIGHT as i32).contains(&y)
            && (bar.at(y) + 64..WIDTH as i32).contains(&x)
        {
            self.timeline.scroll(y, delta, now);
        }
    }

    pub fn render(&self, now: DateTime<Local>) -> Result<ImageSurface, cairo::Error> {
        let frame = ImageSurface::create(Format::ARgb32, WIDTH as i32, HEIGHT as i32)?;
        let c = Context::new(&frame)?;
        let light = landscape::Light::at(now.to_utc(), self.location);
        self.landscape.draw(&c, light)?;

        let dark = light.night > 0.65;
        let dragging = self.drag.and_then(|d| d.dragging_widget());
        let (bar, reveal) = self.launcher_bounds();
        let finished = self.timer.as_ref().is_some_and(TomatoTimer::finished);

        // Fade the other widgets as the enlarged board takes focus. Keep the
        // landscape visible through its dither, without text behind the pieces.
        let focus = self.chess.focus();
        if focus < 1. {
            if focus > 0. {
                c.push_group();
            }
            if dragging.map(|d| d.0) != Some(Widget::Clock) {
                let bounds = self.clock_bounds();
                bounds.draw(&c, || clock::draw(&c, &self.fonts, now.naive_local(), dark))?;
            }
            if !finished && dragging.map(|d| d.0) != Some(Widget::T3) {
                self.t3
                    .draw_panel_at(&c, &self.fonts, dark, self.t3_bounds())?;
            }
            if !finished && dragging.map(|d| d.0) != Some(Widget::VerseByDawn) {
                self.verse
                    .draw_panel_at(&c, &self.fonts, dark, self.verse_bounds())?;
            }
            if dragging.map(|d| d.0) != Some(Widget::TomatoTimer) {
                if let Some(timer) = &self.timer {
                    let bounds = self.slide.timer_bounds(
                        timer,
                        bar.top.min(bar.bottom),
                        self.layout.get(&Widget::TomatoTimer).copied(),
                    );
                    bounds.draw(&c, || {
                        timer.draw(&c, &self.fonts, self.elapsed, dark, bounds.2)
                    })?;
                }
            }
            if focus > 0. {
                c.pop_group_to_source()?;
                c.paint_with_alpha(1. - focus)?;
            }
        }
        if (!finished || self.chess.raised())
            && self.chess.progress() > 0.
            && dragging.map(|d| d.0) != Some(Widget::Chess)
        {
            self.chess_bounds()
                .draw(&c, || self.chess.draw(&c, &self.fonts))?;
        }
        if let Some((widget, x, y, started_at)) = dragging {
            let (w, h) = self.widget_size(widget);
            let elapsed_drag = self.elapsed.saturating_sub(started_at);
            widgets::draw_wiggling(&c, Rect(x, y, w, h), elapsed_drag, dark, || match widget {
                Widget::Chess => self.chess.draw(&c, &self.fonts),
                Widget::Clock => clock::draw(&c, &self.fonts, now.naive_local(), dark),
                Widget::T3 => self.t3.draw_panel_local(&c, &self.fonts, dark, w),
                Widget::VerseByDawn => self.verse.draw_panel_local(&c, &self.fonts, dark, w, h),
                Widget::TomatoTimer => {
                    if let Some(timer) = &self.timer {
                        timer.draw(&c, &self.fonts, self.elapsed, dark, w)
                    } else {
                        Ok(())
                    }
                }
            })?;
        }
        bar.draw(&c, 64, |edge| {
            launcher::draw(
                &c,
                edge,
                [
                    self.slide.progress(),
                    self.chess.progress(),
                    self.verse.progress(),
                ],
                self.t3.open,
                reveal,
                self.show_settings,
                self.timeline.refresh_seconds(),
            )
        })?;
        if reveal > 0. {
            let border = bar.shifted(64);
            border.draw(&c, WIDTH as i32, |edge| {
                if self.show_settings {
                    self.settings.draw(&c, &self.fonts, edge)
                } else {
                    self.timeline.draw(&c, &self.fonts, edge, now)
                }
            })?;
            if !self.show_settings {
                launcher::draw_filter_indicator(&c, border, reveal, self.timeline.filter)?;
            }
        }
        self.t3.draw_modal(&c, &self.fonts)?;
        self.verse.dialog.draw_modal(&c, &self.fonts)?;
        self.timeline.dialog.draw_modal(&c, &self.fonts)?;
        Ok(frame)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn compact_chess_leaves_room_below_clock_and_above_timer() {
        let mut d = Dashboard::new(crate::weather::HILLIARD).unwrap();
        d.tap(768, 272);
        d.update(SLIDE, None);
        let clock = d.clock_bounds();
        let board = d.chess_bounds();
        assert_eq!(board.0, clock.0);
        assert_eq!(board.1 - (clock.1 + clock.3), 16);

        d.tap(768, 388);
        d.update(SLIDE * 2, None);
        let timer = d.slide.timer_bounds(d.timer.as_ref().unwrap(), 736, None);
        let board = d.chess_bounds();
        assert!(board.1 + board.3 <= timer.1);
    }

    #[test]
    fn gear_uses_the_common_drawer_without_timeline_filters() {
        let mut d = Dashboard::new(crate::weather::HILLIARD).unwrap();
        d.tap(768, 448);
        assert!(d.settings_open() && d.timer.is_none());
        d.update(SLIDE, None);
        assert_eq!(d.launcher_bounds().0.top, 336);
        d.tap(368, 88);
        assert!(!d.timeline.take_request());
        d.tap(368, 224);
        assert_eq!(d.timeline.filter, None);
        d.tap(368, 32);
        assert!(!d.settings_open());
        d.update(SLIDE * 2, None);
        d.tap(768, 32);
        assert!(d.drawer.open && !d.settings_open());
    }

    #[test]
    fn timeline_follows_launcher_and_replaces_the_app_targets() {
        use timeline::Source;
        let mut d = Dashboard::new(crate::weather::HILLIARD).unwrap();
        d.tap(768, 32);
        d.update(Duration::from_millis(60), None);
        let moving = d.launcher_bounds().0;
        assert!(moving.top < moving.bottom);
        d.tap(moving.at(32) + 32, 32);
        assert_eq!(d.launcher_bounds().0, moving);
        d.update(Duration::from_secs(1), None);
        assert_eq!(d.launcher_bounds().0.top, 736);

        d.tap(768, 32);
        d.update(Duration::from_secs(2), None);
        assert_eq!(d.launcher_bounds().0.top, 336);
        d.tap(768, 448);
        assert!(d.timer.is_none());
        d.tap(368, 280);
        assert_eq!(d.timeline.filter, Some(Source::Calendar));
        d.tap(368, 336);
        assert_eq!(d.timeline.filter, Some(Source::Weather));
        d.tap(368, 336);
        assert_eq!(d.timeline.filter, None);
        d.tap(368, 448);
        assert_eq!(d.timeline.filter, Some(Source::Rss));
        d.tap(368, 32);
        d.update(Duration::from_secs(3), None);
        assert!(!d.animating());
        d.tap(768, 32);
        assert_eq!(d.timeline.filter, None);
    }

    #[test]
    fn timer_finishes_and_can_restart_beside_the_timeline() {
        let mut d = Dashboard::new(crate::weather::HILLIARD).unwrap();
        d.tap(768, 388);
        d.update(SLIDE, None);
        d.tap(232, 428);
        d.release(232, 428);
        assert!(d.timer_active());
        d.tap(768, 32);
        d.update(SLIDE + Duration::from_secs(1500), None);
        assert!(d.timer.as_ref().unwrap().finished());
        assert!(!d.timer_active());
        d.tap(496, 368);
        assert!(d.timer.as_ref().unwrap().finished());
        d.tap(248, 368);
        assert!(!d.timer.as_ref().unwrap().finished());
    }

    #[test]
    fn launcher_toggles_timer_mid_slide() {
        let mut d = Dashboard::new(crate::weather::HILLIARD).unwrap();
        d.tap(768, 240);
        assert!(d.timer.is_none());
        d.tap(768, 388);
        assert!(d.animating());
        d.update(SLIDE / 2, None);
        let timer = d.timer.as_ref().unwrap();
        assert_eq!(
            d.slide
                .timer_bounds(timer, d.launcher_bounds().0.top, None)
                .1,
            438
        );
        d.tap(768, 388);
        assert!(!d.slide.opening);
        d.update(SLIDE, None);
        assert!(!d.animating());
        assert!(d.timer.is_none());
        d.tap(768, 388);
        d.update(SLIDE * 2, None);
        d.tap(672, 48);
        assert!(d.slide.opening);
        d.tap(232, 428);
        d.release(232, 428);
        d.update(SLIDE * 2 + Duration::from_secs(1500), None);
        assert!(d.timer.as_ref().unwrap().finished());
        d.tap(768, 388);
        d.update(SLIDE * 3 + Duration::from_secs(1500), None);
        assert!(d.timer.is_none());
    }

    #[test]
    fn hold_and_drag_moves_clock_and_emits_layout_change() {
        let mut d = Dashboard::new(crate::weather::HILLIARD).unwrap();
        let now = Local::now();
        d.tap(50, 40);
        assert!(d.animating());
        d.update(Duration::from_millis(200), None);
        assert!(d.drag.and_then(|s| s.dragging_widget()).is_none());
        d.update(widgets::HOLD_DURATION, None);
        assert_eq!(
            d.drag.and_then(|s| s.dragging_widget()).map(|w| w.0),
            Some(Widget::Clock)
        );
        d.pointer_move(350, 220, now);
        assert!(d.render(now).is_ok());
        d.release(350, 220);
        let saved = d.take_layout_change().expect("layout should be dirty");
        let pos = saved[&Widget::Clock];
        assert_eq!(pos, Point { x: 316, y: 196 });
        assert_eq!(d.clock_bounds().0, 316);
        assert_eq!(d.clock_bounds().1, 196);
        assert!(d.take_layout_change().is_none());
    }

    #[test]
    fn tomato_timer_remembers_dragged_location_across_close_and_reopen() {
        let mut d = Dashboard::new(crate::weather::HILLIARD).unwrap();
        let now = Local::now();
        d.tap(768, 388);
        d.release(768, 388);
        d.update(SLIDE, None);
        // Hold on the play button: dragging must not start the timer.
        d.tap(232, 428);
        d.update(SLIDE + widgets::HOLD_DURATION, None);
        d.pointer_move(448, 152, now);
        d.release(448, 152);
        assert!(!d.timer_active());
        let saved = d.take_layout_change().unwrap();
        let pos = saved[&Widget::TomatoTimer];
        assert_eq!(pos, Point { x: 232, y: 120 });

        // Close and reopen: timer returns to the saved position.
        d.tap(768, 388);
        d.release(768, 388);
        d.update(SLIDE * 2 + widgets::HOLD_DURATION, None);
        assert!(d.timer.is_none());
        d.tap(768, 388);
        d.release(768, 388);
        d.update(SLIDE * 3 + widgets::HOLD_DURATION, None);
        let timer = d.timer.as_ref().unwrap();
        let bounds = d
            .slide
            .timer_bounds(timer, d.launcher_bounds().0.top, Some(pos));
        assert_eq!((bounds.0, bounds.1), (232, 120));

        // Quick tap on the play button at its new location starts the timer.
        d.tap(232 + 216, 120 + 32);
        d.release(232 + 216, 120 + 32);
        assert!(d.timer_active());
    }

    #[test]
    fn t3_hold_drag_cancels_row_open_and_persists_location() {
        let mut d = Dashboard::new(crate::weather::HILLIARD).unwrap();
        let now = Local::now();
        d.tap(768, 328);
        d.release(768, 328);
        d.t3.receive(t3::Reply::List(Some(vec![t3::Session {
            id: "s1".into(),
            title: "Build dashboard".into(),
            device: "Pi".into(),
            state: t3::State::Working,
            pr: None,
            environment: None,
            endpoint: None,
        }])));
        d.update(Duration::from_millis(200), None);
        let before = d.t3_bounds();
        d.tap(before.0 + 100, before.1 + 24);
        d.update(Duration::from_millis(200) + widgets::HOLD_DURATION, None);
        d.pointer_move(180, 144, now);
        d.release(180, 144);
        assert!(!d.t3.modal());
        let saved = d.take_layout_change().unwrap();
        let pos = saved[&Widget::T3];
        assert_eq!(pos, Point { x: 80, y: 120 });

        // Close and reopen T3; it stays at the saved location.
        d.tap(768, 328);
        d.release(768, 328);
        d.update(Duration::from_secs(2), None);
        d.tap(768, 328);
        d.release(768, 328);
        d.update(Duration::from_secs(3), None);
        let after = d.t3_bounds();
        assert_eq!((after.0, after.1), (80, 120));
    }

    #[test]
    fn verse_widget_toggles_drags_and_filters_timeline() {
        use timeline::Source;
        let mut d = Dashboard::new(crate::weather::HILLIARD).unwrap();
        let now = Local::now();
        // Tap Verse by Dawn launcher slot (y = 192..240)
        d.tap(768, 216);
        d.release(768, 216);
        assert!(d.verse.open);
        d.update(Duration::from_millis(200), None);
        let before = d.verse_bounds();
        assert_eq!(before.0, 352);
        assert_eq!(before.1, 16);

        // Hold and drag Verse widget
        d.tap(before.0 + 40, before.1 + 24);
        d.update(Duration::from_millis(200) + widgets::HOLD_DURATION, None);
        d.pointer_move(240, 180, now);
        d.release(240, 180);
        let saved = d.take_layout_change().unwrap();
        assert!(saved.contains_key(&Widget::VerseByDawn));

        // Open timeline and tap VerseByDawn filter slot (y = 200..248)
        d.tap(768, 32);
        d.update(Duration::from_secs(2), None);
        d.tap(368, 224);
        assert_eq!(d.timeline.filter, Some(Source::VerseByDawn));
        d.tap(368, 224);
        assert_eq!(d.timeline.filter, None);
    }
}
