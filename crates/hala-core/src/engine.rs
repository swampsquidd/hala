//! Starting HalaEngine.exe.

use std::os::windows::process::CommandExt;
use std::path::Path;
use std::process::{Command, Stdio};
use std::thread::sleep;
use std::time::{Duration, Instant};

use anyhow::{Context, Result, bail};
use windows_sys::Win32::System::Threading::CREATE_NO_WINDOW;

/// `CommandLineToArgvW` quoting: double the backslashes before a quote or before the closing quote.
pub fn quote(arg: &str) -> String {
    if !arg.is_empty() && !arg.contains(|c: char| c.is_whitespace() || c == '"') {
        return arg.to_owned();
    }
    let mut out = String::from('"');
    let mut backslashes = 0;
    for c in arg.chars() {
        match c {
            '\\' => backslashes += 1,
            '"' => {
                out.push_str(&"\\".repeat(backslashes + 1));
                backslashes = 0;
            }
            _ => backslashes = 0,
        }
        out.push(c);
    }
    out.push_str(&"\\".repeat(backslashes));
    out.push('"');
    out
}

pub fn command_line(args: &[String]) -> String {
    args.iter().map(|arg| quote(arg)).collect::<Vec<_>>().join(" ")
}

/// The engine ignores `--host-file` when `HOST_FILE` is set, so the child does not get that variable.
pub fn command(engine: &Path, args: &[String]) -> Command {
    let mut command = Command::new(engine);
    command
        .raw_arg(command_line(args))
        .current_dir(engine.parent().unwrap_or(Path::new(".")))
        .env_remove("HOST_FILE")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    command
}

/// The first line of `HalaEngine.exe --version`.
pub fn version(engine: &Path) -> Result<String> {
    let mut child = command(engine, &["--version".into()])
        .stdout(Stdio::piped())
        .creation_flags(CREATE_NO_WINDOW)
        .spawn()
        .context("Could not start HalaEngine.exe")?;
    let started = Instant::now();
    while child.try_wait()?.is_none() {
        if started.elapsed() > Duration::from_secs(15) {
            child.kill()?;
            bail!("HalaEngine.exe --version did not finish in 15 seconds.");
        }
        sleep(Duration::from_millis(20));
    }
    let output = child.wait_with_output()?;
    if !output.status.success() {
        bail!("HalaEngine.exe --version failed ({}).", output.status);
    }
    Ok(String::from_utf8_lossy(&output.stdout).trim().to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quotes_only_when_needed() {
        for (input, expected) in [
            ("https://a.example/?x=1&y=2", "https://a.example/?x=1&y=2"),
            ("https://a.example/a b?x=1&y=2", "\"https://a.example/a b?x=1&y=2\""),
            ("", "\"\""),
            (r"C:\a b\", r#""C:\a b\\""#),
            (r#"My "UA" \"#, r#""My \"UA\" \\""#),
            (r#"a\"b"#, r#""a\\\"b""#),
            (r"C:\plain\", r"C:\plain\"),
        ] {
            assert_eq!(quote(input), expected);
        }
    }
}
