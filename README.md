# PiHome

Rust dashboard for the Raspberry Pi 5 and Hosyond 7-inch 800 × 480 DSI touchscreen.
The desktop simulator and Pi use the same Cairo frame displayed through SDL2.

![Dashboard](assets/dashboard.png)

## Run

Install stable Rust, curl, pkg-config, SDL2, Cairo and FreeType. On Raspberry Pi OS Desktop the native packages are available with
`sudo apt install curl build-essential pkg-config libsdl2-dev libcairo2-dev libfreetype6-dev`.

- Open the simulator with `cargo run` (or `mise x rust@stable -- cargo run` when using mise without a default Rust version).
- From the Pi's graphical session run `cargo run --release -- --fullscreen`.
- Press Escape to quit.
- Export the frame without opening a window with `cargo run -- --screenshot assets/dashboard.png`.

See [design.md](design.md) for the design system. Layout lives in `src/dashboard.rs`, the clock in `src/dashboard/clock.rs` and shared fonts in `src/dashboard/ui.rs`. Window and command-line handling live in `src/main.rs`.
The simulator previews the display layout. Physical touchscreen operation has not been tested.

## T3 interactive preview

Ask T3 Code to “run the simulator” to launch the local preview in the browser panel.
The clock uses the host’s local time. Both displays animate the landscape at up to 10 frames per second. The browser pauses requests while hidden.

For manual use run `mise x rust@stable -- cargo run -- --preview` and open http://127.0.0.1:8480/. Stop with Ctrl+C. Restart after Rust or HTML changes.

## Timeline

Tap the timeline icon at the top right to open the drawer. Tap a source icon to show only its events, then tap it again to restore all events. The close button at the top returns to the launcher.

The drawer opens with the start of the current local hour centered. Drag the list or use a mouse wheel to browse the previous 24 hours and the next 24 hours. Changing filters or reopening the drawer returns to the current hour.

Events use a repeating sample schedule. X, RSS and email appear only in the history. Calendar and weather events also appear ahead of time. Sample weather is independent of the live landscape.

## Weather landscape

The landscape uses current weather codes and cloud cover from [Open-Meteo](https://open-meteo.com/) for Hilliard, Ohio 43026. The host supplies coordinates from `src/weather.rs` and polls every 15 minutes. Failed requests retry after a minute and leave the last scene in place. The dashboard starts with clear skies while waiting for data.

Cloud motion, rain splashes, lightning timing and snow depth are visual simulations. Snow builds over two minutes and melts over ten minutes after snowfall stops. Depth resets on restart.

Use `cargo run -- --screenshot scene.png snow` to render a sample with accumulated snow. Other samples are `clear`, `rain` and `storm`. Omit the sample to fetch live conditions.

The sun follows local sunrise and sunset calculated offline for the weather coordinates. Twilight lasts an hour around each event. At night the cabin lights and chimney smoke appear, and the clock switches to light text. The crescent moon is decorative. To inspect a particular time on today's date, append a host-local time to a weather sample, for example `cargo run -- --screenshot night.png rain 22:00`.
