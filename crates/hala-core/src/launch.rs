//! Turns the config into engine arguments and starts the browser.

use std::os::windows::process::CommandExt;
use std::path::{Component, Path, PathBuf, absolute};
use std::process::Child;
use std::thread::sleep;
use std::time::{Duration, Instant};

use anyhow::{Context, Result, bail};
use windows_sys::Win32::System::Threading::CREATE_NO_WINDOW;

use crate::args::Args;
use crate::config::{self, Profile, Settings};
use crate::layout::Layout;
use crate::util::{read_text, say, warn, write_text};
use crate::{engine, hosts, page, win};

pub const HELP: &str = "\
hala [launch] [--url <address>] [--profile compat|lean] [--engine-path <exe>] [--dry-run]

Starts the browser with the settings in config\\hala.config.json.
  --url          Page to open: http://, https://, file:/// or about:blank. Quote it if it contains &.
  --profile      Overrides \"profile\" in the config.
  --engine-path  HalaEngine.exe to use.
  --dry-run      Prints the engine command. Starts and writes nothing.";

pub struct Plan {
    pub engine: PathBuf,
    pub args: Vec<String>,
    pub warnings: Vec<String>,
    profile: Profile,
    /// Files to write before the launch.
    files: Vec<(PathBuf, String)>,
}

/// `--help` describes `--user-stylesheet` as a space- or comma-separated list, so the path must contain neither.
/// A path relative to the engine folder usually avoids both.
fn stylesheet_argument(engine_dir: &Path, file: &Path) -> Result<Option<String>> {
    let from = absolute(engine_dir)?;
    let to = absolute(file)?;
    let same = |a: &Component, b: &Component| {
        a.as_os_str().to_string_lossy().to_lowercase() == b.as_os_str().to_string_lossy().to_lowercase()
    };
    let shared = from.components().zip(to.components()).take_while(|(a, b)| same(a, b)).count();
    let path = if shared == 0 {
        to
    } else {
        let up = from.components().skip(shared).map(|_| Component::ParentDir);
        up.chain(to.components().skip(shared)).collect()
    };
    let text = path.to_string_lossy().into_owned();
    Ok(Some(text).filter(|text| !text.contains(|c: char| c.is_whitespace() || c == ',')))
}

fn has_rules(css: &str) -> bool {
    let mut rest = css;
    while let Some(start) = rest.find("/*") {
        if !rest[..start].trim().is_empty() {
            return true;
        }
        match rest[start + 2..].find("*/") {
            Some(end) => rest = &rest[start + 2 + end + 2..],
            None => return false,
        }
    }
    !rest.trim().is_empty()
}

impl Plan {
    pub fn new(layout: &Layout, url: Option<&str>, profile: Option<&str>, engine_path: Option<&str>) -> Result<Self> {
        let bundle = &layout.bundle;
        let config = config::read_object(&bundle.join(r"config\hala.config.json"))?;
        let settings = Settings::resolve(&config, profile)?;
        let engine = layout.engine(engine_path)?;
        let engine_dir = engine.parent().context("HalaEngine.exe has no folder")?;
        let runtime = bundle.join("runtime");
        let mut warnings = settings.warnings;
        let mut files = Vec::new();
        let mut args: Vec<String> = Vec::new();
        let mut add = |parts: &[&str]| args.extend(parts.iter().map(|part| (*part).to_owned()));

        if settings.ephemeral {
            add(&["--temporary-storage"]);
        }
        if settings.experimental_features {
            add(&["--enable-experimental-web-platform-features"]);
        }
        if let Some(agent) = &settings.user_agent {
            add(&["-u", agent]);
        }
        if let Some(threads) = settings.layout_threads {
            add(&["-y", &threads.to_string()]);
        }
        if settings.zealous_gc {
            add(&["--zealous-gc"]);
        }
        if settings.borderless {
            add(&["-b"]);
        }
        if let Some(size) = &settings.window_size {
            add(&["--window-size", size]);
        }
        if let Some((key, uri)) = &settings.proxy {
            add(&["--pref", &format!("{key}={uri}")]);
        }
        if let Some(address) = &settings.devtools {
            add(&["--devtools", address]);
        }

        if settings.ad_shield {
            let (rules, downloaded) = hosts::merged_rules(&bundle.join("shield"))?;
            if !downloaded {
                warnings.push("shield\\hosts.txt is missing, so only custom rules apply. Run \"hala fetch-hosts\" to download the block list.".into());
            }
            if !rules.is_empty() {
                let file = runtime.join("merged-hosts.txt");
                add(&["--host-file", &file.to_string_lossy()]);
                files.push((file, rules.join("\n") + "\n"));
            }
        }

        let mut css = Vec::new();
        for (enabled, name) in
            [(settings.hide_popups, "clean.css"), (settings.dark_mode, "dark.css"), (true, "custom.css")]
        {
            let file = bundle.join("styles").join(name);
            if enabled && file.is_file() {
                css.push(read_text(&file)?);
            } else if enabled {
                warnings.push(format!("styles\\{name} is missing."));
            }
        }
        let css = css.join("\n");
        if has_rules(&css) {
            let file = runtime.join("merged-user.css");
            match stylesheet_argument(engine_dir, &file)? {
                Some(path) => {
                    add(&["--user-stylesheet", &path]);
                    files.push((file, css));
                }
                None => warnings.push("Styles NOT applied: the engine cannot take a stylesheet path with spaces or commas. Keep the engine inside the HalaBrowser folder.".into()),
            }
        }

        let prefs = bundle.join(r"config\prefs.json");
        if prefs.is_file() && !config::read_object(&prefs)?.is_empty() {
            add(&["--prefs-file", &prefs.to_string_lossy()]);
        }

        if settings.use_userscripts {
            let folder = bundle.join("userscripts");
            let found = folder.read_dir().is_ok_and(|entries| {
                entries.flatten().any(|entry| {
                    entry.path().extension().is_some_and(|ext| ext.eq_ignore_ascii_case("js")) && entry.path().is_file()
                })
            });
            if found {
                add(&["--userscripts", &folder.to_string_lossy()]);
            } else {
                warnings.push("useUserscripts is on, but userscripts\\ has no .js file.".into());
            }
        }

        let page = match url {
            Some(url) => page::resolve(url, None)?,
            None => page::resolve(&settings.start_page, Some(bundle))?,
        };
        add(&[&page]);
        Ok(Self { engine, args, warnings, profile: settings.profile, files })
    }

    pub fn describe(&self) -> String {
        let engine = self.engine.to_string_lossy();
        let list: String = self.args.iter().enumerate().map(|(i, arg)| format!("  [{i}] {arg}\n")).collect();
        format!(
            "Profile: {}\nEngine:  {engine}\nArguments:\n{list}Command: {} {}\n\
             HOST_FILE: would be removed from the engine environment only; this session is not changed.\n\
             Dry run: nothing was started and no runtime file was written.",
            self.profile.name(),
            engine::quote(&engine),
            engine::command_line(&self.args),
        )
    }

    pub fn start(&self) -> Result<Child> {
        for (path, text) in &self.files {
            write_text(path, text)?;
        }
        spawn(&self.engine, &self.args)
    }
}

/// Starts the engine for normal browsing, detached from this console and from redirected output.
pub fn spawn(engine: &Path, args: &[String]) -> Result<Child> {
    win::keep_own_output();
    engine::command(engine, args).creation_flags(CREATE_NO_WINDOW).spawn().context("Could not start HalaEngine.exe")
}

pub fn check_startup(child: &mut Child, wait: Duration) -> Result<()> {
    let started = Instant::now();
    while started.elapsed() < wait {
        if let Some(status) = child.try_wait()? {
            if status.success() {
                return Ok(());
            }
            bail!("The engine stopped at startup ({status}). Run \"hala --dry-run\" to see its arguments.");
        }
        sleep(Duration::from_millis(25));
    }
    Ok(())
}

/// The options that select a page and a profile. `HalaBrowser.exe` accepts the same ones.
pub fn plan(args: &Args) -> Result<Plan> {
    let url = match (args.value("url"), args.positional()) {
        (Some(_), Some(extra)) => bail!("Unexpected argument: {extra}"),
        (url, positional) => url.or(positional),
    };
    Plan::new(&Layout::find()?, url, args.value("profile"), args.value("engine-path"))
}

pub fn parse(args: &[String]) -> Result<Args> {
    Args::parse(args, &["url", "profile", "engine-path"], &["dry-run", "help"], true)
}

pub fn run(args: &[String]) -> Result<()> {
    let args = parse(args)?;
    if args.has("help") {
        say(HELP);
        return Ok(());
    }
    let plan = plan(&args)?;
    plan.warnings.iter().for_each(warn);
    if args.has("dry-run") {
        say(plan.describe());
        return Ok(());
    }
    check_startup(&mut plan.start()?, Duration::from_millis(1500))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stylesheet_path_is_relative_to_the_engine() {
        let css = Path::new(r"C:\my repo\alpha-bundle\runtime\merged-user.css");
        let from = |dir: &str| stylesheet_argument(Path::new(dir), css).unwrap();
        assert_eq!(
            from(r"C:\my repo\HalaBrowser\dist\HalaBrowser\engine").as_deref(),
            Some(r"..\..\..\..\alpha-bundle\runtime\merged-user.css")
        );
        assert_eq!(from(r"C:\my repo\alpha-bundle\engine").as_deref(), Some(r"..\runtime\merged-user.css"));
        assert_eq!(from(r"C:\other"), None, "the space cannot be avoided");
        assert_eq!(from(r"D:\engine"), None, "another drive needs the full path");
    }

    #[test]
    fn comment_only_css_has_no_rules() {
        assert!(!has_rules("/* a */\n\n/* b { } */ "));
        assert!(!has_rules("/* open"));
        assert!(has_rules("/* a */ b { color: red } /* c */"));
    }
}
