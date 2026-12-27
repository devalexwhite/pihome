use crate::dashboard;
use tiny_http::{Header, Response, Server};

pub fn serve() -> Result<(), Box<dyn std::error::Error>> {
    let server = Server::http("127.0.0.1:8480").map_err(std::io::Error::other)?;
    println!("PiHome preview at http://127.0.0.1:8480/");
    for request in server.incoming_requests() {
        let response = if request.url() == "/" {
            Response::from_string(include_str!("preview.html")).with_header(
                "Content-Type: text/html; charset=utf-8"
                    .parse::<Header>()
                    .unwrap(),
            )
        } else if let Some(x) = request
            .url()
            .strip_prefix("/frame/")
            .and_then(|x| x.parse::<u32>().ok())
            .filter(|&x| x < dashboard::WIDTH)
        {
            let mut png = Vec::new();
            dashboard::render(x)?.write_to_png(&mut png)?;
            Response::from_data(png)
                .with_header("Content-Type: image/png".parse::<Header>().unwrap())
        } else {
            Response::from_string("Not found").with_status_code(404)
        };
        if let Err(error) = request
            .respond(response.with_header("Cache-Control: no-store".parse::<Header>().unwrap()))
        {
            eprintln!("Preview response failed: {error}");
        }
    }
    Ok(())
}
