mod dashboard;
mod opponent;
mod preview;
mod settings;
mod sources;
mod t3;
mod verse_by_dawn;
mod weather;
use chrono::Local;
use dashboard::{Dashboard, HEIGHT, WIDTH};
use sdl2::{
    event::{Event, WindowEvent},
    keyboard::Keycode,
    pixels::PixelFormatEnum,
};
use std::{env, error::Error, fs::File};

#[derive(Clone, Copy)]
enum Input {
    Tap(i32, i32),
    Move(i32, i32),
    Release(i32, i32),
    Scroll(i32, i32, i32),
}

fn main() -> Result<(), Box<dyn Error>> {
    if env::args_os().skip(1).eq(["--version"]) {
        println!("{}", env!("CARGO_PKG_VERSION"));
        return Ok(());
    }
    let mut dashboard = Dashboard::new(weather::HILLIARD)?;
    let args: Vec<_> = env::args().skip(1).collect();
    if let [flag, path, sample @ ..] = args.as_slice() {
        if flag == "--screenshot" && sample.len() <= 2 {
            use dashboard::landscape::Conditions;
            use std::time::Duration;
            let (conditions, seconds) = match sample.first().map(String::as_str) {
                None => (
                    weather::fetch(&settings::Weather::default())
                        .map(|r| r.0)
                        .unwrap_or_else(|error| {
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
    let mut host = settings::Host::start(args == ["--preview"])?;
    host.restore_dashboard(&mut dashboard);
    let mut opponent = opponent::Opponent::default();
    let mut t3 = t3::Host::new(host.t3_endpoints().to_vec());
    let mut render = |input: Option<Input>| {
        host.update(&mut dashboard, start.elapsed());
        let now = Local::now();
        match input {
            Some(Input::Release(x, y)) => dashboard.release(x, y),
            Some(Input::Tap(x, y)) => dashboard.tap(x, y),
            Some(Input::Move(x, y)) => dashboard.pointer_move(x, y, now),
            Some(Input::Scroll(x, y, delta)) => dashboard.scroll(x, y, delta, now),
            None => {}
        }
        opponent.sync(&mut dashboard.chess);
        host.save_dashboard(&mut dashboard);
        t3.sync(&mut dashboard.t3, host.t3_endpoints());
        host.sync_session(&mut dashboard);
        host.poll_updates(
            now.naive_local(),
            start.elapsed(),
            input.is_some()
                || dashboard.settings_open()
                || dashboard.timer_active()
                || dashboard.animating(),
        );
        dashboard
            .render(now)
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

        let input = match events.wait_event_timeout(if animating { 12 } else { 100 }) {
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
            }) => Some(Input::Tap(x, y)),
            Some(Event::MouseMotion {
                mousestate, x, y, ..
            }) if mousestate.left() => Some(Input::Move(x, y)),
            Some(Event::MouseButtonUp {
                x,
                y,
                mouse_btn: sdl2::mouse::MouseButton::Left,
                ..
            }) => Some(Input::Release(x, y)),
            Some(Event::MouseWheel {
                mouse_x,
                mouse_y,
                y,
                precise_y,
                direction,
                ..
            }) => {
                let steps = if precise_y == 0. { y as f32 } else { precise_y };
                let sign = if direction == sdl2::mouse::MouseWheelDirection::Flipped {
                    1.
                } else {
                    -1.
                };
                Some(Input::Scroll(
                    mouse_x,
                    mouse_y,
                    (sign * steps * 56.).round() as i32,
                ))
            }
            _ => None,
        };
        (frame, animating) = render(input)?;
        texture.update(None, &frame.data()?, pitch)?;
    }
}
