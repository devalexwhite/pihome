use std::{
    io::Write,
    net::Ipv4Addr,
    process::{Command, Stdio},
};

pub fn secret() -> String {
    let mut bytes = [0u8; 16];
    getrandom::fill(&mut bytes).expect("OS random source");
    format!("{:032x}", u128::from_be_bytes(bytes))
}

fn nm(args: &[&str]) -> Option<String> {
    let out = Command::new("nmcli")
        .env("LC_ALL", "C")
        .args(["-w", "20"])
        .args(args)
        .output()
        .ok()?;
    out.status
        .success()
        .then(|| String::from_utf8_lossy(&out.stdout).trim().to_string())
}

struct Temporary(String);
impl Drop for Temporary {
    fn drop(&mut self) {
        if !self.0.is_empty() {
            let _ = nm(&["connection", "delete", "id", &self.0]);
        }
    }
}

fn profile(interface: &str, ssid: &str, password: &str, hotspot: bool) -> Option<Temporary> {
    let name = format!("PiHome-{}", secret());
    let mut args = vec![
        "connection",
        "add",
        "save",
        "no",
        "type",
        "wifi",
        "ifname",
        interface,
        "con-name",
        &name,
        "autoconnect",
        "no",
        "ssid",
        ssid,
    ];
    if hotspot {
        args.extend([
            "mode",
            "ap",
            "ipv4.method",
            "shared",
            "ipv6.method",
            "disabled",
        ]);
    }
    if !password.is_empty() {
        args.extend(["wifi-sec.key-mgmt", "wpa-psk"]);
    }
    nm(&args)?;
    let profile = Temporary(name);
    // Keep the PSK out of process arguments and PiHome's settings file.
    let mut child = Command::new("nmcli")
        .args([
            "-w",
            "30",
            "connection",
            "up",
            "id",
            &profile.0,
            "passwd-file",
            "/dev/stdin",
        ])
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    if !password.is_empty() {
        let _ = writeln!(
            child.stdin.take()?,
            "802-11-wireless-security.psk:{password}"
        );
    }
    child.wait().ok()?.success().then_some(profile)
}

pub struct Network {
    pub ip: Ipv4Addr,
    pub wifi: Option<String>,
    pub ssid: String,
    interface: String,
    hotspot: Option<Temporary>,
}

impl Network {
    pub fn open(device: bool) -> Result<Self, &'static str> {
        let devices = nm(&["-t", "-f", "DEVICE,TYPE,STATE", "device"]).unwrap_or_default();
        let mut radios = devices
            .lines()
            .filter_map(|line| {
                let mut it = line.split(':');
                let name = it.next()?;
                (it.next()? == "wifi").then_some((name, it.next()?))
            })
            .collect::<Vec<_>>();
        radios.sort_by_key(|(_, state)| *state != "connected");
        let (iface, state) = radios.first().copied().unwrap_or(("", ""));
        let mut hotspot = None;
        let mut wifi = None;
        if device && state != "connected" {
            if iface.is_empty() {
                return Err("No NetworkManager Wi-Fi adapter");
            }
            nm(&["radio", "wifi", "on"]).ok_or("Cannot enable Wi-Fi")?;
            let password = secret()[..16].to_string();
            hotspot = Some(
                profile(iface, "PiHome Setup", &password, true)
                    .ok_or("Cannot start Wi-Fi hotspot")?,
            );
            wifi = Some(format!("WIFI:T:WPA;S:PiHome Setup;P:{password};;"));
        }
        let address = nm(&["-g", "IP4.ADDRESS", "device", "show", iface])
            .and_then(|s| s.split('/').next()?.parse().ok());
        let ip = if device {
            address.ok_or("No Wi-Fi address yet")?
        } else if std::env::var_os("PIHOME_LOCAL_SETTINGS").is_some() {
            Ipv4Addr::LOCALHOST
        } else {
            address.unwrap_or(Ipv4Addr::LOCALHOST)
        };
        let ssid = if !device {
            "Simulator".into()
        } else if hotspot.is_some() {
            "PiHome Setup".into()
        } else {
            nm(&[
                "-t",
                "-e",
                "no",
                "-f",
                "ACTIVE,SSID",
                "device",
                "wifi",
                "list",
                "ifname",
                iface,
                "--rescan",
                "no",
            ])
            .and_then(|s| {
                s.lines()
                    .find_map(|l| l.strip_prefix("yes:").map(String::from))
            })
            .unwrap_or_else(|| "Wi-Fi".into())
        };
        Ok(Self {
            ip,
            wifi,
            ssid,
            interface: iface.into(),
            hotspot,
        })
    }

    pub fn connect(mut self, ssid: &str, password: &str) -> bool {
        drop(self.hotspot.take());
        let Some(mut station) = profile(&self.interface, ssid, password, false) else {
            return false;
        };
        // A non-temporary modify saves the successfully activated profile in NetworkManager.
        if nm(&[
            "connection",
            "modify",
            "id",
            &station.0,
            "connection.id",
            ssid,
            "connection.autoconnect",
            "yes",
        ])
        .is_none()
        {
            return false;
        }
        station.0.clear();
        true
    }
}
