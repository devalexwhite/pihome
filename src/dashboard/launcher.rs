use super::{
    timeline::Source,
    ui::{Edge, Rect},
    HEIGHT,
};
use cairo::Context;

const TOGGLE: Rect = Rect(8, 8, 48, 48);
const REFRESH: Rect = Rect(8, 64, 48, 48);
const VERSE: Rect = Rect(8, 192, 48, 48);
const CHESS: Rect = Rect(8, 248, 48, 48);
const T3: Rect = Rect(8, 304, 48, 48);
const TIMER: Rect = Rect(8, 360, 48, 56);
const SETTINGS: Rect = Rect(8, 424, 48, 48);

pub enum Action {
    VerseByDawn,
    Chess,
    TomatoTimer,
    T3,
    Settings,
    ToggleTimeline,
    Refresh,
    Filter(Source),
}

fn slot(edge: Edge, rect: Rect) -> Rect {
    let Rect(x, y, w, h) = rect;
    Rect(x + edge.at(y + h / 2), y, w, h)
}

fn filters(edge: Edge) -> impl Iterator<Item = (Source, Rect)> {
    Source::ALL.into_iter().enumerate().map(move |(i, source)| {
        (
            source,
            slot(edge, Rect(8, HEIGHT as i32 - 56 * (i as i32 + 1), 48, 48)),
        )
    })
}

pub fn tap(x: i32, y: i32, edge: Edge, reveal: f64, settings: bool) -> Option<Action> {
    if slot(edge, TOGGLE).local(x, y).is_some() {
        return Some(Action::ToggleTimeline);
    }
    if reveal < 0.5 {
        if slot(edge, SETTINGS).local(x, y).is_some() {
            return Some(Action::Settings);
        }
        if slot(edge, VERSE).local(x, y).is_some() {
            return Some(Action::VerseByDawn);
        }
        if slot(edge, CHESS).local(x, y).is_some() {
            return Some(Action::Chess);
        }
        if slot(edge, T3).local(x, y).is_some() {
            return Some(Action::T3);
        }
        return slot(edge, TIMER).local(x, y).map(|_| Action::TomatoTimer);
    }
    if settings {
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
    [indicator, chess, verse]: [f64; 3],
    t3: bool,
    reveal: f64,
    settings: bool,
    refreshing: Option<f64>,
) -> Result<(), cairo::Error> {
    super::ui::dithered_paper(c, 0.)?;

    let opacity = reveal.min(1.);
    c.set_source_rgba(1., 1., 1., 0.65 * opacity);
    c.paint()?;
    if opacity < 0.5 {
        c.push_group();
        slot(edge, TOGGLE).draw(c, || timeline_icon(c))?;
        let book = slot(edge, VERSE);
        if verse > 0. {
            active_bar(c, book, verse)?;
        }
        book.draw(c, || super::verse::icon(c))?;
        let knight = slot(edge, CHESS);
        if chess > 0. {
            active_bar(c, knight, chess)?;
        }
        knight.draw(c, || super::chess::icon(c))?;
        let robot = slot(edge, T3);
        if t3 {
            active_bar(c, robot, 1.)?;
        }
        robot.draw(c, || super::t3::icon(c))?;
        let timer = slot(edge, TIMER);
        if indicator > 0. {
            active_bar(c, timer, indicator)?;
        }
        timer.draw(c, || super::tomato_timer::draw_icon(c))?;
        slot(edge, SETTINGS).draw(c, || super::settings::icon(c))?;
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
        if !settings {
            slot(edge, REFRESH).draw(c, || refresh_icon(c, refreshing))?;
        }
        for (source, slot) in filters(edge).filter(|_| !settings) {
            slot.draw(c, || {
                c.set_source_rgb(0., 0., 0.);
                source.draw_icon(c, 24., 24., 1.5)
            })?;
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

fn active_bar(c: &Context, Rect(x, y, w, h): Rect, opacity: f64) -> Result<(), cairo::Error> {
    c.set_source_rgba(1. / 3., 1. / 3., 1. / 3., opacity);
    c.rectangle((x + w).into(), (y + (h - 36) / 2).into(), 4., 36.);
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
