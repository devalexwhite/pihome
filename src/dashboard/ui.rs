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
