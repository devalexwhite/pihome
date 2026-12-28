use cairo::{freetype::Library, FontFace};
use std::error::Error;

pub struct Fonts {
    pub primary: FontFace,
    pub secondary: FontFace,
}

impl Fonts {
    pub fn load() -> Result<Self, Box<dyn Error>> {
        let library = Library::init()?;
        let load = |bytes: &[u8]| -> Result<FontFace, Box<dyn Error>> {
            let face = library.new_memory_face(bytes.to_vec(), 0)?;
            Ok(FontFace::create_from_ft(&face)?)
        };
        Ok(Self {
            primary: load(include_bytes!("../../assets/fonts/Jersey10-Regular.ttf"))?,
            secondary: load(include_bytes!("../../assets/fonts/IBMPlexMono-Medium.ttf"))?,
        })
    }
}

#[derive(Clone, Copy)]
pub struct Rect(pub i32, pub i32, pub i32, pub i32);

impl Rect {
    pub fn local(self, x: i32, y: i32) -> Option<(i32, i32)> {
        let Self(left, top, w, h) = self;
        ((left..left + w).contains(&x) && (top..top + h).contains(&y)).then(|| (x - left, y - top))
    }

    pub fn draw(
        self,
        c: &cairo::Context,
        draw: impl FnOnce() -> Result<(), cairo::Error>,
    ) -> Result<(), cairo::Error> {
        let Self(x, y, w, h) = self;
        c.save()?;
        c.translate(x.into(), y.into());
        c.rectangle(0., 0., w.into(), h.into());
        c.clip();
        let result = draw();
        c.restore()?;
        result
    }
}

pub fn time_reading(c: &cairo::Context, fonts: &Fonts, time: &str) -> Result<(), cairo::Error> {
    c.set_font_face(&fonts.primary);
    c.set_font_size(66.);
    // Jersey 10 has proportional digits. Keep the colon and each digit in a fixed slot.
    let mut x = 0.;
    for (index, ch) in time.chars().enumerate() {
        let mut buf = [0; 4];
        let glyph = ch.encode_utf8(&mut buf);
        let slot = if glyph == ":" { 14. } else { 28. };
        let bounds = c.text_extents(glyph)?;
        let inset = ((slot - bounds.width()) / 2.).round();
        // Shift the entire row to preserve spacing even when the hour starts with 1.
        if index == 0 {
            x = -inset;
        }
        c.move_to(x + inset - bounds.x_bearing(), 38.);
        c.show_text(glyph)?;
        x += slot;
    }

    Ok(())
}

/// The horizontal position of a full-height edge at the top and bottom of the display.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Edge {
    pub top: i32,
    pub bottom: i32,
}

impl Edge {
    pub fn at(self, y: i32) -> i32 {
        self.top
            + ((self.bottom - self.top) as f64 * y as f64 / super::HEIGHT as f64).round() as i32
    }

    pub fn shifted(self, dx: i32) -> Self {
        Self {
            top: self.top + dx,
            bottom: self.bottom + dx,
        }
    }

    // Clip the panel to its moving edge. Its contents follow the slope by row
    // so lettering and icons stay upright.
    pub fn draw(
        self,
        c: &cairo::Context,
        width: i32,
        draw: impl FnOnce(Self) -> Result<(), cairo::Error>,
    ) -> Result<(), cairo::Error> {
        let local = self.shifted(-self.top);
        let h = super::HEIGHT as f64;
        c.save()?;
        c.translate(self.top.into(), 0.);
        c.move_to(0., 0.);
        c.line_to(width.into(), 0.);
        c.line_to((local.bottom + width).into(), h);
        c.line_to(local.bottom.into(), h);
        c.close_path();
        c.clip();
        let result = draw(local);
        c.restore()?;
        result
    }
}

/// Alternate opaque paper with translucent pixels in a two-pixel checker.
pub fn dithered_paper(c: &cairo::Context, base: f64) -> Result<(), cairo::Error> {
    use cairo::Context;
    let tile = cairo::ImageSurface::create(cairo::Format::ARgb32, 2, 2)?;
    let dots = Context::new(&tile)?;
    dots.set_source_rgba(1., 1., 1., base);
    dots.paint()?;
    dots.set_source_rgb(1., 1., 1.);
    dots.rectangle(0., 0., 1., 1.);
    dots.rectangle(1., 1., 1., 1.);
    dots.fill()?;
    let pattern = cairo::SurfacePattern::create(tile);
    pattern.set_extend(cairo::Extend::Repeat);
    pattern.set_filter(cairo::Filter::Nearest);
    c.set_source(&pattern)?;
    c.paint()
}
