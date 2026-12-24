//! The 1.0 folder layout (`HalaBrowser.exe` next to `engine\`, no `config\`), as built by `build_dist.ts`.
//!
//! There the launcher keeps a persistent profile, opens `servo:newtab` and forwards every argument to the engine.

use std::path::{Path, PathBuf};

/// Engine options that take the next argument when written without "=".
const VALUE_OPTIONS: [&str; 28] = [
    "--config-dir",
    "--prefs-file",
    "--user-agent",
    "-u",
    "--user-stylesheet",
    "--userscripts",
    "--devtools",
    "--webdriver",
    "--certificate-path",
    "--host-file",
    "--local-script-source",
    "--profiler-trace-path",
    "--screen-size",
    "--shaders",
    "--tracing-filter",
    "--layout-threads",
    "-y",
    "--window-size",
    "--pref",
    "--device-pixel-ratio",
    "--bhm",
    "--output",
    "-o",
    "--profile",
    "-p",
    "--debug",
    "-Z",
    "--content-process",
];

/// 86% of the screen, at most 1360x880 and at least 800x600, in logical pixels.
pub fn window_size((width, height): (i32, i32)) -> (i32, i32) {
    if width <= 0 || height <= 0 {
        return (1360, 880);
    }
    let fit = |screen: i32, most: i32, least: i32| ((f64::from(screen) * 0.86) as i32).min(most).max(least);
    (fit(width, 1360, 800), fit(height, 880, 600))
}

pub fn arguments(given: &[String], profile: &Path, screen: (i32, i32)) -> Vec<String> {
    let has = |name: &str| given.iter().any(|arg| arg == name || arg.starts_with(&format!("{name}=")));
    let mut target = false;
    let mut rest = given.iter();
    while let Some(arg) = rest.next() {
        if arg == "--" {
            target |= rest.next().is_some();
        } else if !arg.starts_with('-') {
            target = true;
        } else if VALUE_OPTIONS.contains(&arg.as_str()) {
            rest.next();
        }
    }

    let mut args = Vec::new();
    if !has("--config-dir") {
        args.extend(["--config-dir".to_owned(), profile.to_string_lossy().into_owned()]);
    }
    if !has("--window-size") {
        let (width, height) = window_size(screen);
        args.push(format!("--window-size={width}x{height}"));
    }
    args.extend_from_slice(given);
    if !target {
        args.push("servo:newtab".into());
    }
    args
}

pub fn profile_folder() -> PathBuf {
    let local = std::env::var_os("LOCALAPPDATA").map_or_else(std::env::temp_dir, PathBuf::from);
    local.join(r"HalaBrowser\Profile")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn arguments_for(given: &[&str]) -> Vec<String> {
        let given: Vec<String> = given.iter().map(|arg| (*arg).to_owned()).collect();
        arguments(&given, Path::new(r"C:\p q"), (1366, 768))
    }

    #[test]
    fn adds_defaults_only_when_missing() {
        assert_eq!(arguments_for(&[]), ["--config-dir", r"C:\p q", "--window-size=1174x660", "servo:newtab"]);
        assert_eq!(
            arguments_for(&["--config-dir=x", "--window-size", "900x700", "https://a.example/?a=1&b=2"]),
            ["--config-dir=x", "--window-size", "900x700", "https://a.example/?a=1&b=2"]
        );
        assert_eq!(arguments_for(&["-u", "agent"]).last().map(String::as_str), Some("servo:newtab"));
    }

    #[test]
    fn window_size_is_bounded() {
        assert_eq!(window_size((3840, 2160)), (1360, 880));
        assert_eq!(window_size((640, 480)), (800, 600));
        assert_eq!(window_size((0, 0)), (1360, 880));
    }
}
