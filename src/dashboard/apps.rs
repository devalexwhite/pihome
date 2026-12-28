use super::{
    drawer,
    ui::{Edge, Fonts, Rect},
};
use cairo::Context;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum App {
    Chess,
    FreeCell,
    TomatoTimer,
    VerseByDawn,
    T3,
    Settings,
}

use App::*;
const APPS: [App; 6] = [Chess, TomatoTimer, VerseByDawn, T3, Settings, FreeCell];

impl App {
    fn name(self) -> &'static str {
        match self {
            TomatoTimer => "Tomato Timer",
            Chess => "Chess",
            FreeCell => "FreeCell",
            T3 => "T3 Code",
            VerseByDawn => "Verse by Dawn",
            Settings => "Settings",
        }
    }

    pub(super) fn icon(self, c: &Context) -> Result<(), cairo::Error> {
        match self {
            TomatoTimer => super::tomato_timer::draw_icon(c),
            Chess => super::chess::icon(c),
            FreeCell => super::freecell::icon(c),
            T3 => super::t3::icon(c),
            VerseByDawn => super::verse::icon(c),
            Settings => super::settings::icon(c),
        }
    }
}

// Each row follows the moving edge. Reversing the drawer plays the stagger backwards.
fn tiles(edge: Edge, progress: f64) -> impl Iterator<Item = (App, Rect, f64)> {
    APPS.into_iter().enumerate().map(move |(i, app)| {
        let t = ((progress - 0.04 - i as f64 * 0.06) / 0.66).clamp(0., 1.);
        let visibility = t * t * (3. - 2. * t);
        let y = 80 + i as i32 / 2 * 132 + ((1. - visibility) * 28.).round() as i32;
        let x = edge.at(y + 56) + 16 + i as i32 % 2 * 192;
        (app, Rect(x, y, 176, 112), visibility)
    })
}

pub fn tap(x: i32, y: i32, edge: Edge, progress: f64) -> Option<App> {
    tiles(edge, progress).find_map(|(app, bounds, visibility)| {
        (visibility >= 0.5 && bounds.local(x, y).is_some()).then_some(app)
    })
}

pub fn draw(
    c: &Context,
    fonts: &Fonts,
    edge: Edge,
    progress: f64,
    active: impl Fn(App) -> f64,
) -> Result<(), cairo::Error> {
    drawer::heading(c, fonts, edge, "Apps")?;
    c.set_font_face(&fonts.secondary);
    c.set_font_size(16.);
    for (app, bounds, visibility) in tiles(edge, progress) {
        if visibility == 0. {
            continue;
        }
        bounds.draw(c, || {
            let on = active(app);
            if visibility < 1. {
                c.push_group();
            }
            c.save()?;
            // Dip on tap and settle as the underline grows or retracts.
            let dip = 4. * on * (1. - on);
            c.translate(88., 40. + 4. * dip);
            let scale = 1.5 * (0.65 + 0.35 * visibility - 0.12 * dip);
            c.scale(scale, scale);
            c.translate(-24., -24.);
            app.icon(c)?;
            c.restore()?;

            let name = app.name();
            let width = c.text_extents(name)?.x_advance();
            c.move_to((88. - width / 2.).round(), 92.);
            c.show_text(name)?;
            if on > 0. {
                let half = (32. * on).round();
                c.set_source_rgb(0.75, 0.75, 0.75);
                c.rectangle(88. - half, 102., half * 2., 4.);
                c.fill()?;
            }
            if visibility < 1. {
                c.pop_group_to_source()?;
                c.paint_with_alpha(visibility)?;
            }
            Ok(())
        })?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn staggered_icons_follow_the_edge_and_only_visible_tiles_accept_taps() {
        let edge = Edge {
            top: 400,
            bottom: 440,
        };
        let mut midway = tiles(edge, 0.5);
        let (first, first_bounds, entering) = midway.next().unwrap();
        let (_, last_bounds, trailing) = midway.last().unwrap();
        assert!(entering > 0.5 && entering < 1.);
        assert!(trailing > 0. && trailing < 0.5);
        assert_eq!(
            tap(first_bounds.0 + 8, first_bounds.1 + 8, edge, 0.5),
            Some(first)
        );
        assert_eq!(tap(last_bounds.0 + 88, last_bounds.1 + 40, edge, 0.5), None);
        for (app, bounds, visibility) in tiles(edge, 1.) {
            assert_eq!(visibility, 1.);
            let (x, y) = (bounds.0 + 88, bounds.1 + 40);
            assert_eq!(tap(x, y, edge, 1.), Some(app));
            assert_eq!(tap(x, y, edge, 0.), None);
        }
    }
}
