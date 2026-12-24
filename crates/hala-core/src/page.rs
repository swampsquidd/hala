//! Checks page addresses and turns local files into `file:///` addresses.

use std::path::{Path, absolute};

use anyhow::{Context, Result, bail};

fn strip_scheme<'a>(text: &'a str, scheme: &str) -> Option<&'a str> {
    let head = text.get(..scheme.len())?;
    head.eq_ignore_ascii_case(scheme).then(|| &text[scheme.len()..])
}

/// Accepts absolute http and https addresses with a valid host. Returns whether it contains a user name.
pub fn check_web_address(address: &str) -> Result<bool> {
    let rest = strip_scheme(address, "https://")
        .or_else(|| strip_scheme(address, "http://"))
        .with_context(|| format!("Not a valid web address: {address}"))?;
    let authority = rest.split(['/', '\\', '?', '#']).next().unwrap_or_default();
    let (user, host_port) = match authority.rsplit_once('@') {
        Some((_, host)) => (true, host),
        None => (false, authority),
    };
    // An IPv6 host is in brackets and has colons of its own.
    let (host, port) = match host_port.strip_prefix('[').and_then(|v6| v6.split_once(']')) {
        Some((v6, tail)) => (v6.parse::<std::net::Ipv6Addr>().ok().map(|_| v6), tail.strip_prefix(':')),
        None => match host_port.split_once(':') {
            Some((host, port)) => (Some(host), Some(port)),
            None => (Some(host_port), None),
        },
    };
    let valid_host = host.is_some_and(|host| {
        !host.is_empty() && host.chars().all(|c| c.is_alphanumeric() || matches!(c, '.' | '-' | '_' | ':'))
    });
    let valid_port = port.is_none_or(|port| port.is_empty() || port.parse::<u16>().is_ok());
    if !valid_host || !valid_port {
        bail!("Not a valid web address: {address}");
    }
    Ok(user)
}

/// `C:\my files\a.html` becomes `file:///C:/my%20files/a.html`.
pub fn file_address(path: &Path) -> String {
    let text = path.to_string_lossy().replace('\\', "/");
    // A network path already starts with two slashes.
    let mut address = String::from(if text.starts_with("//") { "file:" } else { "file:///" });
    for c in text.chars() {
        if c.is_ascii_alphanumeric() || "/-._~!$&'()*+,;=:@".contains(c) {
            address.push(c);
        } else {
            for byte in c.encode_utf8(&mut [0; 4]).bytes() {
                address.push_str(&format!("%{byte:02X}"));
            }
        }
    }
    address
}

/// Validates a page address. With `local_root`, a relative path to a file inside that folder also works.
pub fn resolve(value: &str, local_root: Option<&Path>) -> Result<String> {
    let page = value.trim();
    if page.starts_with('-') {
        bail!("A page address must not start with \"-\".");
    }
    if page.contains(|c: char| c.is_ascii_control()) {
        bail!("A page address must not contain control characters.");
    }
    if page.eq_ignore_ascii_case("about:blank") {
        return Ok("about:blank".into());
    }
    if strip_scheme(page, "http://").or_else(|| strip_scheme(page, "https://")).is_some() {
        check_web_address(page)?;
        return Ok(page.to_owned());
    }
    if let Some(path) = strip_scheme(page, "file:///") {
        if path.is_empty() {
            bail!("Not a valid file address: {page}");
        }
        return Ok(page.to_owned());
    }
    let Some(root) = local_root else {
        bail!("Use an address that starts with http://, https:// or file:///, or about:blank.");
    };
    // A single letter before the colon is a drive, not a scheme.
    if let Some((scheme, _)) = page.split_once(':')
        && scheme.len() > 1
        && scheme.chars().all(|c| c.is_ascii_alphanumeric() || "+.-".contains(c))
    {
        bail!("startPage uses an unsupported scheme: {page}");
    }
    let root = absolute(root)?;
    let full = absolute(root.join(page))?;
    let inside = {
        let lower = |path: &Path| path.to_string_lossy().trim_end_matches('\\').to_lowercase();
        lower(&full).starts_with(&(lower(&root) + "\\"))
    };
    if !inside {
        bail!("startPage must stay inside the HalaBrowser folder.");
    }
    if !full.is_file() {
        bail!("startPage not found: {page}");
    }
    Ok(file_address(&full))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepts_web_file_and_blank_pages() {
        for good in [
            "https://example.com/?a=1&b=2",
            "HTTP://localhost:8080",
            "http://[::1]:80/x",
            "https://example.com/a b",
            "file:///C:/x.html",
        ] {
            assert_eq!(resolve(good, None).unwrap(), good);
        }
        assert_eq!(resolve(" About:Blank ", None).unwrap(), "about:blank");
    }

    #[test]
    fn rejects_unsafe_or_broken_pages() {
        for bad in [
            "--devtools",
            " -x",
            "javascript:alert(1)",
            "https://",
            "https:///path",
            "https://a:99999/",
            "https://a b/",
            "http://[zz]/",
            "file:///",
            "example.com",
            "a\nb",
            "",
        ] {
            assert!(resolve(bad, None).is_err(), "accepted {bad:?}");
        }
    }

    #[test]
    fn local_pages_must_stay_inside_the_folder() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR"));
        let page = resolve("src/page.rs", Some(root)).unwrap();
        assert!(page.starts_with("file:///") && page.ends_with("/src/page.rs"), "{page}");
        for bad in ["../hala/Cargo.toml", "..\\hala-core2\\x", "C:/Windows/win.ini", "src", "missing.html", "ftp:x"] {
            assert!(resolve(bad, Some(root)).is_err(), "accepted {bad:?}");
        }
    }

    #[test]
    fn encodes_file_addresses() {
        assert_eq!(file_address(Path::new(r"C:\a b\50%#é.html")), "file:///C:/a%20b/50%25%23%C3%A9.html");
        assert_eq!(file_address(Path::new(r"\\nas\x y")), "file://nas/x%20y");
    }
}
