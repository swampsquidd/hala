//! `HalaBrowser.exe`: the program you double-click. It shows errors in a message box and has no console window.
#![windows_subsystem = "windows"]

use std::path::Path;
use std::process::{Child, ExitCode};
use std::thread::sleep;
use std::time::{Duration, Instant};

use anyhow::{Result, bail};
use hala_core::{classic, launch, layout, page, win};

/// Waits for the first window and moves it back if Windows placed it partly off the screen.
fn settle(child: &mut Child) -> Result<()> {
    let started = Instant::now();
    while started.elapsed() < Duration::from_secs(25) {
        if let Some(status) = child.try_wait()? {
            if status.success() {
                return Ok(());
            }
            bail!("The browser engine stopped at startup ({status}).");
        }
        if let Some(window) = win::main_window(child.id()) {
            // Let the window finish its first layout, then place it once.
            sleep(Duration::from_millis(200));
            window.fit_to_screen();
            return Ok(());
        }
        sleep(Duration::from_millis(50));
    }
    Ok(())
}

/// Lets Windows open a local file with this program: `HalaBrowser.exe C:\path\page.html`.
fn file_to_address(arg: String) -> String {
    match std::path::absolute(&arg) {
        Ok(path) if !arg.starts_with('-') && path.is_file() => page::file_address(&path),
        _ => arg,
    }
}

fn run() -> Result<()> {
    let args: Vec<String> = std::env::args_os().skip(1).map(|arg| arg.to_string_lossy().into_owned()).collect();
    let folder = layout::exe_dir()?;
    let engine = folder.join(r"engine\HalaEngine.exe");
    if !folder.join(r"config\hala.config.json").is_file() && engine.is_file() {
        return start_classic(&engine, &args);
    }

    let options = launch::parse(&args.into_iter().map(file_to_address).collect::<Vec<_>>())?;
    if options.has("help") {
        win::message_box(launch::HELP, false);
        return Ok(());
    }
    let plan = launch::plan(&options)?;
    if options.has("dry-run") {
        win::message_box(&[plan.warnings.join("\n"), plan.describe()].join("\n\n"), false);
        return Ok(());
    }
    settle(&mut plan.start()?)
}

fn start_classic(engine: &Path, args: &[String]) -> Result<()> {
    let profile = classic::profile_folder();
    // If this fails, the engine reports the problem itself.
    let _ = std::fs::create_dir_all(&profile);
    let args = classic::arguments(args, &profile, win::screen_size());
    settle(&mut launch::spawn(engine, &args)?)
}

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            win::message_box(&format!("Hala Browser could not start.\n\n{error:#}"), true);
            ExitCode::FAILURE
        }
    }
}
