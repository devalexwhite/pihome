# PiHome

Rust dashboard for the Raspberry Pi 5 and Hosyond 7-inch 800 × 480 DSI touchscreen.
The desktop simulator and Pi use the same Cairo frame displayed through SDL2.

![Hello screen](assets/hello.png)

## Run

Install stable Rust, pkg-config, SDL2, Cairo and DejaVu Sans. On Raspberry Pi OS Desktop the native packages are available with
`sudo apt install build-essential pkg-config libsdl2-dev libcairo2-dev fonts-dejavu-core`.

- Open the simulator with `cargo run` (or `mise x rust@stable -- cargo run` when using mise without a default Rust version).
- From the Pi's graphical session run `cargo run --release -- --fullscreen`.
- Press Escape to quit.
- Export the frame without opening a window with `cargo run -- --screenshot assets/hello.png`.

Edit `src/dashboard.rs` for the screen design. Window and command-line handling live in `src/main.rs`.
The simulator previews the display layout. Physical touchscreen operation has not been tested.

## T3 interactive preview

Ask T3 Code to “run the simulator” to launch the local preview in the browser panel.
Tap or click anywhere to move the sun horizontally. Reload to reset.
The browser requests a fresh Rust-rendered frame on each tap. The SDL window supports the same click interaction.

For manual use run `mise x rust@stable -- cargo run -- --preview` and open http://127.0.0.1:8480/. Stop with Ctrl+C. Restart after Rust or HTML changes.
