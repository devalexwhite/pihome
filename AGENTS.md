# PiHome simulator in T3 Code

## Dashboard design

Read [design.md](design.md) before creating or changing dashboard UI. Follow its visual defaults and keep each module’s layout, interactions and update rules isolated in its own component.

## Game design

Use the [Chess module](src/dashboard/chess/mod.rs) as the reference for every game.

- Open in a compact widget below the clock, aligned with its left edge by default.
- Give each game a unique animated character that reacts to play. Tapping the character opens a context menu with **Maximize** and **Restart**. Maximize centers the game above other widgets. Show **Restore** in place of **Maximize** while enlarged. Tapping outside closes the menu.
- Use a semi-transparent dithered background so the landscape shows through and gameplay stays legible.
- Animate every interaction with the dashboard’s brief, eased motion, including presses, drags, moves and menu transitions.
- Put game settings in a dedicated screen in the phone settings app. Keep configuration off the dashboard.
- Save game progress locally after each move or meaningful change. Resume where the player left off after hiding the widget or restarting PiHome.

## Running the simulator

When asked to run, show or open the simulator, default to T3's interactive browser panel unless the user requests the native window.
Run `mise x rust@stable -- cargo build`, then start `target/debug/pihome --preview` as a long-running process. Reuse an existing PiHome preview on port 8480 when current. If stale, restart only the verified project preview process.
Call preview_status then preview_open with target {"kind":"environment-port","port":8480}. Reuse the PiHome tab when available, otherwise open a separate tab. Leave the tab and process running for the user. If the tab isn't visible, tell the user where to find it.
If the preview browser is stuck on "Connecting to browser" or fails to capture screenshots because the host display went to sleep, wake the display with `hyprctl dispatch 'hl.dsp.dpms("on")'` and retry.

## When finishing work in T3 Code

After completing new work in T3 Code, follow the launch steps above without waiting for a separate request. Verify that the preview shows the latest build and leave it running for the user to try.

Capture screenshots of the running simulator showing the changes, including relevant interaction states. If the work has no visible effect, capture the main screen. Embed the screenshots in the final reply using absolute file paths. If launch or capture fails, explain what prevented verification.
