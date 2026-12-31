use super::{
    network::{secret, Network},
    update, Config, Screen, Status,
};
use serde_json::{json, Value};
use std::{
    io::Read,
    path::PathBuf,
    sync::mpsc::{Receiver, Sender},
    time::{Duration, Instant},
};
use tiny_http::{Header, Method, Request, Response, Server, SslConfig};

const LIFETIME: Duration = Duration::from_secs(600);

pub(super) struct Service {
    pub path: PathBuf,
    pub config: Config,
    pub device: bool,
    pub send: Sender<Config>,
    pub status: Status,
    pub(super) google: Option<super::google::Pending>,
    pub oauth: Option<crate::t3::PendingOAuth>,
}

enum Action {
    Restart,
    Update(update::Update),
    Connect(String, String),
}

fn respond(request: Request, code: u16, mime: &str, body: impl Into<Vec<u8>>) {
    let mut response = Response::from_data(body.into()).with_status_code(code);
    let policy = "default-src 'self'; style-src 'self' 'unsafe-inline'; script-src 'self' 'unsafe-inline'; frame-ancestors 'none'; form-action 'none'";
    for (name, value) in [
        ("Content-Type", mime),
        ("Cache-Control", "no-store"),
        ("Referrer-Policy", "no-referrer"),
        ("X-Frame-Options", "DENY"),
        ("Content-Security-Policy", policy),
    ] {
        response.add_header(Header::from_bytes(name, value).unwrap());
    }
    let _ = request.respond(response);
}

fn redirect(request: Request, location: &str) {
    let mut response = Response::from_data(Vec::new()).with_status_code(302);
    for (name, value) in [
        ("Location", location),
        ("Cache-Control", "no-store"),
        ("Referrer-Policy", "no-referrer"),
    ] {
        response.add_header(Header::from_bytes(name, value).unwrap());
    }
    let _ = request.respond(response);
}

fn body(request: &mut Request) -> Result<Value, &'static str> {
    let mut bytes = Vec::new();
    if request.body_length().is_none_or(|s| s > 16384) {
        return Err("Invalid request size");
    }
    request
        .as_reader()
        .take(16385)
        .read_to_end(&mut bytes)
        .map_err(|_| "Read failed")?;
    serde_json::from_slice(&bytes).map_err(|_| "Invalid request")
}

fn search(name: &str) -> Result<Value, &'static str> {
    let mut url = url::Url::parse("https://geocoding-api.open-meteo.com/v1/search").unwrap();
    url.query_pairs_mut()
        .append_pair("name", name)
        .append_pair("count", "6");
    let data: Value = serde_json::from_slice(&crate::sources::get(url.as_str(), None)?)
        .map_err(|_| "Search failed")?;
    Ok(data["results"].clone())
}

impl Service {
    pub fn run(mut self, stop: &Receiver<()>, screen: &Sender<Screen>) -> Result<(), &'static str> {
        let closed = || !matches!(stop.try_recv(), Err(std::sync::mpsc::TryRecvError::Empty));
        while !closed() {
            let network = Network::open(self.device)?;
            let ip = network.ip;
            let scheme = if self.device { "https" } else { "http" };
            let note;
            let server = if self.device {
                let key = rcgen::generate_simple_self_signed(vec![ip.to_string()])
                    .map_err(|_| "Cannot create certificate")?;
                let digest = openssl::sha::sha256(key.cert.der());
                let fingerprint: String = digest.iter().map(|byte| format!("{byte:02X}")).collect();
                note = format!(
                    "Verify SHA-256 · 10 min\n{}\n{}",
                    &fingerprint[..32],
                    &fingerprint[32..]
                );
                Server::https(
                    (ip, 8481),
                    SslConfig {
                        certificate: key.cert.pem().into_bytes(),
                        private_key: key.signing_key.serialize_pem().into_bytes(),
                    },
                )
            } else {
                note = if ip.is_loopback() {
                    "Local preview only".into()
                } else {
                    "Same Wi-Fi · Preview · 10 min".into()
                };
                Server::http((ip, 8481))
            }
            .map_err(|_| "Settings port 8481 unavailable")?;
            self.google = None;
            let token = secret();
            let origin = format!("{scheme}://{ip}:8481");
            let link = format!("{origin}/#{token}");
            screen
                .send(Screen::Ready {
                    link,
                    wifi: network.wifi.clone(),
                    note,
                })
                .map_err(|_| "Closed")?;
            let deadline = Instant::now() + LIFETIME;
            loop {
                if closed() {
                    return Ok(());
                }
                if Instant::now() >= deadline {
                    return Err("Settings link expired");
                }
                let Some(req) = server
                    .recv_timeout(Duration::from_millis(150))
                    .map_err(|_| "Settings unavailable")?
                else {
                    continue;
                };
                if closed() || Instant::now() >= deadline {
                    return Err("Settings link expired");
                }
                if let Some(action) = self.handle(req, &token, &network, &origin) {
                    drop(server);
                    match action {
                        Action::Update(update) => {
                            let _ = screen.send(Screen::Message("Restarting PiHome…"));
                            return update.restart();
                        }
                        Action::Restart => {
                            let _ = screen.send(Screen::Message("Restarting PiHome…"));
                            let result = std::process::Command::new("systemctl")
                                .args(["--no-ask-password", "reboot"])
                                .status();
                            if result.is_ok_and(|status| status.success()) {
                                return Ok(());
                            }
                            return Err("Restart unavailable");
                        }
                        Action::Connect(ssid, password) => {
                            let _ = screen.send(Screen::Message("Joining Wi-Fi…"));
                            let joined = network.connect(&ssid, &password);
                            let _ = screen.send(Screen::Message(if joined {
                                "Wi-Fi connected"
                            } else {
                                "Join failed · Check password"
                            }));
                            std::thread::sleep(Duration::from_secs(2));
                            break;
                        }
                    }
                }
            }
        }
        Ok(())
    }

    fn t3_list(&self) -> Value {
        json!(self
            .config
            .t3_endpoints
            .iter()
            .map(|e| json!({
                "url": e.url,
                "label": e.label,
                "connected": !e.token.is_empty()
            }))
            .collect::<Vec<_>>())
    }

    fn handle(
        &mut self,
        mut req: Request,
        token: &str,
        network: &Network,
        origin: &str,
    ) -> Option<Action> {
        let (path, query) = req.url().split_once('?').unwrap_or((req.url(), ""));
        if req.method() == &Method::Get {
            match path {
                "/" => respond(
                    req,
                    200,
                    "text/html; charset=utf-8",
                    include_str!("mobile.html"),
                ),
                "/oauth2/callback" if network.ip.is_loopback() => respond(
                    req,
                    200,
                    "text/html; charset=utf-8",
                    include_str!("../../extras/google-callback.html"),
                ),
                "/t3/callback" => {
                    let mut code = String::new();
                    let mut state = String::new();
                    let mut error = String::new();
                    for (k, v) in url::form_urlencoded::parse(query.as_bytes()) {
                        match k.as_ref() {
                            "code" => code = v.into_owned(),
                            "state" => state = v.into_owned(),
                            "error" => error = v.into_owned(),
                            _ => {}
                        }
                    }
                    let pending = self.oauth.take();
                    if !error.is_empty() {
                        redirect(
                            req,
                            if error == "access_denied" {
                                "/?t3=denied"
                            } else {
                                "/?t3=error"
                            },
                        );
                        return None;
                    }
                    let Some(pending) = pending else {
                        redirect(req, "/?t3=error");
                        return None;
                    };
                    match crate::t3::oauth_finish(&pending, &code, &state) {
                        Ok(endpoint) => {
                            let mut next = self.config.clone();
                            if let Some(existing) = next
                                .t3_endpoints
                                .iter_mut()
                                .find(|e| e.url == endpoint.url)
                            {
                                *existing = endpoint;
                            } else if next.t3_endpoints.len() < 8 {
                                next.t3_endpoints.push(endpoint);
                            } else {
                                redirect(req, "/?t3=limit");
                                return None;
                            }
                            if next.save(&self.path).is_ok()
                                && self.send.send(next.clone()).is_ok()
                            {
                                self.config = next;
                                redirect(req, "/?t3=connected");
                            } else {
                                redirect(req, "/?t3=error");
                            }
                        }
                        Err(_) => redirect(req, "/?t3=error"),
                    }
                }
                "/jersey.ttf" => respond(
                    req,
                    200,
                    "font/ttf",
                    include_bytes!("../../assets/fonts/Jersey10-Regular.ttf").as_slice(),
                ),
                "/plex.ttf" => respond(
                    req,
                    200,
                    "font/ttf",
                    include_bytes!("../../assets/fonts/IBMPlexMono-Medium.ttf").as_slice(),
                ),
                _ => respond(req, 404, "text/plain", "Not found"),
            }
            return None;
        }
        if req.method() != &Method::Post
            || !req.headers().iter().any(|h| {
                h.field.equiv("Authorization") && h.value.as_str() == format!("Bearer {token}")
            })
        {
            respond(req, 403, "text/plain", "Scan the settings code again.");
            return None;
        }
        // Calendar discovery can take several requests. Keep status and saves responsive.
        if path == "/google" {
            static DISCOVERY: std::sync::Mutex<()> = std::sync::Mutex::new(());
            std::thread::spawn(move || {
                let Ok(_guard) = DISCOVERY.try_lock() else {
                    respond(req, 409, "text/plain", "Already refreshing Google accounts.");
                    return;
                };
                match body(&mut req).and_then(|_| crate::sources::google::discover()) {
                    Ok(data) => respond(req, 200, "application/json", data.to_string()),
                    Err(msg) => respond(req, 400, "text/plain", msg),
                }
            });
            return None;
        }
        let mut action = None;
        let path = path.to_owned();
        let result = body(&mut req).and_then(|v| self.api(&path, v, network, origin, &mut action));
        match result {
            Ok(data) => respond(req, 200, "application/json", data.to_string()),
            Err(msg) => respond(req, 400, "text/plain", msg),
        }
        action
    }

    fn api(
        &mut self,
        path: &str,
        v: Value,
        network: &Network,
        origin: &str,
        action: &mut Option<Action>,
    ) -> Result<Value, &'static str> {
        match path {
            "/google/start" | "/google/finish" if !self.device && !network.ip.is_loopback() => {
                Err("Google sign-in requires the Pi’s HTTPS settings or a localhost preview.")
            }
            "/google/start" => {
                self.google = None;
                let (pending, response) = super::google::start(
                    v["email"].as_str().unwrap_or(""),
                    network.ip.is_loopback(),
                )?;
                self.google = Some(pending);
                Ok(response)
            }
            "/google/finish" => {
                super::google::finish(&mut self.google, v["url"].as_str().unwrap_or(""))
            }
            "/google/cancel" => {
                self.google = None;
                Ok(json!({}))
            }
            "/status" => Ok(json!(*self.status.lock().unwrap())),
            "/load" => Ok(json!({
                "weather":self.config.weather,
                "chess":self.config.chess,
                "freecell":self.config.freecell,
                "gmail":self.config.gmail,
                "google_calendars":self.config.google_calendars,
                "email":self.config.email,
                "calendar":self.config.calendar,
                "rss":self.config.rss,
                "hasHey":!self.config.hey_token.is_empty(),
                "hasVerseByDawn":!self.config.verse_by_dawn_token.is_empty(),
                "verseByDawnUrl":self.config.verse_by_dawn_url,
                "t3":self.t3_list(),
                "googleSignIn":self.device || network.ip.is_loopback(),
                "t3OAuthSupported":self.device || network.ip.is_loopback(),
                "ssid":network.ssid,
                "device":self.device,
                "version":update::VERSION,
                "automatic_updates": self.config.automatic_updates,
                "canInstall":self.device && update::SUPPORTED,
                "hotspot":network.wifi.is_some()
            })),
            "/search" => search(v["name"].as_str().ok_or("Enter a city or postal code")?),
            "/save" => {
                if !v["weather"].is_object() {
                    return Err("Missing weather settings");
                }
                let forget = v["forgetHey"] == true;
                let forget_vbd = v["forgetVerseByDawn"] == true;
                let freecell = v.get("freecell").is_some();
                let chess = v.get("chess").is_some();
                let automatic = v.get("automatic_updates").is_some();
                let vbd_url_present = v.get("verse_by_dawn_url").is_some();
                let gmail = v.get("gmail").is_some();
                let calendars = v.get("google_calendars").is_some();
                let mut next: Config = serde_json::from_value(v).map_err(|_| "Invalid settings")?;
                if !gmail {
                    next.gmail = self.config.gmail.clone();
                }
                if !calendars {
                    next.google_calendars = self.config.google_calendars.clone();
                }
                if !freecell {
                    next.freecell = self.config.freecell;
                }
                if !chess {
                    next.chess = self.config.chess;
                }
                if !automatic {
                    next.automatic_updates = self.config.automatic_updates;
                }
                if forget {
                    next.hey_token.clear()
                } else if next.hey_token.is_empty() {
                    next.hey_token = self.config.hey_token.clone()
                }
                if forget_vbd {
                    next.verse_by_dawn_token.clear();
                } else if next.verse_by_dawn_token.is_empty() {
                    next.verse_by_dawn_token = self.config.verse_by_dawn_token.clone();
                }
                if !vbd_url_present {
                    next.verse_by_dawn_url = self.config.verse_by_dawn_url.clone();
                } else {
                    next.verse_by_dawn_url = next.verse_by_dawn_url.trim().to_owned();
                }
                next.t3_endpoints = self.config.t3_endpoints.clone();
                next.widgets = self.config.widgets.clone();
                next.validate()?;
                next.save(&self.path).map_err(|_| "Cannot save settings")?;
                self.config = next;
                self.send
                    .send(self.config.clone())
                    .map_err(|_| "Dashboard closed")?;
                Ok(json!({
                    "hasHey":!self.config.hey_token.is_empty(),
                    "hasVerseByDawn":!self.config.verse_by_dawn_token.is_empty()
                }))
            }
            "/t3/start" => {
                let raw_url = v["url"].as_str().unwrap_or("");
                if self.config.t3_endpoints.len() >= 8
                    && !self
                        .config
                        .t3_endpoints
                        .iter()
                        .any(|e| e.url == raw_url.trim())
                {
                    return Err("Remove a T3 host before adding another");
                }
                let redirect_uri = format!("{origin}/t3/callback");
                let (authorize_url, pending) = crate::t3::oauth_start(raw_url, &redirect_uri)?;
                self.oauth = Some(pending);
                Ok(json!({"authorizeUrl": authorize_url}))
            }
            "/t3/remove" => {
                let url = v["url"].as_str().ok_or("Missing T3 URL")?;
                let mut next = self.config.clone();
                next.t3_endpoints.retain(|e| e.url != url);
                next.save(&self.path).map_err(|_| "Cannot save settings")?;
                self.config = next;
                self.send
                    .send(self.config.clone())
                    .map_err(|_| "Dashboard closed")?;
                Ok(json!({"t3": self.t3_list()}))
            }
            "/wifi" if self.device => {
                let ssid = v["ssid"].as_str().unwrap_or("");
                let password = v["password"].as_str().unwrap_or("");
                if ssid.is_empty()
                    || ssid.len() > 32
                    || ssid.chars().any(char::is_control)
                    || password.chars().any(char::is_control)
                    || (!password.is_empty() && !(8..=63).contains(&password.len()))
                {
                    return Err("Check Wi-Fi name and password");
                }
                *action = Some(Action::Connect(ssid.into(), password.into()));
                Ok(json!(true))
            }
            "/updates" => Ok(json!({"available":update::check()?.map(|r| r.version.to_string())})),
            "/update" if self.device && update::SUPPORTED && v["confirm"] == true => {
                let version = v["version"].as_str().ok_or("Check for updates first")?;
                *action = Some(Action::Update(update::prepare(version)?));
                Ok(json!(true))
            }
            "/restart" if self.device && v["confirm"] == true => {
                *action = Some(Action::Restart);
                Ok(json!(true))
            }
            _ => Err("Unavailable in this session"),
        }
    }
}
