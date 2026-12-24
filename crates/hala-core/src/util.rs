//! Small helpers for output, files, hashes and timestamps.

use std::fmt::Write as _;
use std::fs::{self, File};
use std::io::{self, Read, Write};
use std::os::windows::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use anyhow::{Context, Result};
use sha2::{Digest, Sha256};

pub const MIB: f64 = 1_048_576.0;
/// 100 ns intervals between 1601-01-01 (Windows) and 1970-01-01 (Unix).
const UNIX_EPOCH_TICKS: u64 = 116_444_736_000_000_000;

/// Prints a line. A closed pipe (`hala ... | select -First 1`) is not an error.
pub fn say(line: impl AsRef<str>) {
    let mut out = io::stdout().lock();
    let _ = writeln!(out, "{}", line.as_ref()).and_then(|()| out.flush());
}

pub fn warn(line: impl AsRef<str>) {
    let _ = writeln!(io::stderr().lock(), "WARNING: {}", line.as_ref());
}

pub fn read_text(path: &Path) -> Result<String> {
    let text = fs::read_to_string(path).with_context(|| format!("Could not read {}", name(path)))?;
    Ok(text.strip_prefix('\u{feff}').unwrap_or(&text).to_owned())
}

pub fn write_text(path: &Path, text: &str) -> Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    fs::write(path, text).with_context(|| format!("Could not write {}", name(path)))
}

/// The file name only, so messages do not show local folders.
pub fn name(path: &Path) -> String {
    path.file_name().unwrap_or(path.as_os_str()).to_string_lossy().into_owned()
}

pub fn sha256(path: &Path) -> Result<String> {
    let mut file = File::open(path).with_context(|| format!("Could not open {}", name(path)))?;
    let mut hash = Sha256::new();
    let mut buffer = vec![0; 1 << 20];
    loop {
        match file.read(&mut buffer)? {
            0 => break,
            read => hash.update(&buffer[..read]),
        }
    }
    let mut hex = String::with_capacity(64);
    for byte in hash.finalize() {
        write!(hex, "{byte:02X}")?;
    }
    Ok(hex)
}

pub fn mib(bytes: u64) -> String {
    format!("{:.2}", bytes as f64 / MIB)
}

pub fn round(value: f64, digits: i32) -> f64 {
    let scale = 10f64.powi(digits);
    (value * scale).round() / scale
}

/// Every file (and folder, if asked) below `root`, sorted by path.
pub fn walk(root: &Path, folders: bool) -> Result<Vec<PathBuf>> {
    let mut found = Vec::new();
    let mut queue = vec![root.to_path_buf()];
    while let Some(folder) = queue.pop() {
        for entry in fs::read_dir(&folder).with_context(|| format!("Could not list {}", name(&folder)))? {
            let entry = entry?;
            if entry.file_type()?.is_dir() {
                queue.push(entry.path());
                if folders {
                    found.push(entry.path());
                }
            } else {
                found.push(entry.path());
            }
        }
    }
    found.sort();
    Ok(found)
}

pub fn last_write_ticks(path: &Path) -> Result<u64> {
    Ok(fs::metadata(path)?.last_write_time())
}

pub fn now_ticks() -> u64 {
    let since = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default();
    UNIX_EPOCH_TICKS + (since.as_nanos() / 100) as u64
}

/// Year, month, day, hour, minute, second in UTC for a Windows timestamp (100 ns ticks since 1601).
pub fn civil(ticks: u64) -> (u64, u64, u64, u64, u64, u64) {
    let seconds = ticks / 10_000_000;
    let (days, time) = (seconds / 86_400, seconds % 86_400);
    // Days since 0000-03-01, then Howard Hinnant's civil_from_days.
    let z = days + 584_694;
    let era = z / 146_097;
    let doe = z % 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + u64::from(month <= 2);
    (year, month, day, time / 3600, time % 3600 / 60, time % 60)
}

/// ISO 8601 in UTC with 100 ns digits, the same form as .NET's "o" format.
pub fn iso(ticks: u64) -> String {
    let (year, month, day, hour, minute, second) = civil(ticks);
    let fraction = ticks % 10_000_000;
    format!("{year:04}-{month:02}-{day:02}T{hour:02}:{minute:02}:{second:02}.{fraction:07}Z")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_windows_timestamps() {
        assert_eq!(iso(UNIX_EPOCH_TICKS), "1970-01-01T00:00:00.0000000Z");
        assert_eq!(iso(0), "1601-01-01T00:00:00.0000000Z");
        // 2024-02-29 and 2026-12-23T04:07:51.3977728Z
        assert_eq!(iso(UNIX_EPOCH_TICKS + 1_709_164_800 * 10_000_000), "2024-02-29T00:00:00.0000000Z");
        assert_eq!(iso(134_424_724_713_977_728), "2026-12-23T04:07:51.3977728Z");
    }
}
