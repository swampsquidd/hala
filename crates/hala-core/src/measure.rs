//! Runs an engine under a job object and reads memory, GPU and thread counters for its whole process tree.

use std::process::{Child, Command};
use std::thread::sleep;
use std::time::{Duration, Instant};

use anyhow::{Context, Result};
use serde_json::{Value, json};

use crate::win::{self, GpuCounter, Job};

/// `None` means the counter failed. It is reported as UNAVAILABLE and never as 0.
pub type Metric = Option<u64>;

pub fn metric(value: Metric) -> Value {
    value.map_or_else(|| json!("UNAVAILABLE"), |value| json!(value))
}

#[derive(Debug, Clone, Default)]
pub struct ProcessReading {
    pub pid: u32,
    pub parent: u32,
    pub name: String,
    pub private_working_set: Metric,
    pub commit: Metric,
    pub working_set: Metric,
    pub gpu: Metric,
    pub gpu_instances: Metric,
    pub threads: Metric,
    pub errors: Vec<String>,
}

#[derive(Debug, Clone, Default)]
pub struct Reading {
    pub processes: Vec<ProcessReading>,
    pub gpu_error: Option<String>,
}

impl Reading {
    /// Sum over all processes. Unavailable if there are none, or if one of them is unavailable.
    pub fn total(&self, field: impl Fn(&ProcessReading) -> Metric) -> Metric {
        if self.processes.is_empty() {
            return None;
        }
        self.processes.iter().map(field).sum()
    }
}

/// The middle value; for an even count the upper one, so the result is always an observed sample.
pub fn median(values: &[Metric]) -> Metric {
    let mut values: Vec<u64> = values.iter().copied().collect::<Option<_>>()?;
    values.sort_unstable();
    values.get(values.len() / 2).copied()
}

pub fn peak(values: &[Metric]) -> Metric {
    values.iter().copied().collect::<Option<Vec<_>>>()?.into_iter().max()
}

/// A started engine. Dropping it ends every process it started.
pub struct Running {
    child: Child,
    job: Job,
    pub clock: Instant,
}

impl Running {
    pub fn start(command: &mut Command) -> Result<Self> {
        let clock = Instant::now();
        let mut child = command.spawn().context("Could not start HalaEngine.exe")?;
        match Job::new(&child) {
            Ok(job) => Ok(Self { child, job, clock }),
            Err(error) => {
                let _ = child.kill();
                Err(error)
            }
        }
    }

    pub fn pid(&self) -> u32 {
        self.child.id()
    }

    pub fn child(&mut self) -> &mut Child {
        &mut self.child
    }

    /// The exit code once the engine has stopped.
    pub fn exit_code(&mut self) -> Option<i32> {
        self.child.try_wait().ok().flatten().map(|status| status.code().unwrap_or(-1))
    }

    pub fn pids(&self) -> Result<Vec<u32>> {
        self.job.pids()
    }

    /// Reads twice at most: a process that ends during the first attempt is gone in the second.
    pub fn read(&self, gpu: &Result<GpuCounter>) -> Result<Reading> {
        let first = self.read_once(gpu)?;
        if first.total(|process| process.private_working_set.filter(|&bytes| bytes > 0)).is_some() {
            return Ok(first);
        }
        sleep(Duration::from_millis(500));
        self.read_once(gpu)
    }

    fn read_once(&self, gpu: &Result<GpuCounter>) -> Result<Reading> {
        let entries = win::processes()?;
        let gpu = gpu
            .as_ref()
            .map_err(|error| format!("{error:#}"))
            .and_then(|counter| counter.read().map_err(|error| format!("GPU: {error:#}")));
        let mut reading = Reading { gpu_error: gpu.as_ref().err().cloned(), ..Reading::default() };
        for pid in self.pids()? {
            let mut process = ProcessReading { pid, ..ProcessReading::default() };
            match win::memory(pid) {
                Ok(memory) => {
                    process.private_working_set = Some(memory.private_working_set).filter(|&bytes| bytes > 0);
                    process.commit = Some(memory.commit);
                    process.working_set = Some(memory.working_set);
                    match &gpu {
                        Ok(gpu) => {
                            let used = gpu.get(&pid).copied().unwrap_or_default();
                            process.gpu = Some(used.bytes);
                            process.gpu_instances = Some(used.instances);
                        }
                        Err(error) => process.errors.push(error.clone()),
                    }
                }
                Err(error) => process.errors.push(format!("memory: {error:#}")),
            }
            match entries.get(&pid) {
                Some(entry) => {
                    process.parent = entry.parent;
                    process.name.clone_from(&entry.name);
                    process.threads = Some(entry.threads);
                }
                None => process.errors.push("process exited".into()),
            }
            reading.processes.push(process);
        }
        Ok(reading)
    }

    /// Ends the engine and waits for it. Returns false if it is still running after 10 seconds.
    pub fn stop(&mut self) -> bool {
        self.job.terminate();
        let started = Instant::now();
        while started.elapsed() < Duration::from_secs(10) {
            if self.exit_code().is_some() && self.pids().is_ok_and(|pids| pids.is_empty()) {
                return true;
            }
            sleep(Duration::from_millis(20));
        }
        false
    }
}

impl Drop for Running {
    fn drop(&mut self) {
        self.stop();
    }
}

#[cfg(test)]
mod tests {
    use std::process::Stdio;

    use super::*;

    fn process(pid: u32, bytes: Metric) -> ProcessReading {
        ProcessReading { pid, private_working_set: bytes, ..ProcessReading::default() }
    }

    #[test]
    fn a_missing_value_is_never_zero() {
        let total =
            |processes: Vec<ProcessReading>| Reading { processes, gpu_error: None }.total(|p| p.private_working_set);
        assert_eq!(total(vec![process(1, Some(2)), process(2, Some(3))]), Some(5));
        assert_eq!(total(vec![process(1, Some(2)), process(2, None)]), None);
        assert_eq!(total(vec![]), None);
        assert_eq!(metric(None), json!("UNAVAILABLE"));
    }

    #[test]
    fn median_and_peak_need_every_sample() {
        assert_eq!(median(&[Some(5), Some(1), Some(3)]), Some(3));
        assert_eq!(median(&[Some(1), Some(2)]), Some(2));
        assert_eq!((median(&[]), peak(&[])), (None, None));
        assert_eq!((median(&[Some(1), None]), peak(&[Some(1), None])), (None, None));
    }

    #[test]
    fn reads_and_stops_a_process_tree() {
        let mut command = Command::new("cmd.exe");
        command.args(["/c", "ping.exe -n 60 127.0.0.1"]).stdout(Stdio::null());
        let mut running = Running::start(&mut command).unwrap();
        while running.pids().unwrap().len() < 2 {
            assert!(running.clock.elapsed() < Duration::from_secs(10), "the child process did not appear");
            sleep(Duration::from_millis(20));
        }
        let reading = running.read(&win::gpu_counter()).unwrap();
        assert!(reading.processes.iter().any(|p| p.name.eq_ignore_ascii_case("ping.exe")));
        assert!(reading.total(|p| p.private_working_set) > reading.processes[0].private_working_set);
        assert!(reading.total(|p| p.threads).is_some_and(|threads| threads >= 2));
        assert!(running.stop());
    }
}
