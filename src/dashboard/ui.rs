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
