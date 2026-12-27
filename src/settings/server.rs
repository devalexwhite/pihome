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
            let token = secret();
            let link = format!("{scheme}://{ip}:8481/#{token}");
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
                if let Some(action) = self.handle(req, &token, &network) {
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

    fn handle(&mut self, mut req: Request, token: &str, network: &Network) -> Option<Action> {
        if req.method() == &Method::Get {
            match req.url() {
                "/" => respond(
                    req,
                    200,
                    "text/html; charset=utf-8",
                    include_str!("mobile.html"),
                ),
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
        let mut action = None;
        let result = body(&mut req).and_then(|v| self.api(req.url(), v, network, &mut action));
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
        action: &mut Option<Action>,
    ) -> Result<Value, &'static str> {
        match path {
            "/status" => Ok(json!(*self.status.lock().unwrap())),
            "/load" => Ok(json!({
                "weather":self.config.weather,
                "email":self.config.email,
                "calendar":self.config.calendar,
                "x":self.config.x,
                "rss":self.config.rss,
                "hasX":!self.config.x_token.is_empty(),
                "hasHey":!self.config.hey_token.is_empty(),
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
                let automatic = v.get("automatic_updates").is_some();
                let mut next: Config = serde_json::from_value(v).map_err(|_| "Invalid settings")?;
                if !automatic {
                    next.automatic_updates = self.config.automatic_updates;
                }
                if next.x_token.is_empty() && !next.x.is_empty() {
                    next.x_token = self.config.x_token.clone();
                }
                if next.x.is_empty() {
                    next.x_token.clear()
                }
                if forget {
                    next.hey_token.clear()
                } else if next.hey_token.is_empty() {
                    next.hey_token = self.config.hey_token.clone()
                }
                next.validate()?;
                next.save(&self.path).map_err(|_| "Cannot save settings")?;
                self.config = next;
                self.send
                    .send(self.config.clone())
                    .map_err(|_| "Dashboard closed")?;
                Ok(
                    json!({"hasX":!self.config.x_token.is_empty(),"hasHey":!self.config.hey_token.is_empty()}),
                )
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
