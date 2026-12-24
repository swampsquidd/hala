//! `hala package`: builds the portable folder and zip from `alpha-bundle\`, the engine and the release binaries.

use std::fs::{self, File};
use std::io::{self, BufWriter};
use std::os::windows::fs::MetadataExt;
use std::path::{Path, PathBuf, absolute};
use std::process::{Command, Stdio};

use anyhow::{Context, Result, bail};
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, DateTime, ZipWriter};

use crate::args::Args;
use crate::layout::Layout;
use crate::redact::Redactor;
use crate::util::{self, mib, say, warn};
use crate::{VERSION, engine};

pub const HELP: &str = "\
hala package [--force] [--include-fetched-hosts] [--dry-run]

Builds the portable zip in release\\, including HalaBrowser.exe and hala.exe. Needs Rust.
  --force                  Replaces an earlier build.
  --include-fetched-hosts  Adds shield\\hosts.txt. Its upstream lists carry their own licenses.
  --engine-source <dir>    Engine folder to use.
  --bundle-source <dir>    Bundle folder to use (default alpha-bundle).
  --staging-dir <dir>      Folder to build in; must be inside release\\.
  --output-zip <file>      Zip to write.
  --dry-run                Lists what would be packed. Writes nothing.";

const BINARIES: [&str; 2] = ["HalaBrowser.exe", "hala.exe"];
const DOCS: [&str; 5] = ["README.md", "ROADMAP.md", "MOONSHOTS.md", "FLOOR_PROOF.md", "THIRD_PARTY_NOTICES.md"];
const MOONSHOT: u64 = 10 << 20;
const REPARSE_POINT: u32 = 0x400;

struct Item {
    source: PathBuf,
    target: String,
    bytes: u64,
}

#[derive(Default)]
struct Contents {
    items: Vec<Item>,
    excluded: Vec<(String, u64)>,
}

impl Contents {
    fn add(&mut self, source: PathBuf, target: String) -> Result<()> {
        let bytes = source.metadata().with_context(|| format!("{} is missing", util::name(&source)))?.len();
        self.items.push(Item { source, target, bytes });
        Ok(())
    }

    fn below(&self, prefix: &str) -> (usize, u64) {
        let items = self.items.iter().filter(|item| item.target.starts_with(prefix));
        items.fold((0, 0), |(files, bytes), item| (files + 1, bytes + item.bytes))
    }
}

fn lower(path: &Path) -> String {
    path.to_string_lossy().trim_end_matches('\\').to_lowercase()
}

fn inside(path: &Path, folder: &Path) -> bool {
    lower(path).starts_with(&(lower(folder) + "\\"))
}

/// Files of the bundle that belong to this computer and not to a release.
fn is_local(relative: &str, include_hosts: bool) -> bool {
    let relative = relative.to_lowercase();
    ["runtime\\", "engine\\", "floor-proof\\"].iter().any(|folder| relative.starts_with(folder))
        || (relative.starts_with("shield\\") && relative.ends_with(".tmp"))
        || (relative == "shield\\hosts.txt" && !include_hosts)
}

fn is_build_leftover(relative: &str) -> bool {
    let extension = Path::new(relative).extension().map(|ext| ext.to_string_lossy().to_lowercase());
    extension.is_some_and(|ext| ["pdb", "lib", "exp", "tmp", "log"].contains(&ext.as_str()))
}

/// Compilers can embed source paths. Refuse a binary that would publish this computer's user folder.
fn check_paths(binary: &Path) -> Result<()> {
    let Some(home) = std::env::var_os("USERPROFILE") else {
        return Ok(());
    };
    let home = home.to_string_lossy().to_lowercase();
    let bytes = fs::read(binary)?.to_ascii_lowercase();
    for path in [home.replace('\\', "/"), home] {
        let wide: Vec<u8> = path.encode_utf16().flat_map(u16::to_le_bytes).collect();
        for needle in [path.as_bytes(), &wide] {
            if bytes.windows(needle.len()).any(|window| window == needle) {
                bail!("{} contains your user folder path, so it was not packed.", util::name(binary));
            }
        }
    }
    Ok(())
}

/// Builds both programs into a folder of their own: this program may be running from `target\release`.
///
/// Rust compiles source paths into its error messages. Remapping keeps the user name out of the release.
fn build_binaries(repo: &Path) -> Result<PathBuf> {
    let target = repo.join(r"target\package");
    let mut flags = Vec::new();
    if let Some(home) = std::env::var_os("USERPROFILE") {
        flags.push(format!("--remap-path-prefix={}=~", home.to_string_lossy()));
    }
    // The last match wins, so the more specific path comes second.
    flags.push(format!("--remap-path-prefix={}=hala", repo.to_string_lossy()));
    let status = Command::new("cargo")
        .args(["build", "--release", "--locked", "--target-dir"])
        .arg(&target)
        .current_dir(repo)
        .env("CARGO_ENCODED_RUSTFLAGS", flags.join("\u{1f}"))
        .status()
        .context("Could not start cargo. Install Rust from https://rustup.rs and make sure cargo is on PATH")?;
    if !status.success() {
        bail!("cargo build failed ({status}).");
    }
    let folder = target.join("release");
    for binary in BINARIES {
        check_paths(&folder.join(binary))?;
    }
    Ok(folder)
}

fn contents(repo: &Path, bundle: &Path, engine: &Path, include_hosts: bool) -> Result<Contents> {
    let mut contents = Contents::default();
    let relative =
        |file: &Path, root: &Path| -> Result<String> { Ok(file.strip_prefix(root)?.to_string_lossy().into_owned()) };
    for file in util::walk(bundle, false)? {
        let path = relative(&file, bundle)?;
        if !is_local(&path, include_hosts) {
            contents.add(file, path)?;
        }
    }
    for file in util::walk(engine, false)? {
        let path = format!("engine\\{}", relative(&file, engine)?);
        if is_build_leftover(&path) {
            contents.excluded.push((path, file.metadata()?.len()));
        } else {
            contents.add(file, path)?;
        }
    }
    for doc in DOCS {
        contents.add(repo.join(doc), doc.to_owned())?;
    }
    // The license texts ship next to the engine folder, not inside it.
    let mut license = false;
    for entry in engine.parent().context("The engine folder has no parent")?.read_dir()?.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        if entry.path().is_file() && (name.starts_with("LICENSE") || name.starts_with("THIRD-PARTY")) {
            license |= name.starts_with("LICENSE");
            contents.add(entry.path(), format!("licenses\\{name}"))?;
        }
    }
    if !license {
        warn("No LICENSE file was found next to the engine. Add the MPL-2.0 text before you publish.");
    }
    Ok(contents)
}

fn check(program: &Path, args: &[&str]) -> Result<()> {
    let label = format!("{} {}", util::name(program), args.join(" "));
    let status = Command::new(program).args(args).stdout(Stdio::null()).status().with_context(|| label.clone())?;
    if !status.success() {
        bail!("{label} failed ({status}).");
    }
    say(format!("OK: {label}"));
    Ok(())
}

fn write_zip(staging: &Path, items: &[Item], output: &Path) -> Result<()> {
    let root = util::name(staging);
    let mut zip = ZipWriter::new(BufWriter::new(File::create(output)?));
    for item in items {
        let (year, month, day, hour, minute, second) = util::civil(util::last_write_ticks(&item.source)?);
        let modified =
            DateTime::from_date_and_time(year as u16, month as u8, day as u8, hour as u8, minute as u8, second as u8)
                .unwrap_or_default();
        let options = SimpleFileOptions::default()
            .compression_method(CompressionMethod::Deflated)
            .compression_level(Some(9))
            .last_modified_time(modified);
        zip.start_file(format!("{root}/{}", item.target.replace('\\', "/")), options)?;
        io::copy(&mut File::open(staging.join(&item.target))?, &mut zip)?;
    }
    zip.finish()?;
    Ok(())
}

pub fn run(args: &[String]) -> Result<()> {
    let args = Args::parse(
        args,
        &["engine-source", "bundle-source", "staging-dir", "output-zip"],
        &["include-fetched-hosts", "force", "dry-run", "help"],
        false,
    )?;
    if args.has("help") {
        say(HELP);
        return Ok(());
    }
    let layout = Layout::find()?;
    if layout.standalone {
        bail!("hala package needs a cloned repo.");
    }
    let repo = &layout.base;
    let folder = |name: &str, default: PathBuf| args.value(name).map_or(Ok(default), absolute);
    let engine_source = match args.value("engine-source") {
        Some(dir) => absolute(dir)?,
        None => layout.engine(None)?.parent().context("The engine has no folder")?.to_path_buf(),
    };
    let bundle = folder("bundle-source", layout.bundle.clone())?;
    let release = repo.join("release");
    let staging = folder("staging-dir", release.join(format!("HalaBrowser-{VERSION}")))?;
    let output = folder("output-zip", release.join(format!("HalaBrowser-{VERSION}-win64.zip")))?;

    if !engine_source.join("HalaEngine.exe").is_file() {
        bail!("HalaEngine.exe is missing from the engine source.");
    }
    if !bundle.join(r"config\hala.config.json").is_file() {
        bail!("The alpha-bundle source is missing.");
    }
    if !inside(&staging, &release) {
        bail!("The staging folder must be inside release\\.");
    }
    if [&engine_source, &bundle].iter().any(|source| lower(source) == lower(&staging) || inside(source, &staging)) {
        bail!("A source folder must not be inside the staging folder.");
    }
    if output.extension().is_none_or(|ext| !ext.eq_ignore_ascii_case("zip")) || inside(&output, &staging) {
        bail!("The output must be a .zip file outside the staging folder.");
    }

    let hosts = bundle.join(r"shield\hosts.txt").is_file();
    let include_hosts = args.has("include-fetched-hosts") && hosts;
    if include_hosts {
        warn("shield\\hosts.txt is included. Its upstream lists carry their own licenses: see THIRD_PARTY_NOTICES.md.");
    } else if args.has("include-fetched-hosts") {
        warn("shield\\hosts.txt was not found, so no block list is included. Run \"hala fetch-hosts\" first.");
    }
    let mut contents = contents(repo, &bundle, &engine_source, include_hosts)?;

    let redactor = Redactor::new().path(repo, "<ROOT>").environment();
    let show = |line: String| say(redactor.text(&line));
    for (path, bytes) in &contents.excluded {
        say(format!("Excluded: {path} ({bytes} B)"));
    }
    say(format!("Excluded engine files: {}", contents.excluded.len()));
    let (files, bytes) = contents.below("engine\\");
    say(format!("Engine: {files} files, {bytes} B ({} MiB)", mib(bytes)));

    let exists = staging.exists() || output.exists();
    if args.has("dry-run") {
        for item in contents.items.iter().filter(|item| !item.target.starts_with("engine\\")) {
            say(format!("  {} ({} B)", item.target, item.bytes));
        }
        for binary in BINARIES {
            say(format!("  {binary} (built by a real run)"));
        }
        show(format!("Folder: {}", staging.display()));
        show(format!("Zip: {}", output.display()));
        if exists && !args.has("force") {
            say("NOTICE: output already exists. A real run needs --force.");
        }
        say("Dry run: nothing was written.");
        return Ok(());
    }
    if exists && !args.has("force") {
        bail!("Output already exists. Use --force to rebuild it.");
    }
    let binaries = build_binaries(repo)?;
    for binary in BINARIES {
        contents.add(binaries.join(binary), binary.to_owned())?;
    }

    if staging.exists() {
        if staging.symlink_metadata()?.file_attributes() & REPARSE_POINT != 0 {
            bail!("The staging folder is a link; refusing to clear it.");
        }
        fs::remove_dir_all(&staging).context("Could not clear the staging folder")?;
    }
    for item in &contents.items {
        let target = staging.join(&item.target);
        fs::create_dir_all(target.parent().unwrap_or(&staging))?;
        fs::copy(&item.source, &target).with_context(|| format!("Could not copy {}", item.target))?;
    }

    let version = engine::version(&staging.join(r"engine\HalaEngine.exe"))?;
    if !version.contains("Servo 0.9.0") {
        bail!("The engine is not Servo 0.9.0: {version}");
    }
    say(format!("OK: HalaEngine.exe --version ({version})"));
    let hala = staging.join("hala.exe");
    check(&hala, &["--dry-run"])?;
    check(&hala, &["prove-floor", "--dry-run"])?;

    // Written under a temporary name, so a failed build never leaves a broken zip behind.
    let partial = output.with_extension("zip.tmp");
    if let Some(parent) = output.parent() {
        fs::create_dir_all(parent)?;
    }
    write_zip(&staging, &contents.items, &partial)
        .and_then(|()| Ok(fs::rename(&partial, &output)?))
        .inspect_err(|_| {
            let _ = fs::remove_file(&partial);
        })
        .context("Could not write the zip")?;

    let bytes = output.metadata()?.len();
    show(format!("Zip: {}", output.display()));
    say(format!("Size: {bytes} B ({} MiB)", mib(bytes)));
    say(format!("SHA-256: {}", util::sha256(&output)?));
    say(format!(
        "Moonshot 10.0 MiB: {}, gap {} B, {:.2}x",
        if bytes <= MOONSHOT { "PASS" } else { "FAIL" },
        bytes as i64 - MOONSHOT as i64,
        bytes as f64 / MOONSHOT as f64
    ));
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn leaves_local_files_out() {
        for local in [r"runtime\merged-hosts.txt", r"engine\x.dll", r"shield\hosts.txt.1-2.tmp", r"Shield\Hosts.txt"] {
            assert!(is_local(local, false), "{local}");
        }
        assert!(!is_local(r"shield\hosts.txt", true));
        assert!(!is_local(r"shield\custom-hosts.txt", false));
        for (file, leftover) in [("a.PDB", true), ("a.log", true), ("a.dll", false), ("LICENSE", false)] {
            assert_eq!(is_build_leftover(file), leftover, "{file}");
        }
    }

    #[test]
    fn staging_must_be_strictly_inside_release() {
        let release = Path::new(r"C:\r\release");
        assert!(inside(Path::new(r"C:\R\Release\x"), release));
        assert!(!inside(Path::new(r"C:\r\release2\x"), release));
        assert!(!inside(release, release));
    }
}
