# PiHome

Rust dashboard for the Raspberry Pi 5 and Hosyond 7-inch 800 × 480 DSI touchscreen.
The desktop simulator and Pi use the same Cairo frame displayed through SDL2.

![Dashboard](assets/dashboard.png)

## Install on the Pi

On 64-bit Raspberry Pi OS Desktop (Bookworm or newer), open a terminal as your desktop user and run

```sh
curl -fsSL https://pihome.thatalexguy.dev/install.sh | sh
```

Review [the installer](https://github.com/devalexwhite/pihome-site/blob/main/public/install.sh) before running. Press Space to toggle startup, Enter to install or Q to cancel. It checks the latest stable release's SHA-256 digest, installs runtime packages using sudo, checks the version and installs the executable in `~/.local/bin`.

Startup is selected by default. The desktop autostart entry imports the display environment and starts the systemd user service. Enable desktop auto-login for unattended boot. Use `systemctl --user stop pihome.service` to stop it now. Run the installer again with startup unchecked to remove the autostart entry. To run manually use `~/.local/bin/pihome --fullscreen`.

The [website repository](https://github.com/devalexwhite/pihome-site) contains the installer, dashboard recordings and deployment instructions for [pihome.thatalexguy.dev](https://pihome.thatalexguy.dev).

## Run

Install stable Rust, curl, pkg-config, SDL2, Cairo and FreeType. On Raspberry Pi OS Desktop the native packages are available with
`sudo apt install curl build-essential pkg-config libsdl2-dev libcairo2-dev libfreetype6-dev libssl-dev`.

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

## Apps

Tap the smiling pocket at the bottom right to open Apps. Tap an icon or its name to show or hide Chess, FreeCell, Tomato Timer, Verse by Dawn or T3 Code. A light grey underline marks each visible widget. Tap the X to return to the dashboard.

The launcher keeps up to three shortcuts above the pocket, newest first. Tap a shortcut to close its widget. Opening a fourth app drops the oldest shortcut and leaves its widget running. The clock stays on the dashboard and always leaves all three slots available.

## Chess

In Apps, tap the knight to play Pip. Tap a piece to see its legal moves, then tap a destination or drag the piece. Tap Pip to **Maximize**, **Restore** or **Restart**. Hold the lower player strip to reposition the compact board. The knight hides the game and brings it back. PiHome saves each move locally, including whose turn it is, so play can continue after the app closes.

Under **Phone settings → Chess**, choose Easy, Medium or Hard and play as White or Black. Save to apply difficulty to the next search. Changing color leaves games in progress intact. Restart from Pip’s menu to use the new color. The bundled chess-rs engine plays offline.

## FreeCell

In Apps, tap the playing cards. Build each suit from ace to king at the top right. The four spaces at the top left hold one card each. Stack cards in descending order, alternating black and red. Hearts and diamonds have gray faces. Any card can start an empty column. A run can move together when there are enough spare cells and empty columns to move it one card at a time.

Tap a card to see legal destinations, then tap a destination or drag the card. Pick the highest card of a run to move the group. Double-tap for a quick move. Press a buried card that cannot move to highlight its rank. **Undo** returns to the position before your move, including any cards sent home automatically.

Tap Clover, the rabbit in the hat, to maximize, restore, replay the current deal, start a new one or choose a number from 1 to 2,097,151. Clover also keeps your win and loss totals. Leaving a played deal for a different one counts as a loss. Restarting the same deal or hiding the widget does not. Hold the footer to reposition the compact board. PiHome saves the deal and undo history locally after each turn.

**Phone settings → FreeCell** controls tap shortcuts, undo depth and placement, automatic moves, low-move warnings, deal order, confirmations, red suit shading and card transparency.

The [Palm release of Acid FreeCell](https://palmdb.net/app/acid-freecell) documents these play options in its built-in help. It also offered sound, animation controls, a battery reading, detailed statistics and custom backgrounds. PiHome uses its own artwork, motion and landscape. Its numbered shuffle is repeatable within PiHome. Palm deal numbers may differ. The [FreeCell FAQ](https://www.solitairelaboratory.com/fcfaq.html) explains sequence moves and safe play to the foundations.

## T3 Code sessions

In Apps, tap the robot to toggle active sessions, pending input and open pull requests. The visible list or open chat checks for changes one second after each successful read. Updates pause while you compose an answer. Tap a row to read up to 100 recent messages. Drag to scroll. For an answerable question, tap **ANSWER**, select an option or type a response, then tap **SEND ANSWER**. Approvals and secrets stay in T3.

PiHome looks for `t3` on the host PATH or in `~/.local/bin`. If missing, **INSTALL T3** runs the [official installer](https://t3.codes/install.sh) as the current user. Run `t3 connect` in a terminal afterward and sign in with T3 Connect.

Local sessions use the read-only T3 v2 SQLite projections under `$T3CODE_HOME/userdata` (default `~/.t3/userdata`), tested with T3 v0.1.18. Schema changes may require an update. PiHome rechecks the pending question before calling `t3 thread send`. T3 routes messages to the current question, so avoid answering simultaneously from another client.

For other machines on T3 Connect, open **Phone settings → Integrations → T3 Code**, paste a host’s MCP URL (`t3 mcp url` or **Settings → Sharing & access → MCP URL** in T3 Code), and tap **Connect T3** to approve [T3 outside-agent access](https://t3.codes/docs/outside-agents) with OAuth. PiHome saves the token in its owner-only settings file and shows active sessions from each connected host plus its reachable `t3 environment link` peers. You can still supply `PIHOME_T3_MCP_URL` and `PIHOME_T3_TOKEN_FILE` in the environment if preferred.

## Phone settings

Open Apps and tap the winking Settings gear. Scan the code with a phone on the same Wi-Fi and keep the drawer open while editing. Save applies changes immediately. Closing the drawer or waiting ten minutes ends the session. Reopen it for a new code. The temporary settings server listens on the Wi-Fi IPv4 address on TCP port 8481. The phone needs a direct route to that address.

On the Raspberry Pi, run the native application with NetworkManager, nmcli and systemd available. The desktop user needs permission to manage Wi-Fi and reboot. For shared networking install dnsmasq-base and use a Wi-Fi adapter with access point support. PiHome generates a self-signed HTTPS certificate per session. Check the SHA-256 fingerprint shown on the Pi against the browser certificate details before entering credentials. Use only a trusted network.

If the Pi is offline, opening settings starts a temporary password-protected **PiHome Setup** hotspot. Scan the Wi-Fi code, accept the join prompt, stay connected even without internet, then tap **NEXT** on PiHome and scan the settings code. Under **SYSTEM**, enter the home SSID and password (open or WPA personal) and confirm the switch. PiHome hands credentials to NetworkManager. Rejoin the home Wi-Fi on the phone and scan the new code. If the join fails, check the display for the replacement setup code. The restart control confirms before rebooting the Pi.

The simulator uses HTTP for testing and disables hotspot creation, network changes and restart. Use test data only. With no NetworkManager Wi-Fi address it falls back to loopback, which only works on the simulator host. Settings live in `$XDG_CONFIG_HOME/pihome` (normally `~/.config/pihome`) in separate `settings.json` and `simulator.json` files. A supplied HEY token is stored in plain text in that owner-only file and omitted from API responses.

### Software updates

**Automatic updates** is on by default, including for existing installations. On a supported Pi, PiHome checks for a stable release nightly between 3 and 5 AM local time. It waits for five minutes of inactivity with settings closed and no running or paused timer. Downloads run in the background. PiHome checks again that it is idle and still within the overnight window before installing and restarting. Failures retry after 30 minutes within the same window. To opt out, uncheck **Automatic updates** under **System** and tap **Save**.

Open **System → Check for updates** on the paired phone. On 64-bit Raspberry Pi OS (Bookworm or newer), save pending settings, then choose **Install and restart** and confirm. Leave settings open during the download. PiHome restarts with the same arguments, including fullscreen, and keeps saved settings. Active timers and the pairing session end. The simulator can check GitHub but cannot install.

Run a standalone executable in a directory writable by the desktop user. For example, after building with `cargo build --release --locked`, run `install -Dm755 target/release/pihome ~/.local/bin/pihome` once and launch `~/.local/bin/pihome --fullscreen`. Launching through Cargo can rebuild the checkout over an installed update.

PiHome checks stable releases from the public `devalexwhite/pihome` repository. It verifies the downloaded ARM64 executable against GitHub’s SHA-256 asset digest and runs its version check before replacing the current executable atomically. The previous binary stays alongside it as `.pihome.previous`. If the operating system refuses to launch the update, PiHome restores the old file. For problems after launch, stop the app and move the backup back to its original name.

### Publishing a release

The [release workflow](.github/workflows/release.yml) runs after each merge or direct push to GitHub’s default branch. It tests and builds on ARM64 using Debian Bookworm, verifies the binary version, and publishes `pihome-linux-aarch64` with generated notes and a tag pointing to the pushed commit.

The workflow increments the latest stable tag’s patch number in the build checkout only. To choose a higher version, set it in [Cargo.toml](Cargo.toml), refresh [Cargo.lock](Cargo.lock) with `cargo check`, and commit both. No manual tag is needed. Protect the default branch and release tags because devices trust this repository’s releases.

### Sources

- **Weather** · Search for a city or postal code, pick a result, select 5, 15, 30 or 60 minutes and °C or °F, then save. Search and forecasts require internet access.
- **Gmail and Google Calendar** · [Set up Google sign-in](#google-sign-in) once. In **Integrations → Google**, connect each account, select inboxes and individual calendars, then tap **Save**. The timeline shows up to 50 recent messages per inbox and up to 250 events per calendar, including recurring occurrences. Anyone at the display can open message bodies and event details.
- **HEY Email and HEY Calendar** · Toggle each independently. Enter a HEY access token under **HEY connection**, or install the [official HEY CLI](https://github.com/basecamp/hey-cli) and run `hey auth login` as the user running PiHome for a refreshable login. PiHome searches the service PATH, then `~/bin`, `~/.local/bin`, `~/.local/share/mise/shims`, `~/go/bin`, `/usr/local/bin` and Homebrew locations. A saved token takes precedence and must be replaced when it expires. Select **Remove saved token** to switch back to the CLI. The display shows Imbox thread subjects and senders, and calendar events including recurring occurrences. Both sources start off. Enable them in phone settings and save. Check the status next to each source after refreshing. The timeline covers the past 24 hours and the next 24 hours.
- **RSS** · Add up to eight HTTPS RSS or Atom feed URLs, one per line. In **Integrations → RSS**, tap **Import OPML** to append feeds from a file, including nested folders. PiHome keeps existing addresses, skips duplicates and invalid URLs, and fills the remaining slots in file order. Review the list and tap **Save**. The file stays on your phone. Entries need a title and a publication or update time.

Integrations refresh every 15 minutes and retry failures after five minutes. The phone shows each source's last update or error. Only configured sources contribute events.

### Google sign-in

**One-time setup on the Pi.** Install [gog](https://github.com/openclaw/gogcli) (tested with v0.52.0) for the PiHome user. Enable Gmail and Google Calendar APIs in a Google Cloud project, configure the OAuth consent screen and add test users if needed. Download a Desktop app OAuth client and run `gog auth credentials /path/to/client.json`. Check that the PiHome service user can run `gog --no-input auth list --check` with an unlocked keyring. Use a dedicated PiHome user if you already use gog for other services, since signing in again can replace an account’s existing authorization.

**On your phone**, scan the settings code, verify the Pi’s certificate, then open **Integrations → Google**.

1. Enter the email address and tap **Sign in with Google**. If your browser blocks the new tab, tap **Open Google sign-in**.
2. Choose the same account on Google and approve read-only Gmail and Calendar access.
3. With a Desktop client, the browser goes to a local `127.0.0.1` page that won’t load on your phone. Copy its full address, return to settings, paste it under **Return URL** and tap **Connect** within five minutes. Keep this URL private.
4. Choose the inboxes and calendars to display and tap **Save**. Repeat for additional accounts. Clearing a selection hides that source. To remove the login from the Pi’s keyring, run `gog auth remove you@example.com`.

**Automatic return (optional).** [Google’s web redirect rules](https://developers.google.com/identity/protocols/oauth2/web-server#uri-validation) exclude the Pi’s LAN IP. To skip copying the URL, host [the callback page](extras/google-callback.html) on a trusted HTTPS domain without analytics, query logging or an opener isolation policy. Use a Web application OAuth client with that exact callback URL registered. Import its JSON with `gog auth credentials`, set `PIHOME_GOOGLE_REDIRECT_URI` to the same URL in the PiHome service environment and restart PiHome. The page hands the response back to the settings tab. If the browser isolates the tabs, use the return URL field. Google refresh tokens stay in gog’s keyring.

**Simulator.** Google sign-in is disabled over unencrypted LAN previews. Run `PIHOME_LOCAL_SETTINGS=1 target/debug/pihome --preview` to open settings on the simulator host only. Use the settings QR link in a browser on that host. A Desktop OAuth client can return directly to the local settings server.

## Timeline

Tap the timeline icon at the top right to open the drawer. Tap a source icon to show only its events, then tap it again to restore all events. The close button at the top returns to the launcher.

The drawer opens with the start of the current local hour centered. Drag the list or use a mouse wheel to browse the previous 24 hours and the next 24 hours. Changing filters or reopening the drawer returns to the current hour.

RSS and email appear only in the history. Calendar events and changes in forecast conditions also appear ahead of time. Verse by Dawn shows the daily verse at 6 AM and reading plans at 6 PM. Times use the Pi’s local time zone.

Tap an event to open its details. Drag or scroll to read longer entries, then tap the X or outside the dialog to return. Email opens the latest message in the thread, with recipients as provided by HEY. Verse and reading plan entries open the same dialog as the dashboard widget.

## Weather landscape

The landscape uses current weather codes and cloud cover from [Open-Meteo](https://open-meteo.com/) for the selected location. Defaults are Hilliard, Ohio 43026, Fahrenheit and a 15-minute refresh interval. Failed requests retry after a minute and leave the last scene in place. The dashboard starts with clear skies while waiting for data.

Cloud motion, rain splashes, lightning timing and snow depth are visual simulations. Snow builds over two minutes and melts over ten minutes after snowfall stops. Depth resets on restart.

Use `cargo run -- --screenshot scene.png snow` to render a sample with accumulated snow. Other samples are `clear`, `rain` and `storm`. Omit the sample to fetch live conditions.

The sun follows local sunrise and sunset calculated offline for the weather coordinates. Twilight lasts an hour around each event. At night the cabin lights and chimney smoke appear, and the clock switches to light text. The crescent moon is decorative. To inspect a particular time on today's date, append a host-local time to a weather sample, for example `cargo run -- --screenshot night.png rain 22:00`.
