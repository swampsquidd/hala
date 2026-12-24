//! `hala capture`: one workload with an isolated profile, every sample on disk, and proof that `dist\` is untouched.

use std::fs;
use std::io::{ErrorKind, Read, Write};
use std::net::{Ipv4Addr, TcpListener, TcpStream};
use std::os::windows::ffi::OsStrExt;
use std::path::{Path, PathBuf, absolute};
use std::process::{self, Stdio};
use std::thread::{self, sleep};
use std::time::{Duration, Instant};

use anyhow::{Context, Result, anyhow, bail};
use serde_json::{Map, Value, json};

use crate::args::Args;
use crate::layout::Layout;
use crate::measure::{Metric, ProcessReading, Reading, Running, median, metric, peak};
use crate::redact::Redactor;
use crate::util::{self, round, say, write_text};
use crate::win::{self, Block, BlockKind};
use crate::{VERSION, engine, page, snapshot};

pub const HELP: &str = "\
hala capture [--url <address>] [--out-dir <folder>] [--workload-name <name>]
hala capture --capability-probe [--out-dir <folder>]

Measures one page in a cloned repo and saves the evidence below HalaBrowser\\staging.
  --url <address>      Page to measure (default about:blank).
  --settle-seconds <n> Wait before steady samples, 0-3600 (default 15).
  --sample-count <n>   Steady samples, 1-10000 (default 15).
  --interval-ms <n>    Time between samples, 0-60000 (default 1000).
  --workload-name <n>  Letters, digits, '.', '_' and '-' (default about-blank-idle).
  --capability-probe   Checks MediaSource, codecs and WebGL instead of memory.

Exit code 0: valid run and dist\\ untouched. A missed memory target is a result, not an error.";

const WINDOW_SIZE: &str = "1280x720";
const ENGINE: &str = "HalaBrowser/dist/HalaBrowser/engine/HalaEngine.exe";
const PROBE_PAGE: &str = include_str!("probe.html");
const PROBE_KEYS: [&str; 15] = [
    "mediaSourceType",
    "mseH264Aac",
    "mseVp9Opus",
    "canPlayH264Aac",
    "canPlayVp9Opus",
    "webgl2Available",
    "webglAvailable",
    "renderer",
    "vendor",
    "unmaskedRenderer",
    "unmaskedVendor",
    "innerWidth",
    "innerHeight",
    "devicePixelRatio",
    "userAgent",
];
const TARGETS: [(&str, &str, u64); 4] = [
    ("Decimal 2 MB", "pWS", 2_000_000),
    ("Binary 2 MiB", "pWS", 2_097_152),
    ("Astra 100x pWS", "pWS", 3_064_217),
    ("Astra 100x commit", "commit", 4_267_868),
];

type Field = fn(&ProcessReading) -> Metric;
const METRICS: [(&str, Field); 4] = [
    ("pWS", |p| p.private_working_set),
    ("commit", |p| p.commit),
    ("gpuTotalCommitted", |p| p.gpu),
    ("threads", |p| p.threads),
];

struct Sample {
    ticks: u64,
    phase: &'static str,
    index: usize,
    reading: Reading,
}

struct Options {
    url: String,
    settle: Duration,
    count: usize,
    interval: Duration,
}

/// Filled in while the run goes on, so an invalid run still reports what it saw.
#[derive(Default)]
struct Evidence {
    samples: Vec<Sample>,
    peak_commit: Metric,
    attribution: Value,
    capabilities: Value,
}

fn score(value: Metric, limit: u64, valid: bool) -> Value {
    let status = match value {
        _ if !valid => "INVALID",
        None => "UNAVAILABLE",
        Some(bytes) if bytes <= limit => "PASS",
        Some(_) => "FAIL",
    };
    json!({
        "bytes": metric(value),
        "mib": value.map(|bytes| round(bytes as f64 / util::MIB, 4)),
        "deltaBytes": value.map(|bytes| bytes as i64 - limit as i64),
        "status": status,
    })
}

// --- samples

fn process_row(sample: &Sample, process: &ProcessReading) -> Map<String, Value> {
    row(sample, "process", process, json!(process.parent))
}

/// The whole tree as one row. Without any process every figure is unavailable, not zero.
fn tree_row(sample: &Sample, root: u32) -> Map<String, Value> {
    let reading = &sample.reading;
    let mut errors: Vec<String> = reading.processes.iter().flat_map(|process| process.errors.clone()).collect();
    if reading.processes.is_empty() {
        errors.push("root process not found".into());
    }
    let tree = ProcessReading {
        pid: root,
        parent: 0,
        name: format!("{} process(es)", reading.processes.len()),
        private_working_set: reading.total(|p| p.private_working_set),
        commit: reading.total(|p| p.commit),
        working_set: reading.total(|p| p.working_set),
        gpu: reading.total(|p| p.gpu),
        gpu_instances: reading.total(|p| p.gpu_instances),
        threads: reading.total(|p| p.threads),
        errors,
    };
    row(sample, "tree", &tree, json!(""))
}

fn row(sample: &Sample, scope: &str, process: &ProcessReading, parent: Value) -> Map<String, Value> {
    let columns = [
        ("utc", json!(util::iso(sample.ticks))),
        ("phase", json!(sample.phase)),
        ("sample", json!(sample.index)),
        ("scope", json!(scope)),
        ("pid", json!(process.pid)),
        ("parentPid", parent),
        ("name", json!(process.name)),
        ("pWS", metric(process.private_working_set)),
        ("commit", metric(process.commit)),
        ("gpuTotalCommitted", metric(process.gpu)),
        ("gpuInstances", metric(process.gpu_instances)),
        ("threads", metric(process.threads)),
        ("error", json!(process.errors.join("; "))),
    ];
    columns.into_iter().map(|(key, value)| (key.to_owned(), value)).collect()
}

fn csv(rows: &[Map<String, Value>]) -> String {
    let quote = |text: &str| format!("\"{}\"", text.replace('"', "\"\""));
    let cell = |value: &Value| value.as_str().map_or_else(|| quote(&value.to_string()), quote);
    let mut lines = Vec::new();
    if let Some(first) = rows.first() {
        lines.push(first.keys().map(|key| quote(key)).collect::<Vec<_>>().join(","));
    }
    lines.extend(rows.iter().map(|row| row.values().map(cell).collect::<Vec<_>>().join(",")));
    lines.join("\r\n")
}

// --- attribution

fn attribution(pid: u32, dist: &Path) -> Result<Value> {
    let modules = win::modules(pid)?;
    let blocks = win::memory_blocks(pid)?;
    let group = |keep: &dyn Fn(&Block) -> bool| {
        let mut group: Vec<Block> = blocks.iter().copied().filter(|block| keep(block)).collect();
        group.sort_by_key(|block| std::cmp::Reverse(block.resident));
        group
    };
    let resident = |blocks: &[Block]| blocks.iter().map(|block| block.resident).sum::<u64>();
    let committed = |blocks: &[Block]| blocks.iter().map(|block| block.committed).sum::<u64>();
    let image = group(&|block| block.kind == BlockKind::Image);
    let mapped = group(&|block| block.kind == BlockKind::Mapped);
    let stacks = group(&|block| block.kind == BlockKind::Private && block.guard);
    let other = group(&|block| block.kind == BlockKind::Private && !block.guard);
    let module_name = |block: &Block| {
        modules.iter().find(|module| module.base == block.base).map_or("unlisted image", |module| &module.name)
    };
    let folder = dist.to_string_lossy().to_lowercase() + "\\";
    let mut bundled: Vec<&str> = modules
        .iter()
        .filter(|module| module.path.to_lowercase().starts_with(&folder))
        .map(|module| module.name.as_str())
        .collect();
    bundled.sort_unstable_by_key(|name| name.to_lowercase());
    Ok(json!({
        "method": "VirtualQueryEx + QueryWorkingSetEx after the last sample; guardedPrivate is mostly thread stacks",
        "privateResidentBytes": {
            "image": resident(&image),
            "mapped": resident(&mapped),
            "guardedPrivate": resident(&stacks),
            "otherPrivate": resident(&other),
            "total": resident(&blocks),
        },
        "privateCommittedBytes": {"guardedPrivate": committed(&stacks), "otherPrivate": committed(&other)},
        "largestOtherPrivate": other.iter().take(10)
            .map(|block| json!({"Resident": block.resident, "Committed": block.committed})).collect::<Vec<_>>(),
        "topModules": image.iter().take(12).map(|block| json!({
            "module": module_name(block),
            "privateResidentBytes": block.resident,
            "mappedBytes": block.committed,
        })).collect::<Vec<_>>(),
        "loadedModules": modules.len(),
        "bundledModules": bundled,
        "engineInternals": "UNOBSERVABLE_ON_STOCK_BINARY (JS heap, DOM, WebRender)",
    }))
}

// --- capability probe

/// Answers one loopback request. Returns the page's report once it posts it.
fn serve(mut stream: TcpStream, port: u16, path: &str) -> std::io::Result<Option<String>> {
    stream.set_nonblocking(false)?;
    stream.set_read_timeout(Some(Duration::from_secs(3)))?;
    stream.set_write_timeout(Some(Duration::from_secs(3)))?;
    let mut request = Vec::new();
    let mut buffer = [0; 8192];
    let mut body_start = None;
    while request.len() < 65_536 {
        let read = stream.read(&mut buffer)?;
        if read == 0 {
            break;
        }
        request.extend_from_slice(&buffer[..read]);
        let Some(end) = request.windows(4).position(|window| window == b"\r\n\r\n") else {
            continue;
        };
        let head = String::from_utf8_lossy(&request[..end]).to_lowercase();
        let length = head.lines().find_map(|line| line.strip_prefix("content-length:")?.trim().parse().ok());
        if request.len() >= end + 4 + length.unwrap_or(0) {
            body_start = Some(end + 4);
            break;
        }
    }
    let text = String::from_utf8_lossy(&request);
    let local = format!("host: 127.0.0.1:{port}");
    let trusted = body_start.is_some() && text.lines().any(|line| line.trim_end().eq_ignore_ascii_case(&local));
    let (status, body, report) = if trusted && text.starts_with(&format!("GET {path} ")) {
        ("200 OK", PROBE_PAGE, None)
    } else if trusted && text.starts_with(&format!("POST {path} ")) {
        ("200 OK", "", body_start.map(|start| String::from_utf8_lossy(&request[start..]).into_owned()))
    } else {
        ("404 Not Found", "", None)
    };
    write!(
        stream,
        "HTTP/1.1 {status}\r\nContent-Type: text/html; charset=utf-8\r\nCache-Control: no-store\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    )?;
    Ok(report)
}

/// Page output is untrusted: known keys only, simple values only, printable ASCII, limited length.
fn clean_report(body: &str) -> Result<Value> {
    let raw: Value = serde_json::from_str(body).context("The page sent an invalid report")?;
    let mut clean = Map::new();
    for key in PROBE_KEYS {
        let value = match &raw[key] {
            Value::String(text) => {
                json!(text.chars().take(256).map(|c| if matches!(c, ' '..='~') { c } else { '?' }).collect::<String>())
            }
            value @ (Value::Bool(_) | Value::Number(_)) => value.clone(),
            _ => Value::Null,
        };
        clean.insert(key.to_owned(), value);
    }
    let gpu = ["unmaskedRenderer", "unmaskedVendor", "renderer", "vendor"]
        .map(|key| clean[key].as_str().unwrap_or_default().to_lowercase())
        .join(" ");
    let word = |word: &str| gpu.split(|c: char| !c.is_ascii_alphanumeric()).any(|part| part == word);
    let any = |names: &[&str]| names.iter().any(|name| gpu.contains(name));
    let class = if clean["webglAvailable"] != true && clean["webgl2Available"] != true {
        "WEBGL_UNAVAILABLE"
    } else if any(&["swiftshader", "llvmpipe", "softpipe", "basic render", "software"]) || word("warp") {
        "SOFTWARE_RENDERER"
    } else if any(&["intel", "nvidia", "geforce", "radeon", "adreno", "qualcomm"]) || word("amd") {
        "HARDWARE_GPU"
    } else {
        "UNDETERMINED"
    };
    clean.insert("classification".into(), json!(class));
    Ok(Value::Object(clean))
}

fn probe(running: &mut Running, listener: &TcpListener, path: &str) -> Result<Value> {
    let port = listener.local_addr()?.port();
    while running.exit_code().is_none() && running.clock.elapsed() < Duration::from_secs(60) {
        match listener.accept() {
            // A broken connection is not fatal; the page can still answer.
            Ok((stream, _)) => {
                if let Ok(Some(body)) = serve(stream, port, path) {
                    return clean_report(&body);
                }
            }
            Err(error) if error.kind() == ErrorKind::WouldBlock => sleep(Duration::from_millis(50)),
            Err(error) => return Err(error.into()),
        }
    }
    bail!("No JSON callback before timeout or engine exit.")
}

// --- the run

fn sample(running: &mut Running, options: &Options, dist: &Path, evidence: &mut Evidence) -> Result<()> {
    let gpu = win::gpu_counter();
    let mut steady = 0;
    while steady < options.count {
        let tick = Instant::now();
        let settled = running.clock.elapsed() >= options.settle;
        steady += usize::from(settled);
        let ticks = util::now_ticks();
        let reading = running.read(&gpu)?;
        evidence.samples.push(Sample {
            ticks,
            phase: if settled { "steady" } else { "settle" },
            index: evidence.samples.len() + 1,
            reading,
        });
        if let Some(code) = running.exit_code() {
            bail!("Engine exited during the capture (code {code}).");
        }
        if steady < options.count {
            sleep(options.interval.saturating_sub(tick.elapsed()));
        }
    }
    let pid = running.pid();
    evidence.peak_commit = win::memory(pid).ok().map(|memory| memory.peak_commit);
    if !win::main_window(pid).is_some_and(win::Window::responds) {
        bail!("Engine has no responding main window.");
    }
    evidence.attribution = attribution(pid, dist).unwrap_or_else(|error| json!(format!("UNAVAILABLE: {error:#}")));
    Ok(())
}

fn engine_command(engine: &Path, temp: &Path, url: &str) -> process::Command {
    let args = [
        format!("--config-dir={}", temp.join("profile").display()),
        format!("--window-size={WINDOW_SIZE}"),
        url.to_owned(),
    ];
    let mut command = engine::command(engine, &args);
    command
        .current_dir(temp.join("temp"))
        .env("TEMP", temp.join("temp"))
        .env("TMP", temp.join("temp"))
        .env("LOCALAPPDATA", temp.join("local"))
        .env("APPDATA", temp.join("roaming"))
        .stderr(Stdio::piped());
    command
}

/// Runs the engine and returns the last lines it wrote to stderr.
fn run_engine(
    command: &mut process::Command,
    work: impl FnOnce(&mut Running) -> Result<()>,
) -> (Result<()>, Vec<String>) {
    let mut running = match Running::start(command) {
        Ok(running) => running,
        Err(error) => return (Err(error), Vec::new()),
    };
    let reader = running.child().stderr.take().map(|mut stderr| {
        thread::spawn(move || {
            let mut bytes = Vec::new();
            let _ = stderr.read_to_end(&mut bytes);
            String::from_utf8_lossy(&bytes).into_owned()
        })
    });
    let mut result = work(&mut running);
    if !running.stop() && result.is_ok() {
        result = Err(anyhow!("The engine did not stop after the run."));
    }
    drop(running);
    let stderr = reader.and_then(|reader| reader.join().ok()).unwrap_or_default();
    let lines: Vec<String> = stderr
        .lines()
        .filter(|line| !line.trim().is_empty())
        .map(|line| line.chars().map(|c| if matches!(c, ' '..='~') { c } else { '?' }).collect())
        .collect();
    (result, lines[lines.len().saturating_sub(15)..].to_vec())
}

fn written_files(temp: &Path) -> Result<Vec<Value>> {
    util::walk(temp, false)?
        .iter()
        .map(|file| {
            let relative = file.strip_prefix(temp)?.to_string_lossy().into_owned();
            Ok(json!({"path": relative, "bytes": file.metadata()?.len()}))
        })
        .collect()
}

fn remove_folder(folder: &Path) -> bool {
    for _ in 0..10 {
        if fs::remove_dir_all(folder).is_ok() || !folder.exists() {
            return true;
        }
        sleep(Duration::from_millis(500));
    }
    false
}

fn out_folder(args: &Args, staging: &Path) -> Result<PathBuf> {
    let Some(given) = args.value("out-dir") else {
        let folder = (1..).map(|n| staging.join(format!("V01-run{n}"))).find(|folder| !folder.exists());
        return folder.context("No free folder name in staging.");
    };
    let folder = absolute(given)?;
    let lower = |path: &Path| path.to_string_lossy().trim_end_matches('\\').to_lowercase();
    if !lower(&folder).starts_with(&(lower(staging) + "\\")) || folder.as_os_str().encode_wide().count() > 200 {
        bail!("The output folder must be inside HalaBrowser\\staging.");
    }
    Ok(folder)
}

/// Adds this run to `dist-integrity.json`, which covers every capture in the folder.
fn record_integrity(out: &Path, entry: Value) -> Result<()> {
    let path = out.join("dist-integrity.json");
    let mut runs = match path.is_file() {
        true => match serde_json::from_str::<Value>(&util::read_text(&path)?)?["runs"].take() {
            Value::Array(runs) => runs,
            _ => bail!("dist-integrity.json has an unexpected format."),
        },
        false => Vec::new(),
    };
    runs.push(entry);
    write_text(&path, &(serde_json::to_string_pretty(&json!({"runs": runs}))? + "\n"))
}

pub fn run(args: &[String]) -> Result<()> {
    let args = Args::parse(
        args,
        &["url", "settle-seconds", "sample-count", "interval-ms", "out-dir", "workload-name"],
        &["capability-probe", "help"],
        false,
    )?;
    if args.has("help") {
        say(HELP);
        return Ok(());
    }
    let layout = Layout::find()?;
    let project = layout.base.join("HalaBrowser");
    let dist = project.join("dist");
    let engine_path = dist.join(r"HalaBrowser\engine\HalaEngine.exe");
    if !engine_path.is_file() {
        bail!("hala capture needs a cloned repo with the engine in HalaBrowser\\dist\\HalaBrowser\\engine.");
    }
    let probing = args.has("capability-probe");
    let workload = if probing { "capability-probe" } else { args.value("workload-name").unwrap_or("about-blank-idle") };
    if workload.is_empty() || !workload.chars().all(|c| c.is_alphanumeric() || "_.-".contains(c)) {
        bail!("--workload-name may contain only letters, digits, '.', '_' and '-'.");
    }
    let mut options = Options {
        url: page::resolve(args.value("url").unwrap_or("about:blank"), None)?,
        settle: Duration::from_secs(args.number("settle-seconds", 15, 0..=3600)?),
        count: args.number("sample-count", 15, 1..=10_000)? as usize,
        interval: Duration::from_millis(args.number("interval-ms", 1000, 0..=60_000)?),
    };
    let out = out_folder(&args, &project.join("staging"))?;
    let result_file = if probing { "capabilities.json" } else { "summary.json" };
    if out.join(result_file).exists() {
        bail!("{result_file} already exists in the output folder; use a new folder.");
    }

    let redactor = Redactor::new().path(&layout.base, "<REPO_ROOT>").environment().user_name();
    let before = snapshot::take(&dist)?;
    let temp = std::env::temp_dir().join(format!("HalaCapture-{}-{}", process::id(), util::now_ticks()));
    for folder in ["profile", "temp", "local", "roaming"] {
        fs::create_dir_all(temp.join(folder))?;
    }

    let started = util::now_ticks();
    let mut evidence = Evidence::default();
    let mut root = 0;
    let (result, stderr) = if probing {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?;
        listener.set_nonblocking(true)?;
        // A path nobody can guess, so only the page opened here can report.
        let path = format!("/{started:x}{:x}{:x}", process::id(), before.len() as u64 ^ started.rotate_left(17));
        options.url = format!("http://127.0.0.1:{}{path}", listener.local_addr()?.port());
        run_engine(&mut engine_command(&engine_path, &temp, &options.url), |running| {
            evidence.capabilities = probe(running, &listener, &path)?;
            Ok(())
        })
    } else {
        run_engine(&mut engine_command(&engine_path, &temp, &options.url), |running| {
            root = running.pid();
            sample(running, &options, &dist, &mut evidence)
        })
    };
    let written = written_files(&temp).unwrap_or_default();
    let removed = remove_folder(&temp);

    let after = snapshot::take(&dist)?;
    let delta = snapshot::compare(&before, &after);
    let integrity = if delta.is_empty() { "PASS" } else { "FAIL" };
    record_integrity(
        &out,
        json!({
            "workload": workload,
            "startedUtc": util::iso(started),
            "status": integrity,
            "addedCount": delta.added.len(),
            "modifiedCount": delta.modified.len(),
            "deletedCount": delta.deleted.len(),
            "delta": {"added": delta.added, "deleted": delta.deleted, "modified": delta.modified},
            "before": snapshot::to_json(&before),
            "after": snapshot::to_json(&after),
        }),
    )?;

    let valid = result.is_ok();
    let reason = result.err().map(|error| redactor.text(&format!("{error:#}")));
    let mut summary = json!({
        "workload": workload,
        "validity": if valid { "VALID" } else { "INVALID" },
        "invalidReason": reason,
        "startedUtc": util::iso(started),
        "powershell": null,
        "harness": format!("hala {VERSION}"),
        "binary": ENGINE,
        "binarySha256": snapshot::hash_of(&before, r"HalaBrowser\engine\HalaEngine.exe"),
        "commandLine": format!("{ENGINE} --config-dir=<ISOLATED_PROFILE> --window-size={WINDOW_SIZE} {}", options.url),
        "state": "fresh empty profile; OS file cache warm (dist/ is hashed before launch)",
        "distIntegrity": integrity,
        "isolatedDirRemoved": removed,
        "filesWrittenToIsolatedDir": written,
        "engineStderrTail": stderr,
    });
    if probing {
        summary["capabilities"] = evidence.capabilities.clone();
        say(serde_json::to_string_pretty(&evidence.capabilities)?);
    } else {
        let lines = report_memory(&mut summary, &evidence, &options, valid);
        let mut rows = Vec::new();
        for sample in &evidence.samples {
            rows.extend(sample.reading.processes.iter().map(|process| process_row(sample, process)));
            rows.push(tree_row(sample, root));
        }
        if !rows.is_empty() {
            write_text(&out.join("samples.csv"), &(redactor.text(&csv(&rows)) + "\r\n"))?;
        }
        lines.iter().for_each(say);
    }
    redactor.json(&mut summary);
    write_text(&out.join(result_file), &(serde_json::to_string_pretty(&summary)? + "\n"))?;

    say(format!(
        "{workload} {} {} | dist {integrity} | {}",
        if valid { "VALID" } else { "INVALID" },
        reason.unwrap_or_default(),
        redactor.text(&out.to_string_lossy())
    ));
    if !valid || !delta.is_empty() {
        bail!("The capture is not valid.");
    }
    Ok(())
}

/// Adds medians, peaks and scores to the summary. Returns the lines to print.
fn report_memory(summary: &mut Value, evidence: &Evidence, options: &Options, valid: bool) -> Vec<String> {
    let samples = &evidence.samples;
    let steady = samples.iter().filter(|sample| sample.phase == "steady").count();
    let values = |field: Field, steady_only: bool| -> Vec<Metric> {
        let used = samples.iter().filter(|sample| !steady_only || sample.phase == "steady");
        used.map(|sample| sample.reading.total(field)).collect()
    };
    let medians: Map<_, _> =
        METRICS.iter().map(|&(name, field)| (name.to_owned(), metric(median(&values(field, true))))).collect();
    let peaks: Map<_, _> =
        METRICS.iter().map(|&(name, field)| (name.to_owned(), metric(peak(&values(field, false))))).collect();
    let mut lines = Vec::new();
    let scores: Vec<Value> = TARGETS
        .iter()
        .map(|&(name, key, limit)| {
            let (median, peak) = (score(medians[key].as_u64(), limit, valid), score(peaks[key].as_u64(), limit, valid));
            let show = |score: &Value| format!("{} {}", score["bytes"], score["status"]).replace('"', "");
            lines.push(format!("{name}: median {} | peak {}", show(&median), show(&peak)));
            json!({"target": name, "metric": key, "limitBytes": limit, "median": median, "peak": peak})
        })
        .collect();
    summary["url"] = json!(options.url);
    summary["windowSizeRequested"] = json!(WINDOW_SIZE);
    summary["window"] = json!({
        "settleSeconds": options.settle.as_secs(),
        "steadySamples": steady,
        "settleSamples": samples.len() - steady,
        "requestedIntervalMs": options.interval.as_millis() as u64,
        "peakScope": "all samples from launch",
    });
    summary["treeMedian"] = Value::Object(medians);
    summary["treePeak"] = Value::Object(peaks);
    summary["osPeakCommitRootBytes"] = metric(evidence.peak_commit);
    summary["scores"] = json!(scores);
    summary["finalProcesses"] = samples
        .last()
        .map(|sample| {
            sample.reading.processes.iter().map(|process| Value::Object(process_row(sample, process))).collect()
        })
        .unwrap_or_else(|| json!([]));
    summary["attribution"] = evidence.attribution.clone();
    lines
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_of(processes: Vec<ProcessReading>) -> Sample {
        Sample { ticks: 0, phase: "steady", index: 1, reading: Reading { processes, gpu_error: None } }
    }

    #[test]
    fn scores_like_the_v01_harness() {
        assert_eq!(score(Some(2_000_000), 2_000_000, true)["status"], "PASS");
        assert_eq!(score(Some(2_000_001), 2_000_000, true)["deltaBytes"], 1);
        assert_eq!(score(Some(1), 2, false)["status"], "INVALID");
        assert_eq!(
            score(None, 2, true),
            json!({"bytes": "UNAVAILABLE", "mib": null, "deltaBytes": null, "status": "UNAVAILABLE"})
        );
    }

    #[test]
    fn a_missing_root_is_an_error_and_not_zero() {
        let row = tree_row(&sample_of(vec![]), 7);
        for key in ["pWS", "commit", "gpuTotalCommitted", "gpuInstances", "threads"] {
            assert_eq!(row[key], "UNAVAILABLE", "{key}");
        }
        assert_eq!(row["error"], "root process not found");
    }

    #[test]
    fn csv_keeps_the_v01_columns() {
        let process =
            ProcessReading { pid: 5, parent: 4, name: "a\"b".into(), commit: Some(9), ..ProcessReading::default() };
        let sample = sample_of(vec![process.clone()]);
        let text = csv(&[process_row(&sample, &process)]);
        let committed = include_str!("../../../HalaBrowser/staging/V01-run1/samples.csv");
        assert_eq!(text.lines().next(), committed.lines().next());
        assert!(text.ends_with(
            "\"5\",\"4\",\"a\"\"b\",\"UNAVAILABLE\",\"9\",\"UNAVAILABLE\",\"UNAVAILABLE\",\"UNAVAILABLE\",\"\""
        ));
    }

    #[test]
    fn page_reports_are_cleaned_and_classified() {
        let report = |renderer: &str| {
            clean_report(&json!({"webglAvailable": true, "unmaskedRenderer": renderer, "evil": 1, "vendor": {"a": 1}, "userAgent": "é".repeat(300)}).to_string()).unwrap()
        };
        let clean = report("ANGLE (Microsoft Basic Render Driver)");
        assert_eq!(clean["classification"], "SOFTWARE_RENDERER");
        assert_eq!((&clean["vendor"], clean.get("evil")), (&Value::Null, None));
        assert_eq!(clean["userAgent"].as_str().map(str::len), Some(256));
        assert_eq!(report("Intel(R) UHD Graphics")["classification"], "HARDWARE_GPU");
        assert_eq!(report("Something")["classification"], "UNDETERMINED");
        assert_eq!(clean_report("{}").unwrap()["classification"], "WEBGL_UNAVAILABLE");
        assert!(clean_report("<html>").is_err());
    }

    #[test]
    fn the_probe_server_only_answers_its_own_page() {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let port = listener.local_addr().unwrap().port();
        let request = |text: String| {
            let mut client = TcpStream::connect((Ipv4Addr::LOCALHOST, port)).unwrap();
            client.write_all(text.as_bytes()).unwrap();
            let report = serve(listener.accept().unwrap().0, port, "/tok").unwrap();
            let mut reply = String::new();
            client.read_to_string(&mut reply).unwrap();
            (report, reply)
        };
        let host = format!("Host: 127.0.0.1:{port}");
        assert!(request(format!("GET /tok HTTP/1.1\r\n{host}\r\n\r\n")).1.ends_with(PROBE_PAGE));
        let post = |path: &str, host: &str| {
            request(format!("POST {path} HTTP/1.1\r\n{host}\r\nContent-Length: 2\r\n\r\n{{}}"))
        };
        assert_eq!(post("/tok", &host).0.as_deref(), Some("{}"));
        assert!(post("/other", &host).0.is_none());
        assert!(post("/tok", "Host: evil.example").0.is_none());
    }
}
