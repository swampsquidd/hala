//! `hala.exe`: the command line for launching, measuring and packaging.

use std::process::ExitCode;

use hala_core::util::say;
use hala_core::{VERSION, capture, hosts, launch, package, prove};

const HELP: &str = "\
hala: a small Windows wrapper around stock Servo 0.9.0

  hala [launch] [options]     Start the browser
  hala fetch-hosts [options]  Download the ad block list
  hala prove-floor [options]  Measure what the engine uses
  hala capture [options]      Save a detailed capture (cloned repo)
  hala package [options]      Build the portable zip (cloned repo)
  hala <command> --help       Options of one command
  hala --version

Options work in both styles: --dry-run or -DryRun, --profile lean or -Profile lean.
";

fn run(args: &[String]) -> anyhow::Result<()> {
    match args.first().map(String::as_str) {
        Some("launch") => launch::run(&args[1..]),
        Some("fetch-hosts") => hosts::fetch(&args[1..]),
        Some("prove-floor") => prove::run(&args[1..]),
        Some("capture") => capture::run(&args[1..]),
        Some("package") => package::run(&args[1..]),
        Some("help" | "--help" | "-h" | "-Help" | "/?") => {
            say(format!("{HELP}\n{}", launch::HELP));
            Ok(())
        }
        Some("--version" | "-V") => {
            say(format!("hala {VERSION}"));
            Ok(())
        }
        _ => launch::run(args),
    }
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args_os().skip(1).map(|arg| arg.to_string_lossy().into_owned()).collect();
    match run(&args) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("hala: {error:#}");
            ExitCode::FAILURE
        }
    }
}
