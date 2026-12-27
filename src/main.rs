mod dashboard;
mod preview;
use dashboard::{HEIGHT, WIDTH};
use sdl2::{
    event::{Event, WindowEvent},
    keyboard::Keycode,
    pixels::PixelFormatEnum,
};
use std::{env, error::Error, fs::File};

fn main() -> Result<(), Box<dyn Error>> {
    let mut frame = dashboard::render(WIDTH / 2)?;
    let args: Vec<_> = env::args().skip(1).collect();
    let fullscreen = match args.as_slice() {
        [] => false,
        [flag] if flag == "--preview" => return preview::serve(),
        [flag] if flag == "--fullscreen" => true,
        [flag, path] if flag == "--screenshot" => {
            frame.write_to_png(&mut File::create(path)?)?;
            return Ok(());
        }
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
    let pitch = frame.stride() as usize;
    texture.update(None, &frame.data()?, pitch)?;
    let mut events = sdl.event_pump()?;
    loop {
        canvas.clear();
        canvas.copy(&texture, None, None)?;
        canvas.present();
        match events.wait_event() {
            Event::MouseButtonDown { x, .. } if (0..WIDTH as i32).contains(&x) => {
                frame = dashboard::render(x as u32)?;
                texture.update(None, &frame.data()?, pitch)?;
            }
            Event::Quit { .. }
            | Event::KeyDown {
                keycode: Some(Keycode::Escape),
                ..
            } => break,
            Event::Window {
                win_event: WindowEvent::Close,
                ..
            } => break,
            _ => (),
        }
    }
    Ok(())
}
