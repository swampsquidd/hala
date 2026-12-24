//! `config\hala.config.json`: strict JSON, validation, and `null` falling back to the launch profile.

use std::net::Ipv4Addr;
use std::path::Path;

use anyhow::{Context, Result, bail};
use serde_json::{Map, Value};

use crate::{FIREFOX_USER_AGENT, page, util};

const KEYS: [&str; 17] = [
    "profile",
    "ephemeral",
    "experimentalFeatures",
    "firefoxUA",
    "userAgent",
    "layoutThreads",
    "zealousGc",
    "adShield",
    "hidePopups",
    "darkMode",
    "borderless",
    "windowSize",
    "proxyUri",
    "proxyPrefKey",
    "devtools",
    "useUserscripts",
    "startPage",
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Profile {
    Compat,
    Lean,
}

impl Profile {
    fn parse(name: &str) -> Result<Self> {
        match name.to_lowercase().as_str() {
            "compat" => Ok(Self::Compat),
            "lean" => Ok(Self::Lean),
            _ => bail!("profile must be \"compat\" or \"lean\"."),
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Compat => "compat",
            Self::Lean => "lean",
        }
    }
}

/// Validated settings with the profile already applied.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Settings {
    pub profile: Profile,
    pub ephemeral: bool,
    pub experimental_features: bool,
    pub user_agent: Option<String>,
    pub layout_threads: Option<u64>,
    pub zealous_gc: bool,
    pub ad_shield: bool,
    pub hide_popups: bool,
    pub dark_mode: bool,
    pub borderless: bool,
    pub window_size: Option<String>,
    /// Preference key and proxy address.
    pub proxy: Option<(String, String)>,
    pub devtools: Option<String>,
    pub use_userscripts: bool,
    pub start_page: String,
    pub warnings: Vec<String>,
}

pub fn parse_object(text: &str, name: &str) -> Result<Map<String, Value>> {
    if text.trim().is_empty() {
        bail!("{name} is empty.");
    }
    match serde_json::from_str(text) {
        Ok(Value::Object(map)) => Ok(map),
        Ok(_) => bail!("{name} must contain a JSON object."),
        Err(error) => bail!("{name} is not strict JSON (no comments or trailing commas): {error}"),
    }
}

pub fn read_object(path: &Path) -> Result<Map<String, Value>> {
    let name = util::name(path);
    if !path.is_file() {
        bail!("{name} is missing.");
    }
    parse_object(&util::read_text(path)?, &name)
}

/// `null` and a missing key both mean "not set".
struct Reader<'a>(&'a Map<String, Value>);

impl Reader<'_> {
    fn get(&self, key: &str) -> Option<&Value> {
        self.0.get(key).filter(|value| !value.is_null())
    }

    fn flag(&self, key: &str, default: bool) -> Result<bool> {
        self.get(key).map_or(Ok(default), |value| {
            value.as_bool().with_context(|| format!("config '{key}' must be true or false."))
        })
    }

    /// Trimmed text; `None` when unset or blank.
    fn text(&self, key: &str) -> Result<Option<String>> {
        let Some(value) = self.get(key) else {
            return Ok(None);
        };
        let text = value.as_str().with_context(|| format!("config '{key}' must be a string."))?;
        if text.contains(|c: char| c.is_ascii_control()) {
            bail!("config '{key}' contains control characters.");
        }
        Ok(Some(text.trim().to_owned()).filter(|text| !text.is_empty()))
    }
}

fn window_size(size: &str) -> Result<()> {
    let side = |text: &str| -> Option<u32> {
        let valid = (3..=5).contains(&text.len()) && text.bytes().all(|b| b.is_ascii_digit());
        valid.then(|| text.parse().ok()).flatten()
    };
    let Some((Some(width), Some(height))) = size.split_once('x').map(|(w, h)| (side(w), side(h))) else {
        bail!("config 'windowSize' must look like 1280x720.");
    };
    if !(200..=16384).contains(&width) || !(150..=16384).contains(&height) {
        bail!("config 'windowSize' is out of range (200-16384 x 150-16384).");
    }
    Ok(())
}

fn devtools(value: &Value, warnings: &mut Vec<String>) -> Result<Option<String>> {
    let address = match value {
        Value::Bool(false) => return Ok(None),
        Value::String(text) => text.trim().to_owned(),
        Value::Number(number) => number.to_string(),
        _ => bail!("config 'devtools' must be a port or IPv4:port."),
    };
    if address.is_empty() {
        return Ok(None);
    }
    let (host, port) = match address.split_once(':') {
        Some((host, port)) => (Some(host), port),
        None => (None, address.as_str()),
    };
    if port.is_empty() || !port.bytes().all(|b| b.is_ascii_digit()) {
        bail!("config 'devtools' must be a port or IPv4:port.");
    }
    if !port.parse::<u16>().is_ok_and(|port| port > 0) {
        bail!("config 'devtools' port must be 1-65535.");
    }
    if let Some(host) = host {
        let ip: Ipv4Addr = host.parse().ok().context("config 'devtools' has an invalid IPv4 address.")?;
        if !ip.is_loopback() {
            warnings
                .push("devtools will listen beyond this computer. Use 127.0.0.1 unless you need remote access.".into());
        }
    }
    Ok(Some(address))
}

fn proxy(read: &Reader, warnings: &mut Vec<String>) -> Result<Option<(String, String)>> {
    let uri = read.text("proxyUri")?;
    let key = read.text("proxyPrefKey")?;
    if let Some(uri) = &uri {
        let user = page::check_web_address(uri)
            .context("config 'proxyUri' must be an absolute http:// or https:// address.")?;
        if user {
            bail!(
                "config 'proxyUri' must not contain a user name or password: other programs can read the command line."
            );
        }
    }
    if let Some(key) = &key
        && !key.bytes().all(|b| b.is_ascii_alphanumeric() || b"_.-".contains(&b))
    {
        bail!("config 'proxyPrefKey' contains invalid characters.");
    }
    match (key, uri) {
        (Some(key), Some(uri)) => {
            warnings.push("Servo 0.9.0 proxy preference keys are unverified. Confirm that traffic really uses the proxy before relying on it.".into());
            Ok(Some((key, uri)))
        }
        (None, None) => Ok(None),
        _ => {
            warnings.push("Proxy NOT applied: set both proxyUri and proxyPrefKey.".into());
            Ok(None)
        }
    }
}

impl Settings {
    /// `profile` from the command line wins over the one in the file.
    pub fn resolve(config: &Map<String, Value>, profile: Option<&str>) -> Result<Self> {
        let read = Reader(config);
        let mut warnings: Vec<String> = config
            .keys()
            .filter(|key| !KEYS.contains(&key.as_str()))
            .map(|key| format!("Unknown config key ignored: {key}"))
            .collect();

        let in_file = read.text("profile")?;
        let profile = Profile::parse(profile.or(in_file.as_deref()).unwrap_or("compat"))?;
        let lean = profile == Profile::Lean;

        let mut user_agent = read.text("userAgent")?;
        if user_agent.is_none() && read.flag("firefoxUA", true)? {
            user_agent = Some(FIREFOX_USER_AGENT.into());
        }
        if user_agent.as_deref().is_some_and(|agent| agent.starts_with('-')) {
            bail!("config 'userAgent' must not start with '-'.");
        }

        let layout_threads = match read.get("layoutThreads") {
            Some(value) => Some(
                value
                    .as_u64()
                    .filter(|threads| (1..=64).contains(threads))
                    .context("config 'layoutThreads' must be a whole number from 1 to 64, or null.")?,
            ),
            None => lean.then_some(1),
        };

        let size = read.text("windowSize")?;
        size.as_deref().map(window_size).transpose()?;
        let proxy = proxy(&read, &mut warnings)?;
        let devtools = match read.get("devtools") {
            Some(value) => devtools(value, &mut warnings)?,
            None => None,
        };

        Ok(Self {
            profile,
            ephemeral: read.flag("ephemeral", true)?,
            experimental_features: read.flag("experimentalFeatures", !lean)?,
            user_agent,
            layout_threads,
            zealous_gc: read.flag("zealousGc", lean)?,
            ad_shield: read.flag("adShield", true)?,
            hide_popups: read.flag("hidePopups", true)?,
            dark_mode: read.flag("darkMode", false)?,
            borderless: read.flag("borderless", false)?,
            window_size: size,
            proxy,
            devtools,
            use_userscripts: read.flag("useUserscripts", false)?,
            start_page: read.text("startPage")?.unwrap_or_else(|| "assets/newtab.html".into()),
            warnings,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn resolve(json: &str, profile: Option<&str>) -> Result<Settings> {
        Settings::resolve(&parse_object(json, "test.json")?, profile)
    }

    fn message(json: &str) -> String {
        format!("{:#}", resolve(json, None).unwrap_err())
    }

    #[test]
    fn rejects_anything_but_a_strict_json_object() {
        for bad in [
            "",
            "  \n",
            "// note\n{}",
            "{} // note",
            "{ /* note */ }",
            "{\"profile\":\"lean\",}",
            "{'profile':'lean'}",
            "{profile:\"lean\"}",
            "[]",
            "[{\"profile\":\"lean\"}]",
            "\"lean\"",
            "{\"profile\":",
        ] {
            assert!(parse_object(bad, "x").is_err(), "accepted {bad:?}");
        }
        assert!(parse_object("{\"startPage\":\"https://a/b\"}", "x").is_ok(), "// inside a string is fine");
    }

    #[test]
    fn null_uses_the_profile_value_for_all_five_keys() {
        let nulls =
            r#"{"experimentalFeatures":null,"firefoxUA":null,"ephemeral":null,"layoutThreads":null,"zealousGc":null}"#;
        for json in ["{}", nulls] {
            let compat = resolve(json, Some("compat")).unwrap();
            let lean = resolve(json, Some("LEAN")).unwrap();
            assert_eq!(
                (compat.experimental_features, compat.ephemeral, compat.layout_threads, compat.zealous_gc),
                (true, true, None, false)
            );
            assert_eq!(
                (lean.experimental_features, lean.ephemeral, lean.layout_threads, lean.zealous_gc),
                (false, true, Some(1), true)
            );
            for settings in [compat, lean] {
                assert_eq!(settings.user_agent.as_deref(), Some(FIREFOX_USER_AGENT));
            }
        }
    }

    #[test]
    fn explicit_values_win_in_both_profiles() {
        let json =
            r#"{"experimentalFeatures":false,"firefoxUA":false,"ephemeral":false,"layoutThreads":4,"zealousGc":false}"#;
        for profile in ["compat", "lean"] {
            let s = resolve(json, Some(profile)).unwrap();
            assert_eq!(
                (s.experimental_features, s.ephemeral, s.layout_threads, s.zealous_gc, s.user_agent),
                (false, false, Some(4), false, None)
            );
        }
    }

    #[test]
    fn keeps_every_other_key() {
        let s = resolve(
            r#"{"profile":"lean","userAgent":"My UA","adShield":false,"hidePopups":false,"darkMode":true,
                "borderless":true,"windowSize":"1280x720","proxyUri":"http://127.0.0.1:8080","proxyPrefKey":"a.b_c-d",
                "devtools":"127.0.0.1:9222","useUserscripts":true,"startPage":"about:blank"}"#,
            None,
        )
        .unwrap();
        assert_eq!(s.profile, Profile::Lean);
        assert_eq!(s.user_agent.as_deref(), Some("My UA"));
        assert_eq!((s.ad_shield, s.hide_popups, s.dark_mode, s.borderless), (false, false, true, true));
        assert_eq!(s.window_size.as_deref(), Some("1280x720"));
        assert_eq!(s.proxy, Some(("a.b_c-d".into(), "http://127.0.0.1:8080".into())));
        assert_eq!(s.devtools.as_deref(), Some("127.0.0.1:9222"));
        assert!(s.use_userscripts);
        assert_eq!(s.start_page, "about:blank");
        assert_eq!(s.warnings.len(), 1, "only the proxy warning: {:?}", s.warnings);
    }

    #[test]
    fn the_shipped_config_has_exactly_the_known_keys() {
        let map = parse_object(include_str!("../../../alpha-bundle/config/hala.config.json"), "x").unwrap();
        let mut keys: Vec<&str> = map.keys().map(String::as_str).collect();
        let mut known = KEYS.to_vec();
        keys.sort_unstable();
        known.sort_unstable();
        assert_eq!(keys, known);
        assert!(Settings::resolve(&map, None).unwrap().warnings.is_empty());
    }

    #[test]
    fn checks_layout_thread_bounds() {
        for good in ["1", "64"] {
            let s = resolve(&format!("{{\"layoutThreads\":{good}}}"), None).unwrap();
            assert_eq!(s.layout_threads, good.parse().ok());
        }
        for bad in ["0", "65", "-1", "1.5", "\"2\"", "true"] {
            assert!(message(&format!("{{\"layoutThreads\":{bad}}}")).contains("layoutThreads"), "{bad}");
        }
    }

    #[test]
    fn rejects_bad_values() {
        for (json, part) in [
            (r#"{"profile":"fast"}"#, "profile"),
            (r#"{"adShield":"yes"}"#, "adShield"),
            (r#"{"userAgent":"-x"}"#, "userAgent"),
            (r#"{"userAgent":"a\nb"}"#, "control"),
            (r#"{"windowSize":"100x100"}"#, "out of range"),
            (r#"{"windowSize":"1280"}"#, "windowSize"),
            (r#"{"proxyUri":"socks5://a:1"}"#, "proxyUri"),
            (r#"{"proxyUri":"http://u:p@a:1"}"#, "password"),
            (r#"{"proxyPrefKey":"a b"}"#, "proxyPrefKey"),
            (r#"{"devtools":true}"#, "devtools"),
            (r#"{"devtools":70000}"#, "1-65535"),
            (r#"{"devtools":0}"#, "1-65535"),
            (r#"{"devtools":"300.1.1.1:9222"}"#, "IPv4"),
        ] {
            assert!(message(json).contains(part), "{json}: {}", message(json));
        }
    }

    #[test]
    fn devtools_can_be_off_a_port_or_an_address() {
        for (json, expected) in
            [("null", None), ("false", None), ("\"\"", None), ("9222", Some("9222")), ("\"9222\"", Some("9222"))]
        {
            let s = resolve(&format!("{{\"devtools\":{json}}}"), None).unwrap();
            assert_eq!(s.devtools.as_deref(), expected, "{json}");
        }
        let open = resolve(r#"{"devtools":"0.0.0.0:9222"}"#, None).unwrap();
        assert!(open.warnings[0].contains("beyond this computer"));
    }
}
