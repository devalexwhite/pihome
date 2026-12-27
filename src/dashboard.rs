use cairo::{Context, FontSlant, FontWeight, Format, ImageSurface, LinearGradient};
use std::f64::consts::TAU;

pub const WIDTH: u32 = 800;
pub const HEIGHT: u32 = 480;

fn ink(c: &Context, rgb: u32) {
    let channel = |shift: u32| ((rgb >> shift) & 255) as f64 / 255.;
    c.set_source_rgb(channel(16), channel(8), channel(0));
}

pub fn render(sun_x: u32) -> Result<ImageSurface, cairo::Error> {
    let frame = ImageSurface::create(Format::ARgb32, WIDTH as i32, HEIGHT as i32)?;
    let c = Context::new(&frame)?;
    let sky = LinearGradient::new(0., 0., 0., 340.);
    sky.add_color_stop_rgb(0., 1., 0.965, 0.86);
    sky.add_color_stop_rgb(1., 1., 0.69, 0.51);
    c.set_source(&sky)?;
    c.paint()?;
    ink(&c, 0xfff4b8);
    c.arc(sun_x as f64, 310., 87., 0., TAU);
    c.fill()?;

    // Each ridge uses two connected cubic curves.
    for (color, y, points) in [
        (
            0xe78967,
            280.,
            [
                [160., 180., 230., 350., 410., 310.],
                [580., 275., 620., 190., 800., 241.],
            ],
        ),
        (
            0xb86054,
            240.,
            [
                [180., 257., 260., 365., 475., 330.],
                [650., 300., 700., 245., 800., 270.],
            ],
        ),
        (
            0x43716b,
            332.,
            [
                [150., 250., 330., 390., 510., 356.],
                [660., 335., 740., 280., 800., 291.],
            ],
        ),
        (
            0x204e50,
            290.,
            [
                [180., 318., 300., 441., 510., 391.],
                [640., 360., 720., 365., 800., 337.],
            ],
        ),
        (
            0x103438,
            387.,
            [
                [190., 354., 260., 454., 450., 426.],
                [620., 400., 700., 375., 800., 368.],
            ],
        ),
    ] {
        ink(&c, color);
        c.move_to(0., y);
        for [a, b, d, e, f, g] in points {
            c.curve_to(a, b, d, e, f, g);
        }
        c.line_to(800., 480.);
        c.line_to(0., 480.);
        c.fill()?;
    }
    for (x, y, h) in [
        (21., 395., 120.),
        (68., 390., 79.),
        (109., 398., 55.),
        (660., 402., 64.),
        (713., 396., 115.),
        (755., 390., 85.),
        (795., 390., 145.),
    ] {
        for i in 0..4 {
            let top = y - h + i as f64 * h * 0.18;
            let r = h * (0.11 + i as f64 * 0.035);
            c.move_to(x, top);
            c.line_to(x - r, top + h * 0.47);
            c.line_to(x + r, top + h * 0.47);
            c.fill()?;
        }
    }
    ink(&c, 0x15383a);
    c.select_font_face("DejaVu Sans", FontSlant::Normal, FontWeight::Bold);
    for (label, size, baseline) in [("P I H O M E", 16., 76.), ("Hello, world!", 76., 177.)] {
        c.set_font_size(size);
        let bounds = c.text_extents(label)?;
        c.move_to(400. - bounds.width() / 2. - bounds.x_bearing(), baseline);
        c.show_text(label)?;
    }
    Ok(frame)
}
