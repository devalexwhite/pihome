mod automatic;
mod network;
mod server;
mod update;
use crate::dashboard::{timeline::Source, widgets::Layout, Dashboard, HEIGHT, WIDTH};
use serde::{Deserialize, Serialize};
use std::{
    fs,
    io::{self, Write},
    os::unix::fs::OpenOptionsExt,
    path::{Path, PathBuf},
    sync::{
        mpsc::{self, Receiver, Sender},
        Arc, Mutex,
    },
    thread,
};
use sunrise::Coordinates;

#[derive(Clone, Serialize, Deserialize, PartialEq)]
pub struct Weather {
    pub location: String,
    pub latitude: f64,
    pub longitude: f64,
    pub refresh: u64,
    pub units: String,
}

impl Default for Weather {
    fn default() -> Self {
        let loc = crate::weather::HILLIARD;
        Self {
            location: "Hilliard, Ohio".into(),
            latitude: loc.lat(),
            longitude: loc.lon(),
            refresh: 15,
            units: "F".into(),
        }
    }
}

#[derive(Clone, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(default)]
pub struct T3Endpoint {
    pub url: String,
    pub label: String,
    pub token: String,
}

#[derive(Clone, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Config {
    pub automatic_updates: bool,
    pub weather: Weather,
    pub rss: Vec<String>,
    pub email: bool,
    pub calendar: bool,
    pub hey_token: String,
    pub t3_endpoints: Vec<T3Endpoint>,
    #[serde(default, skip_serializing_if = "Layout::is_empty")]
    pub widgets: Layout,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            automatic_updates: true,
            weather: Weather::default(),
            rss: Vec::new(),
            email: false,
            calendar: false,
            hey_token: String::new(),
            t3_endpoints: Vec::new(),
            widgets: Layout::new(),
        }
    }
}

pub fn valid_mcp_url(link: &str) -> bool {
    url::Url::parse(link).is_ok_and(|u| {
        let allowed = u.scheme() == "https"
            || (u.scheme() == "http"
                && matches!(u.host_str(), Some("localhost" | "127.0.0.1" | "[::1]")));
        allowed
            && u.host().is_some()
            && u.username().is_empty()
            && u.password().is_none()
            && u.query().is_none()
            && u.fragment().is_none()
    })
}

impl Config {
    fn load(path: &Path) -> io::Result<Self> {
        let raw = match fs::read(path) {
            Ok(raw) => raw,
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Self::default()),
            Err(e) => return Err(e),
        };
        let saved: serde_json::Value = serde_json::from_slice(&raw)?;
        let legacy = saved.get("x_token").is_some() || saved.get("x").is_some();
        let config: Self = serde_json::from_value(saved)?;
        config.validate().map_err(io::Error::other)?;
        if legacy {
            config.save(path)?;
        }
        Ok(config)
    }

    fn validate(&self) -> Result<(), &'static str> {
        let w = &self.weather;
        if w.location.trim().is_empty()
            || w.location.len() > 100
            || w.location.chars().any(char::is_control)
            || Coordinates::new(w.latitude, w.longitude).is_none()
            || !matches!(w.refresh, 5 | 15 | 30 | 60)
            || !matches!(w.units.as_str(), "C" | "F")
        {
            return Err("Check the location, interval and units.");
        }
        if self.rss.len() > 8
            || self.rss.iter().any(|link| {
                url::Url::parse(link).map_or(true, |u| {
                    u.scheme() != "https"
                        || u.host().is_none()
                        || !u.username().is_empty()
                        || u.password().is_some()
                })
            })
        {
            return Err("Enter up to eight HTTPS feeds.");
        }
        if !self.hey_token.bytes().all(|b| b.is_ascii_graphic()) {
            return Err("Check the access token.");
        }
        if self.t3_endpoints.len() > 8
            || self.t3_endpoints.iter().any(|e| {
                !valid_mcp_url(&e.url)
                    || e.label.len() > 80
                    || e.label.chars().any(char::is_control)
                    || !e.token.bytes().all(|b| b.is_ascii_graphic())
            })
        {
            return Err("Check the T3 MCP settings.");
        }
        if self
            .widgets
            .values()
            .any(|p| !(0..=WIDTH as i32).contains(&p.x) || !(0..=HEIGHT as i32).contains(&p.y))
        {
            return Err("Check the widget positions.");
        }
        Ok(())
    }

    fn save(&self, path: &Path) -> io::Result<()> {
        self.validate().map_err(io::Error::other)?;
        fs::create_dir_all(path.parent().unwrap())?;
        let temp = path.with_extension(format!("{}.tmp", network::secret()));
        let mut file = fs::OpenOptions::new()
            .create_new(true)
            .write(true)
            .mode(0o600)
            .open(&temp)?;
        let result = (|| {
            file.write_all(&serde_json::to_vec_pretty(self)?)?;
            file.sync_all()?;
            fs::rename(&temp, path)
        })();
        if result.is_err() {
            let _ = fs::remove_file(temp);
        }
        result
    }

    pub fn changed(&self, old: &Self, source: Source) -> bool {
        match source {
            Source::Weather => self.weather != old.weather,
            Source::Email => self.email != old.email || self.hey_token != old.hey_token,
            Source::Calendar => self.calendar != old.calendar || self.hey_token != old.hey_token,
            Source::Rss => self.rss != old.rss,
        }
    }
}

pub type Status = Arc<Mutex<std::collections::BTreeMap<&'static str, String>>>;
enum Screen {
    Ready {
        link: String,
        wifi: Option<String>,
        note: String,
    },
    Message(&'static str),
}
struct Session {
    _cancel: Sender<()>,
    screen: Receiver<Screen>,
}

pub struct Host {
    path: PathBuf,
    device: bool,
    session: Option<Session>,
    changes: Receiver<Config>,
    send: Sender<Config>,
    config: Config,
    status: Status,
    sources: crate::sources::Sources,
    automatic: automatic::Schedule,
    network_lock: Arc<Mutex<()>>,
}

impl Host {
    pub fn start(preview: bool) -> io::Result<Self> {
        let dir = std::env::var_os("XDG_CONFIG_HOME")
            .map(PathBuf::from)
            .or_else(|| std::env::var_os("HOME").map(|p| PathBuf::from(p).join(".config")))
            .ok_or(io::Error::other("No config directory"))?;
        let device = !preview
            && fs::read_to_string("/proc/device-tree/model")
                .is_ok_and(|m| m.contains("Raspberry Pi"));
        let path = dir.join("pihome").join(if device {
            "settings.json"
        } else {
            "simulator.json"
        });
        let config = Config::load(&path)?;
        let (send, changes) = mpsc::channel();
        let status = Status::default();
        let sources = crate::sources::Sources::new(&config, status.clone());
        Ok(Self {
            path,
            device,
            session: None,
            changes,
            send,
            config,
            status,
            sources,
            automatic: Default::default(),
            network_lock: Default::default(),
        })
    }

    pub fn t3_endpoints(&self) -> &[T3Endpoint] {
        &self.config.t3_endpoints
    }

    pub fn apply_layout(&self, d: &mut Dashboard) {
        d.set_layout(self.config.widgets.clone());
    }

    pub fn save_layout(&mut self, d: &mut Dashboard) {
        if let Some(widgets) = d.take_layout_change() {
            self.config.widgets = widgets;
            if let Err(error) = self.config.save(&self.path) {
                eprintln!("Widget layout save failed: {error}");
            }
        }
    }

    pub fn update(&mut self, d: &mut Dashboard, elapsed: std::time::Duration) {
        self.save_layout(d);
        for mut next in self.changes.try_iter() {
            let layout_changed = next.widgets != self.config.widgets;
            next.widgets = self.config.widgets.clone();
            if layout_changed {
                let _ = next.save(&self.path);
            }
            self.sources.change(&self.config, &next, d);
            self.config = next;
        }
        let w = &self.config.weather;
        d.location = Coordinates::new(w.latitude, w.longitude).unwrap();
        let weather = self.sources.poll(d, &self.config, elapsed);
        d.update(elapsed, weather);
    }

    pub fn poll_updates(
        &mut self,
        now: chrono::NaiveDateTime,
        elapsed: std::time::Duration,
        busy: bool,
    ) {
        if self.device && update::SUPPORTED {
            self.automatic.poll(
                now,
                elapsed,
                self.config.automatic_updates,
                busy || self.network_lock.try_lock().is_err(),
            );
        }
    }

    pub fn sync_session(&mut self, d: &mut Dashboard) {
        if !d.settings_open() {
            self.session = None;
            return;
        }
        let session = self.session.get_or_insert_with(|| {
            d.settings = Default::default();
            let (cancel, stop) = mpsc::channel();
            let (display, screen) = mpsc::channel();
            let server = server::Service {
                path: self.path.clone(),
                config: self.config.clone(),
                device: self.device,
                send: self.send.clone(),
                status: self.status.clone(),
                oauth: None,
            };
            let lock = self.network_lock.clone();
            thread::spawn(move || {
                let _guard = lock.lock().unwrap();
                if let Err(msg) = server.run(&stop, &display) {
                    let _ = display.send(Screen::Message(msg));
                }
            });
            Session {
                _cancel: cancel,
                screen,
            }
        });
        for screen in session.screen.try_iter() {
            match screen {
                Screen::Ready { link, wifi, note } => {
                    d.settings.show(Some(&link), wifi.as_deref(), note)
                }
                Screen::Message(msg) => d.settings.show(None, None, msg.into()),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    #[test]
    fn loading_old_settings_removes_retired_credentials() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.json");
        fs::write(&path, br#"{"x":"old","x_token":"secret","email":true,"hey_token":"keep","automatic_updates":false}"#).unwrap();
        let config = Config::load(&path).unwrap();
        assert!(config.email && !config.automatic_updates);
        assert_eq!(config.hey_token, "keep");
        let saved: serde_json::Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
        assert!(saved.get("x").is_none() && saved.get("x_token").is_none());
        assert!(Config::load(&path).unwrap() == config);
    }

    #[test]
    fn automatic_updates_default_on_and_remember_opt_out() {
        assert!(Config::default().automatic_updates);
        let mut legacy: Config = serde_json::from_str(r#"{"email":true}"#).unwrap();
        assert!(legacy.automatic_updates);
        legacy.automatic_updates = false;
        let saved: Config = serde_json::from_slice(&serde_json::to_vec(&legacy).unwrap()).unwrap();
        assert!(!saved.automatic_updates);
        assert!(saved.email);
    }

    #[test]
    fn saves_are_private_and_validation_keeps_last_good_settings() {
        let path = std::env::temp_dir()
            .join(network::secret())
            .join("settings.json");
        let mut c = Config::default();
        c.weather.units = "C".into();
        c.save(&path).unwrap();
        assert_eq!(
            fs::metadata(&path).unwrap().permissions().mode() & 0o777,
            0o600
        );
        c.weather.refresh = 0;
        assert!(c.save(&path).is_err());
        let saved: Config = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
        assert_eq!(saved.weather.units, "C");
        assert_eq!(saved.weather.refresh, 15);
        fs::remove_file(&path).unwrap();
        fs::remove_dir(path.parent().unwrap()).unwrap();
    }

    #[test]
    fn inputs_are_bounded_and_only_relevant_workers_refresh() {
        let mut config = Config::default();
        let old = config.clone();
        config.weather.latitude = 92.;
        assert!(config.validate().is_err());
        config.weather = Weather::default();
        config.rss.push("file:///etc/passwd".into());
        assert!(config.validate().is_err());
        config.rss.clear();
        config.hey_token = "a\nb".into();
        assert!(config.validate().is_err());
        config.hey_token = "example".into();
        assert!(config.changed(&old, Source::Email) && config.changed(&old, Source::Calendar));
        assert!(!config.changed(&old, Source::Weather));
    }

    #[test]
    fn widget_layout_persists_and_validates_bounds() {
        use crate::dashboard::widgets::{Point, Widget};
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("simulator.json");
        let mut c = Config::default();
        c.widgets.insert(Widget::Clock, Point { x: 240, y: 80 });
        c.widgets
            .insert(Widget::TomatoTimer, Point { x: 16, y: 200 });
        c.save(&path).unwrap();
        let loaded = Config::load(&path).unwrap();
        assert_eq!(loaded.widgets, c.widgets);

        c.widgets.insert(Widget::Clock, Point { x: 999, y: 80 });
        assert!(c.validate().is_err());
    }
}
