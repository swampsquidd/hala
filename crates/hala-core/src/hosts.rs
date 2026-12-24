//! The ad shield: downloading the block list and merging it with custom rules.

use std::fs;
use std::path::{Path, PathBuf};
use std::process;
use std::time::Duration;

use anyhow::{Context, Result, bail};
use ureq::Agent;
use ureq::tls::{RootCerts, TlsConfig, TlsProvider};

use crate::args::Args;
use crate::layout::Layout;
use crate::util::{now_ticks, read_text, say};

pub const SOURCE: &str = "https://raw.githubusercontent.com/StevenBlack/hosts/master/hosts";
const MINIMUM_RULES: usize = 100;
const MAXIMUM_BYTES: u64 = 64 << 20;

pub const HELP: &str = "\
hala fetch-hosts [--source-url <https address>]

Downloads the StevenBlack/hosts block list to shield\\hosts.txt.
The list combines work by other authors with licenses of their own.";

/// Lines such as `0.0.0.0 ads.example`. An HTML error page has none.
fn count_rules(text: &str) -> usize {
    text.lines()
        .filter(|line| {
            let mut words = line.split_whitespace();
            line.starts_with(|c: char| !c.is_whitespace())
                && matches!(words.next(), Some("0.0.0.0" | "127.0.0.1"))
                && words.next().is_some()
        })
        .count()
}

/// Rules from both files without comments. The second value is false when the downloaded list is missing.
pub fn merged_rules(shield: &Path) -> Result<(Vec<String>, bool)> {
    let mut rules = Vec::new();
    let downloaded = shield.join("hosts.txt");
    let present = downloaded.is_file();
    for file in [downloaded, shield.join("custom-hosts.txt")] {
        if !file.is_file() {
            continue;
        }
        for line in read_text(&file)?.lines() {
            let rule = line.split('#').next().unwrap_or_default().trim();
            if rule.split_whitespace().nth(1).is_some() {
                rules.push(rule.to_owned());
            }
        }
    }
    Ok((rules, present))
}

/// Writes next to the target and renames, so a failed download never damages the old list.
fn save(target: &Path, text: &str) -> Result<usize> {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let rules = count_rules(text);
    if rules < MINIMUM_RULES {
        bail!(
            "This does not look like a hosts file ({rules} rules found, at least {MINIMUM_RULES} expected). The old list was kept."
        );
    }
    let temp: PathBuf = target.with_extension(format!("txt.{}-{}.tmp", process::id(), now_ticks()));
    let result = fs::write(&temp, text).and_then(|()| fs::rename(&temp, target));
    if result.is_err() {
        let _ = fs::remove_file(&temp);
    }
    result.context("Could not save shield\\hosts.txt")?;
    Ok(rules)
}

pub fn fetch(args: &[String]) -> Result<()> {
    let args = Args::parse(args, &["source-url"], &["help"], false)?;
    if args.has("help") {
        say(HELP);
        return Ok(());
    }
    let source = args.value("source-url").unwrap_or(SOURCE);
    if !source.to_lowercase().starts_with("https://") {
        bail!("The source must be an https:// address.");
    }
    let target = Layout::find()?.bundle.join(r"shield\hosts.txt");

    // Windows' own TLS and certificate store. https_only also refuses a redirect to http.
    let tls = TlsConfig::builder().provider(TlsProvider::NativeTls).root_certs(RootCerts::PlatformVerifier).build();
    let agent: Agent = Agent::config_builder()
        .https_only(true)
        .tls_config(tls)
        .timeout_global(Some(Duration::from_secs(120)))
        .build()
        .into();
    let text = agent
        .get(source)
        .call()
        .and_then(|mut response| response.body_mut().with_config().limit(MAXIMUM_BYTES).read_to_string())
        .context("The download failed. The old list was kept")?;
    let rules = save(&target, &text)?;
    say(format!("Saved shield\\hosts.txt ({rules} rules)."));
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn folder(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("hala-test-{name}-{}", process::id()));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn merges_and_strips_comments() {
        let dir = folder("merge");
        fs::write(dir.join("custom-hosts.txt"), "# 0.0.0.0 off.example\n0.0.0.0 mine.example\n").unwrap();
        assert_eq!(merged_rules(&dir).unwrap(), (vec!["0.0.0.0 mine.example".into()], false));
        fs::write(dir.join("hosts.txt"), "\u{feff}# c\r\n0.0.0.0 ads.example # note\r\n\r\nword\r\n").unwrap();
        let expected = vec!["0.0.0.0 ads.example".into(), "0.0.0.0 mine.example".into()];
        assert_eq!(merged_rules(&dir).unwrap(), (expected, true));
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_bad_download_keeps_the_old_list() {
        let dir = folder("save");
        let target = dir.join("hosts.txt");
        fs::write(&target, "old").unwrap();
        assert!(save(&target, "<html>error</html>").is_err());
        assert_eq!(fs::read_to_string(&target).unwrap(), "old");
        let list = "0.0.0.0 a.example\n# 0.0.0.0 no\n127.0.0.1 b.example\n".repeat(50);
        assert_eq!(save(&target, &format!("\u{feff}{list}")).unwrap(), 100);
        assert_eq!(fs::read_to_string(&target).unwrap(), list);
        assert_eq!(fs::read_dir(&dir).unwrap().count(), 1, "no temporary file is left");
        fs::remove_dir_all(dir).unwrap();
    }
}
