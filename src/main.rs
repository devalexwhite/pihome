mod dashboard;
mod preview;
mod weather;
use chrono::Local;
use dashboard::{Dashboard, HEIGHT, WIDTH};
use sdl2::{
    event::{Event, WindowEvent},
    keyboard::Keycode,
    pixels::PixelFormatEnum,
};
use std::{env, error::Error, fs::File};

fn main() -> Result<(), Box<dyn Error>> {
    let mut dashboard = Dashboard::new(weather::HILLIARD)?;
    let args: Vec<_> = env::args().skip(1).collect();
    if let [flag, path, sample @ ..] = args.as_slice() {
        if flag == "--screenshot" && sample.len() <= 2 {
            use dashboard::landscape::Conditions;
            use std::time::Duration;
            let (conditions, seconds) = match sample.first().map(String::as_str) {
                None => (
                    weather::fetch(&weather::HILLIARD).unwrap_or_else(|error| {
                        eprintln!("Weather unavailable: {error}");
                        Conditions::default()
                    }),
                    0,
                ),
                Some("rain") => (Conditions::from_code(63, 95), 4),
                Some("snow") => (Conditions::from_code(73, 100), 120),
                Some("storm") => (Conditions::from_code(95, 100), 3),
                Some("clear") => (Conditions::default(), 0),
                _ => return Err("Expected clear, rain, snow or storm".into()),
            };
            dashboard.update(Duration::ZERO, Some(conditions));
            dashboard.update(Duration::from_secs(seconds), None);
            let now = Local::now();
            let at = if let Some(time) = sample.get(1) {
                now.with_time(chrono::NaiveTime::parse_from_str(time, "%H:%M")?)
                    .single()
                    .ok_or("Invalid or ambiguous local time")?
            } else {
                now
            };
            dashboard
                .render(at)?
                .write_to_png(&mut File::create(path)?)?;
            return Ok(());
        }
    }
    let start = std::time::Instant::now();
    let weather = weather::subscribe(weather::HILLIARD);
    let mut render = |tap: Option<(i32, i32)>| {
        dashboard.update(start.elapsed(), weather.try_iter().last());
        if let Some((x, y)) = tap {
            dashboard.tap(x, y);
        }
        dashboard
            .render(Local::now())
            .map(|frame| (frame, dashboard.animating()))
    };
    let fullscreen = match args.as_slice() {
        [] => false,
        [flag] if flag == "--preview" => return preview::serve(render),
        [flag] if flag == "--fullscreen" => true,
        _ => return Err("Usage: pihome [--preview | --fullscreen | --screenshot FILE.png]".into()),
    };
    let sdl = sdl2::init()?;
    let video = sdl.video()?;
    let mut builder = video.window("PiHome", WIDTH, HEIGHT);
    if fullscreen {
        builder.fullscreen_desktop();
        sdl.mouse().show_cursor(false);
    }
    let mut canvas = builder.position_centered().build()?.into_canvas().build()?;
    canvas.set_logical_size(WIDTH, HEIGHT)?;
    let creator = canvas.texture_creator();
    let mut texture = creator.create_texture_static(PixelFormatEnum::ARGB8888, WIDTH, HEIGHT)?;
    let (mut frame, mut animating) = render(None)?;
    let pitch = frame.stride() as usize;
    texture.update(None, &frame.data()?, pitch)?;
    let mut events = sdl.event_pump()?;
    loop {
        canvas.clear();
        canvas.copy(&texture, None, None)?;
        canvas.present();

        let tap = match events.wait_event_timeout(if animating { 12 } else { 100 }) {
            Some(
                Event::Quit { .. }
                | Event::KeyDown {
                    keycode: Some(Keycode::Escape),
                    ..
                }
                | Event::Window {
                    win_event: WindowEvent::Close,
                    ..
                },
            ) => return Ok(()),
            Some(Event::MouseButtonDown {
                mouse_btn: sdl2::mouse::MouseButton::Left,
                x,
                y,
                ..
            }) => Some((x, y)),
            _ => None,
        };
        (frame, animating) = render(tap)?;
        texture.update(None, &frame.data()?, pitch)?;
    }
}
