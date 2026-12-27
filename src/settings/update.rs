use semver::Version;
use serde_json::Value;
use std::{
    env, fs,
    io::{self, Write},
    os::unix::{fs::PermissionsExt, process::CommandExt},
    path::PathBuf,
    process::Command,
};
use tempfile::TempDir;

type Result<T> = std::result::Result<T, &'static str>;
const RELEASES: &str = "https://api.github.com/repos/devalexwhite/pihome/releases";
const ASSET: &str = "pihome-linux-aarch64";
pub const VERSION: &str = env!("CARGO_PKG_VERSION");
pub const SUPPORTED: bool = cfg!(all(
    target_os = "linux",
    target_arch = "aarch64",
    target_env = "gnu"
));

pub struct Release {
    pub version: Version,
    digest: String,
}

pub fn check() -> Result<Option<Release>> {
    let bytes =
        crate::sources::get(RELEASES, None).map_err(|_| "Could not reach GitHub. Try again.")?;
    let releases: Vec<Value> =
        serde_json::from_slice(&bytes).map_err(|_| "Invalid GitHub response")?;
    latest(&releases, &Version::parse(VERSION).unwrap())
}

fn latest(releases: &[Value], current: &Version) -> Result<Option<Release>> {
    let newest = releases
        .iter()
        .filter_map(|r| {
            if r["draft"] != false || r["prerelease"] != false {
                return None;
            }
            let v = Version::parse(r["tag_name"].as_str()?.strip_prefix('v')?).ok()?;
            (v.pre.is_empty() && v.build.is_empty() && &v > current).then_some((v, r))
        })
        .max_by(|a, b| a.0.cmp(&b.0));
    let Some((version, release)) = newest else {
        return Ok(None);
    };
    let digest = release["assets"]
        .as_array()
        .and_then(|assets| assets.iter().find(|asset| asset["name"] == ASSET))
        .and_then(|asset| asset["digest"].as_str())
        .and_then(|s| s.strip_prefix("sha256:"))
        .filter(|s| s.len() == 64 && s.bytes().all(|c| c.is_ascii_hexdigit()))
        .ok_or("Missing Pi build or checksum")?;
    Ok(Some(Release {
        version,
        digest: digest.into(),
    }))
}

pub struct Update {
    dir: TempDir,
    exe: PathBuf,
}

pub fn prepare(requested: &str) -> Result<Update> {
    let release = check()?
        .filter(|r| r.version.to_string() == requested)
        .ok_or("Release changed. Check again.")?;
    download(release)
}

pub fn download(release: Release) -> Result<Update> {
    let exe = env::current_exe().map_err(|_| "Cannot locate PiHome")?;
    let url = format!(
        "https://github.com/devalexwhite/pihome/releases/download/v{}/{ASSET}",
        release.version
    );
    let output = Command::new("curl")
        .args([
            "-q",
            "-fsL",
            "--proto",
            "=https",
            "--max-redirs",
            "4",
            "--max-time",
            "120",
            "--max-filesize",
            "67108864",
            &url,
        ])
        .output()
        .map_err(|_| "Install curl")?;
    if !output.status.success() {
        return Err("Download failed. Try again.");
    }
    stage(exe, release, &output.stdout)
}

fn stage(exe: PathBuf, release: Release, bytes: &[u8]) -> Result<Update> {
    let digest: String = openssl::sha::sha256(bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
    if digest != release.digest {
        return Err("Checksum mismatch. Update stopped.");
    }
    let dir = tempfile::tempdir_in(exe.parent().unwrap())
        .map_err(|_| "PiHome needs a writable folder")?;
    let path = dir.path().join("new");
    let write = || -> io::Result<()> {
        let mut file = fs::File::create(&path)?;
        file.write_all(bytes)?;
        file.set_permissions(fs::Permissions::from_mode(0o755))?;
        file.sync_all()
    };
    write().map_err(|_| "Could not save update")?;
    let valid = Command::new(&path)
        .arg("--version")
        .output()
        .is_ok_and(|o| {
            o.status.success() && o.stdout == format!("{}\n", release.version).as_bytes()
        });
    if !valid {
        return Err("Build cannot run on this Pi");
    }
    Ok(Update { dir, exe })
}

impl Update {
    pub fn restart(self) -> Result<()> {
        let mut command = Command::new(&self.exe);
        self.replace(command.args(env::args_os().skip(1)))
    }

    fn replace(self, command: &mut Command) -> Result<()> {
        let backup = self.dir.path().join("old");
        let old = self.exe.with_file_name(".pihome.previous");
        // Preserve the running inode until exec succeeds, without a gap at the launch path.
        fs::hard_link(&self.exe, &backup)
            .and_then(|_| fs::rename(&backup, &old))
            .map_err(|_| "Cannot back up PiHome")?;
        fs::rename(self.dir.path().join("new"), &self.exe).map_err(|_| "Cannot replace PiHome")?;
        // exec replaces this process without running destructors.
        let _ = self.dir.close();
        let error = command.exec();
        eprintln!("PiHome restart failed: {error}");
        fs::rename(&old, &self.exe).map_err(|_| "Could not restore PiHome")?;
        Err("Restart failed · Update undone")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn selects_newest_stable_pi_release_and_rejects_missing_digest() {
        let stable = |tag| {
            json!({"tag_name":tag,"draft":false,"prerelease":false,
            "assets":[{"name":ASSET,"digest":format!("sha256:{}", "a".repeat(64))}]})
        };
        let current = Version::new(0, 9, 0);
        let mut draft = stable("v2.0.0");
        draft["draft"] = json!(true);
        let mut preview = stable("v1.0.0");
        preview["prerelease"] = json!(true);
        let mut releases = [
            draft,
            preview,
            stable("v1.0.0-beta.1"),
            stable("v0.9.0"),
            stable("v0.8.1"),
            stable("bad"),
        ];
        assert!(latest(&releases, &current).unwrap().is_none());
        releases[0] = stable("v0.10.0");
        assert_eq!(
            latest(&releases, &current).unwrap().unwrap().version,
            Version::new(0, 10, 0)
        );
        releases[0]["assets"][0]["digest"] = Value::Null;
        assert!(latest(&releases, &current).is_err());
    }

    const BUILD: &[u8] =
        b"#!/bin/sh\nif [ \"$1\" = --version ]; then echo 1.0.0; else exit 42; fi\n";
    fn fixture() -> Release {
        Release {
            version: Version::new(1, 0, 0),
            digest: openssl::sha::sha256(BUILD)
                .iter()
                .map(|b| format!("{b:02x}"))
                .collect(),
        }
    }

    #[test]
    fn rejects_corruption_and_incompatibility_and_rolls_back_failed_exec() {
        let dir = tempfile::tempdir().unwrap();
        let exe = dir.path().join("pihome");
        fs::write(&exe, "original").unwrap();
        assert!(stage(exe.clone(), fixture(), b"corrupted").is_err());
        let mut wrong = fixture();
        wrong.version = Version::new(2, 0, 0);
        assert!(stage(exe.clone(), wrong, BUILD).is_err());
        let update = stage(exe.clone(), fixture(), BUILD).unwrap();
        assert_eq!(
            update.replace(&mut Command::new(dir.path().join("missing"))),
            Err("Restart failed · Update undone")
        );
        assert_eq!(fs::read(&exe).unwrap(), b"original");
    }

    #[test]
    fn restarts_into_verified_binary() {
        // Run exec in a disposable test process so the parent can inspect the installation.
        if env::var_os("PIHOME_TEST_RESTART").is_some() {
            let path = env::current_dir().unwrap().join("pihome");
            fs::File::create_new(&path)
                .unwrap()
                .write_all(b"original")
                .unwrap();
            stage(path, fixture(), BUILD).unwrap().restart().unwrap();
            unreachable!();
        }
        let dir = tempfile::tempdir().unwrap();
        let exe = dir.path().join("pihome");
        let status = Command::new(env::current_exe().unwrap())
            .args([
                "--exact",
                "settings::update::tests::restarts_into_verified_binary",
            ])
            .current_dir(dir.path())
            .env("PIHOME_TEST_RESTART", "1")
            .status()
            .unwrap();
        assert_eq!(status.code(), Some(42));
        assert_eq!(fs::read(exe).unwrap(), BUILD);
        assert_eq!(
            fs::read(dir.path().join(".pihome.previous")).unwrap(),
            b"original"
        );
    }
}
