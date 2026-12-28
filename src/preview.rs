use crate::Input;
use tiny_http::{Header, Response, Server};

pub fn serve(
    mut render: impl FnMut(Option<Input>) -> Result<(cairo::ImageSurface, bool), cairo::Error>,
) -> Result<(), Box<dyn std::error::Error>> {
    let server = Server::http("127.0.0.1:8480").map_err(std::io::Error::other)?;
    println!("PiHome preview at http://127.0.0.1:8480/");
    for request in server.incoming_requests() {
        // Actions can install software or answer a question. Require a custom
        // header so a cross-origin form cannot synthesize touchscreen taps.
        let input = if request.method() == &tiny_http::Method::Post
            && request
                .headers()
                .iter()
                .any(|h| h.field.equiv("X-PiHome") && h.value.as_str() == "1")
        {
            parse_input(request.url())
        } else {
            None
        };
        let response = if request.url() == "/" {
            Response::from_string(include_str!("preview.html")).with_header(
                "Content-Type: text/html; charset=utf-8"
                    .parse::<Header>()
                    .unwrap(),
            )
        } else if request.url() == "/frame.png" || input.is_some() {
            let (frame, animating) = render(input)?;
            // Local preview can skip PNG compression during short bursts of motion.
            let fast = (animating || matches!(input, Some(Input::Scroll(..) | Input::Move(..))))
                && cfg!(target_endian = "little")
                && request
                    .headers()
                    .iter()
                    .any(|h| h.field.equiv("Accept") && h.value.as_str().contains("image/bmp"));
            let (bytes, mime) = if fast {
                (bitmap(&frame)?, "image/bmp")
            } else {
                let mut png = Vec::new();
                frame.write_to_png(&mut png)?;
                (png, "image/png")
            };
            Response::from_data(bytes)
                .with_header(Header::from_bytes("X-Animating", animating.to_string()).unwrap())
                .with_header(Header::from_bytes("Content-Type", mime).unwrap())
        } else {
            Response::from_string("Not found").with_status_code(404)
        };
        if let Err(error) = request.respond(
            response
                .with_header("X-Frame-Options: DENY".parse::<Header>().unwrap())
                .with_header("Cache-Control: no-store".parse::<Header>().unwrap()),
        ) {
            eprintln!("Preview response failed: {error}");
        }
    }
    Ok(())
}

// A top-down 32-bit BMP uses the same byte layout as opaque little-endian Cairo ARGB32.
fn bitmap(frame: &cairo::ImageSurface) -> Result<Vec<u8>, cairo::BorrowError> {
    let size = 54 + frame.stride() * frame.height();
    let mut bytes = Vec::with_capacity(size as usize);
    bytes.extend_from_slice(b"BM");
    // File header followed by BITMAPINFOHEADER (one plane, 32 bits per pixel).
    for field in [size, 0, 54, 40, frame.width(), -frame.height()] {
        bytes.extend_from_slice(&field.to_le_bytes());
    }
    bytes.extend_from_slice(&1u16.to_le_bytes());
    bytes.extend_from_slice(&32u16.to_le_bytes());
    bytes.resize(54, 0);
    frame.with_data(|pixels| bytes.extend_from_slice(pixels))?;
    Ok(bytes)
}

fn parse_input(path: &str) -> Option<Input> {
    let mut parts = path.strip_prefix('/')?.split('/');
    let kind = parts.next()?;
    let x = parts.next()?.parse().ok()?;
    let y = parts.next()?.parse().ok()?;
    match kind {
        "release" => Some(Input::Release(x, y)),
        "tap" => Some(Input::Tap(x, y)),
        "move" => Some(Input::Move(x, y)),
        "scroll" => Some(Input::Scroll(x, y, parts.next()?.parse().ok()?)),
        _ => None,
    }
}
