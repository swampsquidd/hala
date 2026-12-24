//! `hala prove-floor`: measures the memory, thread and CPU floor of HalaEngine.exe on this computer.

use std::collections::{BTreeMap, HashMap};
use std::fmt::Write as _;
use std::path::{Path, PathBuf, absolute};
use std::thread::{available_parallelism, sleep};
use std::time::{Duration, Instant};

use anyhow::{Result, anyhow, bail};
use serde_json::{Map, Value, json};

use crate::args::Args;
use crate::layout::Layout;
use crate::measure::{Metric, ProcessReading, Reading, Running, median, metric, peak};
use crate::redact::Redactor;
use crate::util::{self, mib, round, say, warn, write_text};
use crate::{FIREFOX_USER_AGENT, VERSION, engine, page, snapshot, win};

pub const HELP: &str = "\
hala prove-floor [--run-matrix] [--heavy-url <address>] [--dry-run]

Measures the engine. Opens a real browser window for each run and closes only what it started.
  --run-matrix           Runs baseline, lean, compat and local-newtab instead of lean only.
  --heavy-url <address>  Adds a run with a real web page. Quote it if it contains &.
  --warmup-seconds <n>   Wait from launch before sampling, 0-300 (default 15).
  --sample-seconds <n>   Sampling window, 1-120 (default 5).
  --engine-path <exe>    HalaEngine.exe to use.
  --out-dir <folder>     Where to write floor-proof.md and floor-proof.json.
  --no-modules           Skips the list of loaded modules.
  --dry-run              Prints the runs. Starts and writes nothing.

Exit code 0: every run was measured, even if a target was missed. Exit code 1: at least one ERROR.";

const WINDOW_LABEL: &str = "launch-to-window proxy ms (NOT true first-pixel paint)";
const MODULE_LABEL: &str = "mapped virtual/shared image span \u{2014} NOT private RAM (pWS)";

struct Target {
    name: &'static str,
    metric: &'static str,
    limit: u64,
}

const TARGETS: [Target; 6] = [
    Target { name: "Moonshot 2 MB", metric: "pWS", limit: 2_000_000 },
    Target { name: "Moonshot 2 MiB", metric: "pWS", limit: 2_097_152 },
    Target { name: "Astra 100x", metric: "pWS", limit: 3_064_217 },
    Target { name: "Interim 50 MB", metric: "pWS", limit: 50_000_000 },
    Target { name: "Interim 50 MiB", metric: "pWS", limit: 52_428_800 },
    Target { name: "Astra 100x", metric: "commit", limit: 4_267_868 },
];

type Field = fn(&ProcessReading) -> Metric;
const METRICS: [(&str, Field); 5] = [
    ("pWS", |p| p.private_working_set),
    ("commit", |p| p.commit),
    ("gpuTotalCommitted", |p| p.gpu),
    ("workingSet", |p| p.working_set),
    ("threads", |p| p.threads),
];

const MEDIA: [&str; 11] = [
    "gst",
    "avcodec",
    "avformat",
    "avfilter",
    "avutil",
    "swresample",
    "swscale",
    "opus",
    "theora",
    "libvorbis",
    "libogg",
];

struct Run {
    name: &'static str,
    args: Vec<String>,
}

struct Options {
    engine: PathBuf,
    warmup: Duration,
    sample: Duration,
    modules: bool,
}

#[derive(Debug, Clone, Copy)]
struct Stat {
    median: Metric,
    peak: Metric,
}

type Stats = BTreeMap<&'static str, Stat>;

/// Everything a finished run is reported with.
struct Measured {
    samples: usize,
    processes: usize,
    engine: Stats,
    tree: Stats,
    gpu_error: Option<String>,
    peak_commit: Metric,
    cpu: Value,
    modules: Value,
}

struct Outcome {
    name: &'static str,
    command_line: String,
    window_ms: Option<u64>,
    exit_code: Option<i32>,
    result: Result<Measured>,
}

fn runs(layout: &Layout, matrix: bool, heavy: Option<&str>) -> Result<Vec<Run>> {
    let run = |name, flags: &[&str], page: &str| Run {
        name,
        args: flags.iter().chain([&page]).map(|arg| (*arg).to_owned()).collect(),
    };
    let lean = ["-y", "1", "--zealous-gc", "--temporary-storage"];
    let compat = ["--enable-experimental-web-platform-features", "--temporary-storage", "-u", FIREFOX_USER_AGENT];
    let mut runs = vec![run("lean", &lean, "about:blank")];
    if matrix {
        let newtab = page::resolve("assets/newtab.html", Some(&layout.bundle))?;
        runs.insert(0, run("baseline", &[], "about:blank"));
        runs.push(run("compat", &compat, "about:blank"));
        runs.push(run("local-newtab", &lean, &newtab));
    }
    if let Some(url) = heavy {
        if page::check_web_address(url)? {
            bail!("--heavy-url must not contain a user name.");
        }
        runs.push(run("heavy-url", &compat, url));
    }
    Ok(runs)
}

fn stats(readings: &[Reading], only: Option<u32>) -> Stats {
    METRICS
        .iter()
        .map(|&(name, field)| {
            let values: Vec<Metric> = readings
                .iter()
                .map(|reading| match only {
                    Some(pid) => reading.processes.iter().find(|process| process.pid == pid).and_then(field),
                    None => reading.total(field),
                })
                .collect();
            (name, Stat { median: median(&values), peak: peak(&values) })
        })
        .collect()
}

fn cpu_snapshot(running: &Running) -> Result<HashMap<u32, u64>> {
    Ok(running.pids()?.into_iter().filter_map(|pid| Some((pid, win::cpu_ticks(pid).ok()?))).collect())
}

/// Only processes present at both ends count, so an exiting child cannot produce a negative value.
fn cpu_use(root: u32, before: &HashMap<u32, u64>, after: &HashMap<u32, u64>, elapsed: Duration) -> Value {
    let processors = available_parallelism().map_or(1, usize::from);
    let busy: u64 = before.iter().filter_map(|(pid, ticks)| after.get(pid)?.checked_sub(*ticks)).sum();
    let known = before.contains_key(&root) && after.contains_key(&root);
    let one_core = 100.0 * busy as f64 / 10_000.0 / (elapsed.as_secs_f64() * 1000.0);
    let percent = |value: f64| if known { json!(round(value, 3)) } else { json!("UNAVAILABLE") };
    json!({
        "singleCorePercent": percent(one_core),
        "systemPercent": percent(one_core / processors as f64),
        "logicalProcessors": processors,
        "exitedDuringWindow": before.keys().filter(|pid| !after.contains_key(pid)).count(),
        "startedDuringWindow": after.keys().filter(|pid| !before.contains_key(pid)).count(),
    })
}

fn module_audit(pid: u32, engine_dir: &Path) -> Value {
    let mut modules = match win::modules(pid) {
        Ok(modules) => modules,
        Err(error) => return json!(format!("UNAVAILABLE: {error:#}")),
    };
    modules.sort_by_key(|module| std::cmp::Reverse(module.size));
    let folder = engine_dir.to_string_lossy().to_lowercase() + "\\";
    let names = |keep: &dyn Fn(&win::Module) -> bool| {
        let mut names: Vec<&str> = modules.iter().filter(|m| keep(m)).map(|m| m.name.as_str()).collect();
        names.sort_unstable_by_key(|name| name.to_lowercase());
        json!(names)
    };
    let is_media = |module: &win::Module| {
        let name = module.name.to_lowercase();
        MEDIA.iter().any(|prefix| name.starts_with(prefix)) || name.starts_with("nice-")
    };
    json!({
        "totalModules": modules.len(),
        "mappedBytes": modules.iter().map(|module| module.size).sum::<u64>(),
        "mappedBytesMeaning": MODULE_LABEL,
        "largest": modules.iter().take(15)
            .map(|module| json!({"name": module.name, "mappedBytes": module.size})).collect::<Vec<_>>(),
        "engineFolderModules": names(&|module| module.path.to_lowercase().starts_with(&folder)),
        "mediaModules": names(&is_media),
    })
}

fn measure(running: &mut Running, window_ms: &mut Option<u64>, options: &Options) -> Result<Measured> {
    let pid = running.pid();
    let mut window = None;
    while window.is_none() && running.exit_code().is_none() && running.clock.elapsed() < Duration::from_secs(30) {
        window = win::main_window(pid);
        if window.is_some() {
            *window_ms = Some(running.clock.elapsed().as_millis() as u64);
        } else {
            sleep(Duration::from_millis(25));
        }
    }
    while running.exit_code().is_none() && running.clock.elapsed() < options.warmup {
        sleep(Duration::from_millis(50));
    }
    if running.exit_code().is_some() {
        bail!("The engine exited before sampling.");
    }
    if window.is_none() {
        bail!("No main window appeared within 30 seconds.");
    }

    let gpu = win::gpu_counter();
    let before = cpu_snapshot(running)?;
    let started = Instant::now();
    let mut readings = Vec::new();
    while started.elapsed() < options.sample {
        let next = started.elapsed() + Duration::from_secs(1);
        readings.push(running.read(&gpu)?);
        if running.exit_code().is_some() {
            bail!("The engine exited during sampling.");
        }
        sleep(next.min(options.sample).saturating_sub(started.elapsed()));
    }
    let elapsed = started.elapsed();
    let after = cpu_snapshot(running)?;
    // The first window can be replaced during startup, so look it up again.
    if !win::main_window(pid).is_some_and(win::Window::responds) {
        bail!("The engine window stopped responding.");
    }

    let tree = stats(&readings, None);
    if TARGETS.iter().any(|target| tree[target.metric].median.is_none_or(|bytes| bytes == 0)) {
        bail!("A memory counter was unavailable, so the run is not scored.");
    }
    let engine_dir = options.engine.parent().unwrap_or(&options.engine);
    Ok(Measured {
        samples: readings.len(),
        processes: readings.last().map_or(0, |reading| reading.processes.len()),
        engine: stats(&readings, Some(pid)),
        tree,
        gpu_error: readings.iter().find_map(|reading| reading.gpu_error.clone()),
        peak_commit: win::memory(pid).ok().map(|memory| memory.peak_commit),
        cpu: cpu_use(pid, &before, &after, elapsed),
        modules: if options.modules { module_audit(pid, engine_dir) } else { json!("skipped (--no-modules)") },
    })
}

fn execute(run: &Run, options: &Options) -> Outcome {
    let command_line = format!("HalaEngine.exe {}", engine::command_line(&run.args));
    let mut outcome = Outcome {
        name: run.name,
        command_line,
        window_ms: None,
        exit_code: None,
        result: Err(anyhow!("The engine did not start.")),
    };
    match Running::start(&mut engine::command(&options.engine, &run.args)) {
        Ok(mut running) => {
            outcome.result = measure(&mut running, &mut outcome.window_ms, options);
            outcome.exit_code = running.exit_code();
            if !running.stop() {
                outcome.result = Err(anyhow!("The engine did not stop after the run."));
            }
        }
        Err(error) => outcome.result = Err(error),
    }
    outcome
}

fn score(value: Metric, limit: u64) -> Value {
    match value.filter(|&bytes| bytes > 0) {
        Some(bytes) => json!({
            "bytes": bytes,
            "status": if bytes <= limit { "PASS" } else { "FAIL" },
            "gapBytes": bytes as i64 - limit as i64,
            "multiplier": round(bytes as f64 / limit as f64, 2),
        }),
        None => json!({"bytes": metric(value), "status": "ERROR", "gapBytes": null, "multiplier": null}),
    }
}

fn scores(tree: &Stats) -> Vec<Value> {
    TARGETS
        .iter()
        .map(|target| {
            let stat = tree[target.metric];
            json!({
                "target": target.name,
                "metric": target.metric,
                "limitBytes": target.limit,
                "median": score(stat.median, target.limit),
                "peak": score(stat.peak, target.limit),
            })
        })
        .collect()
}

fn stats_json(stats: &Stats) -> Value {
    let entry =
        |name: &str| (name.to_owned(), json!({"median": metric(stats[name].median), "peak": metric(stats[name].peak)}));
    Value::Object(METRICS.iter().map(|(name, _)| entry(name)).collect())
}

fn outcome_json(outcome: &Outcome) -> Value {
    let mut json = json!({
        "name": outcome.name,
        "status": if outcome.result.is_ok() { "MEASURED" } else { "ERROR" },
        "error": outcome.result.as_ref().err().map(|error| format!("{error:#}")),
        "exitCode": outcome.exit_code,
        "commandLine": outcome.command_line,
        "functionalCheck": "NOT VERIFIED BY THIS TOOL: confirm by eye that the page rendered",
        "windowProxyMs": outcome.window_ms,
        "windowProxyMeaning": WINDOW_LABEL,
    });
    if let (Ok(run), Value::Object(map)) = (&outcome.result, &mut json) {
        let rest = json!({
            "samples": run.samples,
            "processCount": run.processes,
            "engineOnly": stats_json(&run.engine),
            "processTree": stats_json(&run.tree),
            "gpuError": run.gpu_error,
            "engineLifetimePeakCommitBytes": metric(run.peak_commit),
            "cpu": run.cpu,
            "modules": run.modules,
            "scores": scores(&run.tree),
        });
        if let Value::Object(rest) = rest {
            map.extend(rest);
        }
    }
    json
}

fn footprint(engine_dir: &Path) -> Result<Value> {
    let mut groups: BTreeMap<String, (u64, u64)> = BTreeMap::new();
    for file in util::walk(engine_dir, false)? {
        let kind = match file.extension().map(|ext| ext.to_string_lossy().to_lowercase()) {
            Some(ext) if ext == "dll" || ext == "exe" => format!(".{ext}"),
            _ => "other".into(),
        };
        let group = groups.entry(kind).or_default();
        group.0 += 1;
        group.1 += file.metadata()?.len();
    }
    let entry = |(kind, (files, bytes)): (String, (u64, u64))| (kind, json!({"files": files, "bytes": bytes}));
    Ok(Value::Object(groups.into_iter().map(entry).collect::<Map<_, _>>()))
}

fn text(value: &Value) -> String {
    match value {
        Value::Null => String::new(),
        Value::String(text) => text.replace('|', "\\|"),
        other => other.to_string(),
    }
}

fn mib_text(value: &Value) -> String {
    value.as_u64().map_or_else(|| text(value), mib)
}

fn percent_text(value: &Value) -> String {
    value.as_f64().map_or_else(|| text(value), |value| format!("{value:.3}"))
}

fn markdown(report: &Value) -> Result<String> {
    let empty = Vec::new();
    let runs = report["runs"].as_array().unwrap_or(&empty);
    let measured = || runs.iter().filter(|run| run["status"] == "MEASURED");
    let mut md = String::from("# HalaBrowser floor proof\n\n");
    writeln!(md, "- Time: {}", text(&report["timestamp"]))?;
    writeln!(md, "- OS: {}", text(&report["os"]))?;
    writeln!(md, "- Engine: {}", text(&report["engineVersion"]))?;
    writeln!(md, "- Engine SHA-256: `{}`", text(&report["engineSha256"]))?;
    writeln!(
        md,
        "- Warmup: {} s from launch; sampling: {} s",
        text(&report["warmupSeconds"]),
        text(&report["sampleSeconds"])
    )?;
    writeln!(md, "- Engine folder unchanged by the runs: {}\n", text(&report["engineFolderUnchanged"]))?;

    md.push_str("## Scorecard\n\nMedian of the sampling window. CPU private memory, commit and GPU memory are separate figures and must not be added together.\n\n");
    writeln!(
        md,
        "| Run | Status | Engine pWS MiB | Tree pWS MiB | Tree commit MiB | Tree GPU committed MiB | Tree threads | {WINDOW_LABEL} | CPU % (system) | CPU % (one core) |"
    )?;
    md.push_str("|---|---|---:|---:|---:|---:|---:|---:|---:|---:|\n");
    for run in runs {
        if run["status"] != "MEASURED" {
            writeln!(md, "| {} | ERROR: {} | | | | | | | | |", text(&run["name"]), text(&run["error"]))?;
            continue;
        }
        let tree = &run["processTree"];
        writeln!(
            md,
            "| {} | MEASURED | {} | {} | {} | {} | {} | {} | {} | {} |",
            text(&run["name"]),
            mib_text(&run["engineOnly"]["pWS"]["median"]),
            mib_text(&tree["pWS"]["median"]),
            mib_text(&tree["commit"]["median"]),
            mib_text(&tree["gpuTotalCommitted"]["median"]),
            text(&tree["threads"]["median"]),
            text(&run["windowProxyMs"]),
            percent_text(&run["cpu"]["systemPercent"]),
            percent_text(&run["cpu"]["singleCorePercent"]),
        )?;
    }

    md.push_str("\n## Targets\n\n| Run | Target | Limit (B) | Median (B) | Gap (B) | Multiplier | Status | Peak (B) | Peak status |\n");
    md.push_str("|---|---|---:|---:|---:|---:|---|---:|---|\n");
    for run in measured() {
        for score in run["scores"].as_array().unwrap_or(&empty) {
            let (median, peak) = (&score["median"], &score["peak"]);
            writeln!(
                md,
                "| {} | {} {} | {} | {} | {} | {:.2}\u{d7} | {} | {} | {} |",
                text(&run["name"]),
                text(&score["target"]),
                text(&score["metric"]),
                text(&score["limitBytes"]),
                text(&median["bytes"]),
                text(&median["gapBytes"]),
                median["multiplier"].as_f64().unwrap_or_default(),
                text(&median["status"]),
                text(&peak["bytes"]),
                text(&peak["status"]),
            )?;
        }
    }

    writeln!(md, "\n## Loaded modules\n\nModule sizes are {MODULE_LABEL}.\n")?;
    for run in measured() {
        let modules = &run["modules"];
        let count = |key: &str| modules[key].as_array().map_or(0, Vec::len);
        if modules.is_object() {
            writeln!(
                md,
                "- {}: {} modules, {} from the engine folder, {} media libraries, {} MiB mapped",
                text(&run["name"]),
                text(&modules["totalModules"]),
                count("engineFolderModules"),
                count("mediaModules"),
                mib_text(&modules["mappedBytes"])
            )?;
        } else {
            writeln!(md, "- {}: {}", text(&run["name"]), text(modules))?;
        }
    }

    md.push_str("\n## Engine folder on disk\n\n| Type | Files | Bytes | MiB |\n|---|---:|---:|---:|\n");
    for (kind, group) in report["engineFolder"].as_object().into_iter().flatten() {
        writeln!(md, "| {kind} | {} | {} | {} |", group["files"], group["bytes"], mib_text(&group["bytes"]))?;
    }
    md.push_str("\n## Commands\n\n");
    for run in runs {
        writeln!(md, "- {}: `{}`", text(&run["name"]), run["commandLine"].as_str().unwrap_or_default())?;
    }
    md.push_str(
        "\nThis tool does not check page content. Confirm by eye that each page rendered before you quote a result.\n",
    );
    Ok(md)
}

pub fn run(args: &[String]) -> Result<()> {
    let args = Args::parse(
        args,
        &["engine-path", "warmup-seconds", "sample-seconds", "heavy-url", "out-dir"],
        &["run-matrix", "no-modules", "dry-run", "help"],
        false,
    )?;
    if args.has("help") {
        say(HELP);
        return Ok(());
    }
    let layout = Layout::find()?;
    let warmup = args.number("warmup-seconds", 15, 0..=300)?;
    let sample = args.number("sample-seconds", 5, 1..=120)?;
    let runs = runs(&layout, args.has("run-matrix"), args.value("heavy-url"))?;
    let engine = layout.engine(args.value("engine-path"));
    let out = match args.value("out-dir") {
        Some(dir) => absolute(dir)?,
        None if layout.standalone => layout.base.join("floor-proof"),
        None => layout.base.join(r"release\floor-proof"),
    };
    let (json_path, md_path) = (out.join("floor-proof.json"), out.join("floor-proof.md"));
    let mut redactor = Redactor::new().path(&layout.base, "<ROOT>");
    if let Some(dir) = engine.as_ref().ok().and_then(|path| path.parent()) {
        redactor = redactor.path(dir, "<ENGINE_DIR>");
    }
    let redactor = redactor.environment();
    let show = |line: String| say(redactor.text(&line));

    if args.has("dry-run") {
        let shown = match &engine {
            Ok(path) => path.to_string_lossy().into_owned(),
            Err(_) => "HalaEngine.exe".into(),
        };
        match &engine {
            Ok(_) => show(format!("Engine: {shown}")),
            Err(_) => say("NOTICE: HalaEngine.exe was not found. A real run needs it or --engine-path."),
        }
        say(format!("Warmup: {warmup} s from launch, then {sample} s of sampling per run"));
        say("Runs:");
        for run in &runs {
            show(format!("  {}: {} {}", run.name, engine::quote(&shown), engine::command_line(&run.args)));
        }
        say("Targets (process-tree total):");
        for target in &TARGETS {
            say(format!("  {} {}: {} B", target.name, target.metric, target.limit));
        }
        show(format!("Output: {}", json_path.display()));
        show(format!("        {}", md_path.display()));
        say("HOST_FILE: would be removed from the engine environment only.");
        say("Dry run: nothing was started or written.");
        return Ok(());
    }

    let options = Options {
        engine: engine?,
        warmup: Duration::from_secs(warmup),
        sample: Duration::from_secs(sample),
        modules: !args.has("no-modules"),
    };
    let engine_dir = options.engine.parent().unwrap_or(&options.engine);
    let before = snapshot::take(engine_dir)?;
    let mut outcomes = Vec::new();
    for run in &runs {
        say(format!("Running {}...", run.name));
        outcomes.push(execute(run, &options));
        sleep(Duration::from_secs(1));
    }
    let delta = snapshot::compare(&before, &snapshot::take(engine_dir)?);

    let mut report = json!({
        "timestamp": util::iso(util::now_ticks()),
        "os": win::os_version(),
        "powershell": null,
        "harness": format!("hala {VERSION}"),
        "engineVersion": engine::version(&options.engine).unwrap_or_else(|error| format!("UNAVAILABLE ({error:#})")),
        "engineSha256": snapshot::hash_of(&before, &util::name(&options.engine)),
        "warmupSeconds": warmup,
        "sampleSeconds": sample,
        "scoring": "Process-tree private working set or commit, in exact bytes. CPU memory and GPU TotalCommitted are never added together. Peaks cover the sampling window, not startup.",
        "engineFolder": footprint(engine_dir)?,
        "runs": outcomes.iter().map(outcome_json).collect::<Vec<_>>(),
        "engineFolderUnchanged": delta.is_empty(),
    });
    redactor.json(&mut report);
    write_text(&json_path, &(serde_json::to_string_pretty(&report)? + "\n"))?;
    write_text(&md_path, &markdown(&report)?)?;

    for outcome in &outcomes {
        match &outcome.result {
            Ok(_) => say(format!("{}: MEASURED", outcome.name)),
            Err(error) => show(format!("{}: ERROR {error:#}", outcome.name)),
        }
    }
    show(format!("Report: {}", md_path.display()));
    if !delta.is_empty() {
        warn(format!("Files in the engine folder changed during the runs: {delta:?}"));
        bail!("The engine folder changed.");
    }
    if outcomes.iter().any(|outcome| outcome.result.is_err()) {
        bail!("At least one run was not measured.");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scores_exact_bytes_and_never_passes_a_missing_value() {
        assert_eq!(score(Some(2_000_000), 2_000_000)["status"], "PASS");
        let over = score(Some(82_276_352), 2_000_000);
        assert_eq!(
            (&over["status"], &over["gapBytes"], &over["multiplier"]),
            (&json!("FAIL"), &json!(80_276_352), &json!(41.14))
        );
        assert_eq!(score(Some(1), 2)["gapBytes"], -1);
        for missing in [None, Some(0)] {
            assert_eq!(score(missing, 2_000_000)["status"], "ERROR");
        }
    }

    #[test]
    fn plans_the_full_matrix() {
        let layout = Layout::repo(&Path::new(env!("CARGO_MANIFEST_DIR")).join(r"..\.."));
        let names =
            |matrix, heavy| -> Vec<&str> { runs(&layout, matrix, heavy).unwrap().iter().map(|run| run.name).collect() };
        assert_eq!(names(false, None), ["lean"]);
        assert_eq!(
            names(true, Some("https://a.example/?a=1&b=2")),
            ["baseline", "lean", "compat", "local-newtab", "heavy-url"]
        );
        assert!(runs(&layout, false, Some("file:///C:/x")).is_err());
        assert!(runs(&layout, false, Some("https://u:p@a.example")).is_err());
    }

    #[test]
    fn cpu_use_ignores_processes_that_come_and_go() {
        let before = HashMap::from([(1, 0), (2, 50_000)]);
        let after = HashMap::from([(1, 1_000_000), (3, 9_000_000)]);
        let cpu = cpu_use(1, &before, &after, Duration::from_secs(1));
        assert_eq!(cpu["singleCorePercent"], 10.0);
        assert_eq!((&cpu["exitedDuringWindow"], &cpu["startedDuringWindow"]), (&json!(1), &json!(1)));
        assert_eq!(cpu_use(9, &before, &after, Duration::from_secs(1))["systemPercent"], "UNAVAILABLE");
    }
}
