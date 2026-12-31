//! Each phone pairing owns at most one sign-in. gog holds the PKCE verifier
//! and refresh token. Only the authorization URL goes to the phone.
use super::network::secret;
use crate::sources::cli_command;
use serde_json::{json, Value};
use std::{
    io::Write,
    process::Stdio,
    time::{Duration, Instant},
};
use url::Url;

type Result<T> = std::result::Result<T, &'static str>;
const INVALID: &str = "Paste the complete return URL from this sign-in.";
const EXPIRED: &str = "Sign-in expired. Start again.";

pub(super) struct Pending {
    email: String,
    redirect: Url,
    state: String,
    gog_state: String,
    started: Instant,
}

fn run(email: &str, redirect: Option<&str>, reply: Option<&str>) -> Result<Value> {
    let mut cmd = cli_command();
    cmd.args([
        "30",
        "gog",
        "--no-input",
        "--json",
        "auth",
        "add",
        email,
        "--services",
        "gmail,calendar",
        "--readonly",
        "--force-consent",
    ]);
    if let Some(uri) = redirect {
        cmd.arg(format!("--redirect-uri={uri}"));
    }
    if reply.is_some() {
        // gog manual mode reuses the remote step's PKCE state. Supply the
        // callback on stdin so its code never appears in the process list.
        cmd.arg("--manual").stdin(Stdio::piped());
    } else {
        cmd.args(["--remote", "--step", "1"]);
    }
    let mut child = cmd
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|_| "Cannot start Google sign-in.")?;
    if let Some(reply) = reply {
        let _ = writeln!(child.stdin.take().unwrap(), "{reply}");
    }
    let out = child
        .wait_with_output()
        .map_err(|_| "Google sign-in failed.")?;
    match out.status.code() {
        Some(0) => serde_json::from_slice(&out.stdout).map_err(|_| "Invalid gog response."),
        Some(127) => Err("Install gog on PiHome to connect Google."),
        Some(124) => Err("Google timed out. Check the PiHome keyring and try again."),
        _ if reply.is_none() => {
            Err("Set up Google OAuth credentials and unlock the gog keyring on PiHome.")
        }
        _ => Err("Could not connect. Check the account and keyring, then start again."),
    }
}

fn param(url: &Url, key: &str) -> Option<String> {
    let mut values = url.query_pairs().filter(|(k, _)| k == key);
    let value = values.next()?.1;
    (!value.is_empty() && values.next().is_none()).then(|| value.into_owned())
}

const LOCAL_CALLBACK: &str = "http://127.0.0.1:8481/oauth2/callback";

pub(super) fn start(email: &str, local: bool) -> Result<(Pending, Value)> {
    let email = email.trim();
    if email.len() > 254
        || email.starts_with('-')
        || email.chars().any(|c| c.is_control() || c.is_whitespace())
        || !email
            .split_once('@')
            .is_some_and(|(user, host)| !user.is_empty() && !host.is_empty() && !host.contains('@'))
    {
        return Err("Enter your Google account email.");
    }
    let configured = std::env::var("PIHOME_GOOGLE_REDIRECT_URI")
        .ok()
        .or_else(|| local.then(|| LOCAL_CALLBACK.to_owned()));
    let data = run(email, configured.as_deref(), None)?;
    prepare(email, &data, configured.as_deref(), local)
}

fn prepare(
    email: &str,
    data: &Value,
    configured: Option<&str>,
    local: bool,
) -> Result<(Pending, Value)> {
    let invalid = "Check the Google OAuth redirect URI on PiHome.";
    let mut auth = Url::parse(data["auth_url"].as_str().ok_or(invalid)?).map_err(|_| invalid)?;
    let redirect =
        Url::parse(&param(&auth, "redirect_uri").ok_or(invalid)?).map_err(|_| invalid)?;
    let automatic = configured.is_some();
    let allowed = match configured {
        Some(uri) => {
            (redirect.scheme() == "https" || (local && uri == LOCAL_CALLBACK))
                && redirect.as_str() == uri
        }
        None => {
            redirect.scheme() == "http"
                && redirect.host_str() == Some("127.0.0.1")
                && redirect.path() == "/oauth2/callback"
        }
    };
    if !allowed
        || redirect.query().is_some()
        || redirect.fragment().is_some()
        || !redirect.username().is_empty()
        || redirect.password().is_some()
        || auth.origin().ascii_serialization() != "https://accounts.google.com"
        || param(&auth, "code_challenge_method").as_deref() != Some("S256")
        || param(&auth, "code_challenge").is_none()
    {
        return Err(invalid);
    }
    // gog may reuse a pending state across sessions. Bind the phone response
    // to this attempt, then restore gog's original state for the exchange.
    let gog_state = param(&auth, "state").ok_or(invalid)?;
    let state = secret();
    let pairs: Vec<_> = auth
        .query_pairs()
        .filter(|(k, _)| k != "state")
        .map(|(k, v)| (k.into_owned(), v.into_owned()))
        .collect();
    auth.query_pairs_mut()
        .clear()
        .extend_pairs(pairs)
        .append_pair("state", &state);
    Ok((
        Pending {
            email: email.into(),
            redirect,
            state,
            gog_state,
            started: Instant::now(),
        },
        json!({"url":auth.as_str(),"automatic":automatic}),
    ))
}

impl Pending {
    fn callback(&self, raw: &str) -> Result<Url> {
        if self.started.elapsed() >= Duration::from_secs(300) {
            return Err(EXPIRED);
        }
        let mut url = Url::parse(raw.trim()).map_err(|_| INVALID)?;
        if param(&url, "state").as_deref() != Some(self.state.as_str()) {
            return Err(INVALID);
        }
        let code = param(&url, "code");
        let denied = param(&url, "error").is_some();
        url.set_query(None);
        if url != self.redirect {
            return Err(INVALID);
        }
        if denied {
            return Err("Google sign-in cancelled.");
        }
        url.query_pairs_mut()
            .append_pair("state", &self.gog_state)
            .append_pair("code", &code.ok_or(INVALID)?);
        Ok(url)
    }
}

pub(super) fn finish(pending: &mut Option<Pending>, raw: &str) -> Result<Value> {
    let callback = pending.as_ref().ok_or(EXPIRED)?.callback(raw)?;
    let pending = pending.take().unwrap();
    let result = run(
        &pending.email,
        Some(pending.redirect.as_str()),
        Some(callback.as_str()),
    )?;
    if result["stored"] != true
        || !result["email"]
            .as_str()
            .is_some_and(|e| e.eq_ignore_ascii_case(&pending.email))
    {
        return Err("Google did not confirm the selected account. Start again.");
    }
    Ok(json!({"email":pending.email}))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn consent(uri: &str) -> Value {
        let mut url = Url::parse("https://accounts.google.com/o/oauth2/auth").unwrap();
        url.query_pairs_mut()
            .append_pair("redirect_uri", uri)
            .append_pair("state", "cached")
            .append_pair("code_challenge_method", "S256")
            .append_pair("code_challenge", "challenge");
        json!({"auth_url":url.as_str()})
    }

    #[test]
    fn callbacks_are_bound_to_redirect_and_current_pairing() {
        let uri = "http://127.0.0.1:1234/oauth2/callback";
        let (mut pending, response) =
            prepare("me@example.com", &consent(uri), None, false).unwrap();
        assert_eq!(response["automatic"], false);
        let state = param(
            &Url::parse(response["url"].as_str().unwrap()).unwrap(),
            "state",
        )
        .unwrap();
        assert_ne!(state, "cached");
        let raw = format!("{uri}?code=a%2Bb&state={state}&scope=email");
        let exchanged = pending.callback(&raw).unwrap();
        assert_eq!(param(&exchanged, "code").unwrap(), "a+b");
        assert_eq!(param(&exchanged, "state").unwrap(), "cached");
        assert!(param(&exchanged, "scope").is_none());
        for invalid in [
            raw.replace("1234", "4321"),
            raw.replace(&state, "cached"),
            format!("{raw}&code=b"),
            format!("{raw}&state={state}"),
            format!("{uri}?state={state}&error=access_denied"),
        ] {
            assert!(pending.callback(&invalid).is_err());
        }
        pending.started -= Duration::from_secs(301);
        assert_eq!(pending.callback(&raw).unwrap_err(), EXPIRED);
        assert_eq!(finish(&mut None, &raw).unwrap_err(), EXPIRED);
    }

    #[test]
    fn automatic_return_requires_trusted_callback_and_google() {
        let uri = "https://example.com/return";
        let mut data = consent(uri);
        assert!(prepare("a@b", &data, None, false).is_err());
        assert!(prepare("a@b", &data, Some("https://example.com/other"), false).is_err());
        assert_eq!(
            prepare("a@b", &data, Some(uri), false).unwrap().1["automatic"],
            true
        );
        data["auth_url"] = json!(data["auth_url"]
            .as_str()
            .unwrap()
            .replace("accounts.google.com", "example.com"));
        assert!(prepare("a@b", &data, Some(uri), false).is_err());
        assert!(prepare("a@b", &consent(LOCAL_CALLBACK), Some(LOCAL_CALLBACK), false).is_err());
        assert!(prepare("a@b", &consent(LOCAL_CALLBACK), Some(LOCAL_CALLBACK), true).is_ok());
        assert!(start("--client=bad@example.com", false).is_err());
    }
}
