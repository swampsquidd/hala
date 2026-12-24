//! Command-line options in both styles: `--engine-path x`, `--engine-path=x`, `-EnginePath x`, `-EnginePath:x`.

use std::collections::HashMap;
use std::ops::RangeInclusive;

use anyhow::{Result, bail};

#[derive(Debug, Default)]
pub struct Args {
    options: HashMap<String, String>,
    positional: Option<String>,
}

/// Case and dashes do not matter, so one name covers the POSIX and the PowerShell spelling.
fn normalize(name: &str) -> String {
    name.replace('-', "").to_lowercase()
}

impl Args {
    /// `values` take a value, `switches` do not. At most one positional value is accepted, if `positional` is set.
    pub fn parse(args: &[String], values: &[&str], switches: &[&str], positional: bool) -> Result<Self> {
        let mut parsed = Self::default();
        let mut rest = args.iter();
        while let Some(arg) = rest.next() {
            if !arg.starts_with('-') || arg == "-" {
                if !positional || parsed.positional.is_some() {
                    bail!("Unexpected argument: {arg}");
                }
                parsed.positional = Some(arg.clone());
                continue;
            }
            let (raw, inline) = match arg.find(['=', ':']) {
                Some(at) => (&arg[..at], Some(arg[at + 1..].to_owned())),
                None => (arg.as_str(), None),
            };
            let name = normalize(raw);
            let is = |known: &&str| normalize(known) == name;
            let value = if values.iter().any(is) {
                match inline.or_else(|| rest.next().cloned()) {
                    Some(value) => value,
                    None => bail!("{raw} needs a value."),
                }
            } else if switches.iter().any(is) && inline.is_none() {
                String::new()
            } else {
                bail!("Unknown option: {raw}");
            };
            if parsed.options.insert(name, value).is_some() {
                bail!("{raw} was given twice.");
            }
        }
        Ok(parsed)
    }

    pub fn value(&self, name: &str) -> Option<&str> {
        self.options.get(&normalize(name)).map(String::as_str)
    }

    pub fn has(&self, name: &str) -> bool {
        self.value(name).is_some()
    }

    pub fn positional(&self) -> Option<&str> {
        self.positional.as_deref()
    }

    pub fn number(&self, name: &str, default: u64, range: RangeInclusive<u64>) -> Result<u64> {
        let Some(text) = self.value(name) else {
            return Ok(default);
        };
        match text.parse() {
            Ok(number) if range.contains(&number) => Ok(number),
            _ => bail!("{name} must be a whole number from {} to {}.", range.start(), range.end()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(args: &[&str]) -> Result<Args> {
        let args: Vec<String> = args.iter().map(|a| (*a).to_owned()).collect();
        Args::parse(&args, &["url", "engine-path"], &["dry-run"], true)
    }

    #[test]
    fn accepts_posix_and_powershell_styles() {
        for form in [
            &["--engine-path", "a b", "--dry-run"][..],
            &["--engine-path=a b", "--dry-run"],
            &["-EnginePath", "a b", "-DryRun"],
            &["-enginepath:a b", "-dryrun"],
        ] {
            let args = parse(form).unwrap();
            assert_eq!(args.value("engine-path"), Some("a b"), "{form:?}");
            assert!(args.has("dry-run"), "{form:?}");
        }
    }

    #[test]
    fn keeps_separators_inside_values() {
        let url = "https://example.com/?a=1&b=2:3";
        assert_eq!(parse(&["-Url", url]).unwrap().value("url"), Some(url), "separate");
        assert_eq!(parse(&[&format!("--url={url}")]).unwrap().value("url"), Some(url));
        assert_eq!(parse(&[&format!("-Url:{url}")]).unwrap().value("url"), Some(url));
        assert_eq!(parse(&[url]).unwrap().positional(), Some(url));
    }

    #[test]
    fn rejects_mistakes() {
        for bad in [&["--nope"][..], &["--url"], &["--dry-run=yes"], &["a", "b"], &["-Url", "a", "--url", "b"]] {
            assert!(parse(bad).is_err(), "{bad:?}");
        }
    }

    #[test]
    fn checks_number_ranges() {
        let args = parse(&["--url", "7"]).unwrap();
        assert_eq!(args.number("url", 1, 0..=7).unwrap(), 7);
        assert!(args.number("url", 1, 0..=6).is_err());
        assert_eq!(args.number("engine-path", 3, 0..=6).unwrap(), 3);
    }
}
