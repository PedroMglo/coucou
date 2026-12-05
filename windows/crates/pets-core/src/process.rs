//! Run-to-completion process port.
//!
//! Covers the "run a short command and read its output" case. Long-lived,
//! streaming children (app-servers, process groups) are out of scope here and
//! keep their own handles.

use std::io;
use std::process::Command;
use std::sync::Mutex;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommandSpec {
    pub program: String,
    pub args: Vec<String>,
}

impl CommandSpec {
    pub fn new(program: impl Into<String>, args: &[&str]) -> Self {
        Self { program: program.into(), args: args.iter().map(|a| a.to_string()).collect() }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Output {
    pub success: bool,
    pub stdout: Vec<u8>,
    pub stderr: Vec<u8>,
}

pub trait ProcessRunner: Send + Sync {
    fn run(&self, spec: &CommandSpec) -> io::Result<Output>;
}

#[derive(Debug, Default, Clone, Copy)]
pub struct SystemProcessRunner;

impl ProcessRunner for SystemProcessRunner {
    fn run(&self, spec: &CommandSpec) -> io::Result<Output> {
        let out = Command::new(&spec.program).args(&spec.args).output()?;
        Ok(Output { success: out.status.success(), stdout: out.stdout, stderr: out.stderr })
    }
}

/// Scripted runner: answers are consumed in order and every call is recorded.
#[derive(Debug, Default)]
pub struct FakeProcessRunner {
    answers: Mutex<Vec<io::Result<Output>>>,
    calls: Mutex<Vec<CommandSpec>>,
}

impl FakeProcessRunner {
    pub fn new(answers: Vec<io::Result<Output>>) -> Self {
        let mut answers = answers;
        answers.reverse();
        Self { answers: Mutex::new(answers), calls: Mutex::new(Vec::new()) }
    }
    pub fn ok(stdout: &str) -> io::Result<Output> {
        Ok(Output { success: true, stdout: stdout.as_bytes().to_vec(), stderr: Vec::new() })
    }
    pub fn calls(&self) -> Vec<CommandSpec> {
        self.calls.lock().unwrap().clone()
    }
}

impl ProcessRunner for FakeProcessRunner {
    fn run(&self, spec: &CommandSpec) -> io::Result<Output> {
        self.calls.lock().unwrap().push(spec.clone());
        self.answers
            .lock()
            .unwrap()
            .pop()
            .unwrap_or_else(|| Err(io::Error::other("no scripted answer left")))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fake_runner_replays_answers_in_order_and_records_calls() {
        let fake = FakeProcessRunner::new(vec![FakeProcessRunner::ok("a"), Err(io::Error::other("x"))]);
        let spec = CommandSpec::new("/usr/bin/true", &["--k"]);
        assert_eq!(fake.run(&spec).unwrap().stdout, b"a");
        assert!(fake.run(&spec).is_err());
        assert!(fake.run(&spec).is_err(), "exhausted script fails instead of inventing output");
        assert_eq!(fake.calls().len(), 3);
        assert_eq!(fake.calls()[0], spec);
    }

    #[cfg(unix)]
    #[test]
    fn system_runner_runs_a_real_command_and_reports_failure_and_absence() {
        let ok = SystemProcessRunner.run(&CommandSpec::new("/bin/sh", &["-c", "printf hi"])).unwrap();
        assert!(ok.success && ok.stdout == b"hi");
        let bad = SystemProcessRunner.run(&CommandSpec::new("/bin/sh", &["-c", "exit 3"])).unwrap();
        assert!(!bad.success);
        assert!(SystemProcessRunner.run(&CommandSpec::new("/nonexistent/prog", &[])).is_err());
    }
}
