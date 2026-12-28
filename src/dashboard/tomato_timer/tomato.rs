use super::Phase;
use cairo::Context;
use std::time::Duration;

// Shared fruit silhouette, centered on the face.
fn fruit(c: &Context) {
    c.move_to(0., -18.);
    c.curve_to(16., -25., 28., -15., 28., -1.);
    c.curve_to(28., 14., 16., 24., 0., 21.);
    c.curve_to(-16., 24., -28., 14., -28., -1.);
    c.curve_to(-28., -15., -16., -25., 0., -18.);
    c.close_path();
}

fn leaves(c: &Context) {
    c.move_to(-2., -20.);
    for (x, y) in [
        (0., -30.),
        (5., -30.),
        (2., -21.),
        (19., -26.),
        (9., -19.),
        (18., -14.),
        (5., -16.),
        (0., -9.),
        (-4., -16.),
        (-18., -14.),
        (-9., -20.),
        (-18., -26.),
    ] {
        c.line_to(x, y);
    }
    c.close_path();
}

pub fn draw_icon(c: &Context) -> Result<(), cairo::Error> {
    c.translate(24., 28.);
    c.scale(0.64, 0.64);
    fruit(c);
    c.set_source_rgb(1., 1., 1.);
    c.fill_preserve()?;
    c.set_line_width(10.);
    c.stroke_preserve()?;
    c.set_source_rgb(0., 0., 0.);
    c.set_line_width(5.);
    c.stroke()?;
    leaves(c);
    c.set_line_width(2.);
    c.fill_preserve()?;
    c.stroke()?;
    c.set_line_width(5.);
    c.move_to(0., -6.);
    c.line_to(0., 4.);
    c.line_to(9., 9.);
    c.stroke()
}

pub(super) fn draw(
    c: &Context,
    phase: &Phase,
    now: Duration,
    ring: bool,
    dark: bool,
) -> Result<(), cairo::Error> {
    let frame = (now.as_millis() / 100) as usize;
    let ink = if dark { 1. } else { 0. };
    let paper = 1. - ink;
    let (dx, dy) = if ring {
        ([-3, 0, 3, 0][frame % 4], [0, -3, -4, -3][frame % 4])
    } else {
        match phase {
            Phase::Ready => (0, [0, -1, -2, -1][frame / 6 % 4]),
            Phase::Break(_) => (0, [0, 1, 2, 1][frame / 10 % 4]),
            Phase::Focus(_) => (0, if frame % 16 < 2 { 1 } else { 0 }),
            Phase::Paused(_) | Phase::Finished(_) => (0, 0),
        }
    };
    c.save()?;
    c.translate(38. + dx as f64, 38. + dy as f64);
    c.set_antialias(cairo::Antialias::None);
    fruit(c);
    c.set_source_rgb(paper, paper, paper);
    c.fill_preserve()?;
    c.set_source_rgb(ink, ink, ink);
    c.set_line_width(3.);
    c.stroke_preserve()?;
    c.save()?;
    c.clip();
    let mut dots = vec![0u8; 56 * 44];
    // Ordered stipple grows denser toward the lower right edge.
    for y in -20..23 {
        for x in -28..29 {
            let shade = x * x + 2 * y * y + 6 * x + 12 * y;
            if (shade > 760 && (x + y) % 2 == 0) || (shade > 410 && x % 2 == 0 && y % 2 == 0) {
                dots[((y + 20) * 56 + x + 28) as usize] = 255;
            }
        }
    }
    let mask = cairo::ImageSurface::create_for_data(dots, cairo::Format::A8, 56, 44, 56)?;
    let pattern = cairo::SurfacePattern::create(mask);
    pattern.set_filter(cairo::Filter::Nearest);
    c.translate(-28., -20.);
    c.mask(&pattern)?;
    c.restore()?;
    leaves(c);
    c.fill()?;
    c.set_line_width(3.);
    for side in [-1., 1.] {
        let x = side * 10.;
        if ring {
            c.move_to(x + side * 3., -6.);
            c.line_to(x - side * 2., -2.);
            c.line_to(x + side * 3., 2.);
            c.move_to(side * 28., -16.);
            c.line_to(side * 33., -21.);
            c.move_to(side * 31., -9.);
            c.line_to(side * 36., -10.);
        } else if matches!(phase, Phase::Break(_))
            || (matches!(phase, Phase::Ready) && frame % 36 < 2)
        {
            c.move_to(x - 4., -2.);
            c.rel_line_to(2., 2.);
            c.rel_line_to(4., 0.);
            c.rel_line_to(2., -2.);
        } else {
            let gaze = if matches!(phase, Phase::Focus(_)) {
                [-2., 0., 2., 0.][frame / 8 % 4]
            } else {
                0.
            };
            c.rectangle(x - 2. + gaze, -4., 4., 7.);
            c.fill()?;
            if matches!(phase, Phase::Focus(_)) {
                c.move_to(x + side * 5., -9.);
                c.line_to(x - side * 5., -5.);
            }
        }
        c.stroke()?;
    }
    if ring || matches!(phase, Phase::Break(_)) {
        let r = if ring {
            5.
        } else {
            2. + (frame / 10 % 2) as f64
        };
        c.arc(0., 8., r, 0., std::f64::consts::TAU);
        c.fill()?;
        if !ring {
            c.translate(22., -21. - (frame % 20 / 4) as f64);
            c.set_line_width(2.);
            c.move_to(0., 0.);
            c.line_to(8., 0.);
            c.line_to(0., 8.);
            c.line_to(8., 8.);
            c.stroke()?;
        }
    } else {
        c.move_to(-5., 7.);
        if matches!(phase, Phase::Ready) {
            c.curve_to(-3., 12., 3., 12., 5., 7.);
        } else {
            c.line_to(5., 7.);
        }
        c.stroke()?;
    }
    c.restore()
}
