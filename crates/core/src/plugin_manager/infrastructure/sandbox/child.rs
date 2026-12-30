//! The server's side of a sandbox process: the application's own binary, started with an empty environment and only
//! its standard input and output to talk through.
//!
//! WHY not `laravel::process`: it writes the input once and closes it, and a sandbox process gets one job after the
//! other.
// @aidlc-unit plugin-manager
// @aidlc-story US-frontend-template-dev-render-process-isolation
// @aidlc-adr ADR-frontend-template-dev-render-process-isolation

use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;

use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::process::{ChildStdin, ChildStdout, Command};

use super::limits;
use super::worker::WORKER_ARGUMENT;
use crate::plugin_manager::application::sandbox::pool::Answers;
use crate::plugin_manager::domain::sandbox::{
    HEADER_BYTES, MAX_QUESTIONS, MessageKind, decode_header, encode, named_body, split_named_body,
};

/// Makes the memory allocator reserve nothing ahead: it would hold 1 GB of addresses before the memory limit is set,
/// and hand them out past the limit.
const ALLOCATOR_SETTING: (&str, &str) = ("MIMALLOC_ARENA_RESERVE", "0");
/// Variables of the server a process still gets: none holds a setting of the application. Windows needs the first to
/// load its libraries; the second only exists while test coverage is measured.
const KEPT_VARIABLES: [&str; 2] = ["SystemRoot", "LLVM_PROFILE_FILE"];

/// How to start a sandbox process.
///
/// AI-DLC: unit plugin-manager · story US-frontend-template-dev-render-process-isolation
#[derive(Debug, Clone)]
pub struct Launch {
    program: PathBuf,
    memory_mb: u64,
}

impl Launch {
    /// Starts this application's own binary with `memory_mb` of memory. `debug` accepts a system that cannot limit
    /// memory.
    ///
    /// # Errors
    ///
    /// Why this system cannot run sandbox processes.
    pub fn this_binary(memory_mb: u64, debug: bool) -> Result<Self, String> {
        if !limits::MEMORY_IS_LIMITED && !debug {
            return Err("this operating system cannot limit the memory of a process".to_string());
        }
        // WHY on Linux: the path of the binary changes under a running server when it is updated; this name stays the
        // very file the server runs, so both sides always speak the same protocol.
        let program = if cfg!(target_os = "linux") {
            PathBuf::from("/proc/self/exe")
        } else {
            std::env::current_exe().map_err(|error| format!("the application binary is unknown: {error}"))?
        };
        Ok(Self { program, memory_mb })
    }

    /// Starts `program` instead: tests are not the application's binary.
    #[cfg(feature = "testing")]
    pub fn program(program: impl Into<PathBuf>, memory_mb: u64) -> Self {
        Self {
            program: program.into(),
            memory_mb,
        }
    }
}

/// The command that starts a process.
fn command(launch: &Launch) -> Command {
    let mut command = without_environment(&launch.program);
    command
        .arg(WORKER_ARGUMENT)
        .arg(launch.memory_mb.to_string())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .kill_on_drop(true);
    command
}

/// `program` with nothing of the server's environment but [`KEPT_VARIABLES`]: that environment holds the secrets of the
/// site, the ones in `.env` included: the framework puts them there.
fn without_environment(program: &Path) -> Command {
    let mut command = Command::new(program);
    command.env_clear().envs([ALLOCATOR_SETTING]).envs(
        KEPT_VARIABLES
            .iter()
            .filter_map(|name| Some((name, std::env::var_os(name)?))),
    );
    command
}

/// How a job ended.
#[derive(Debug)]
pub enum JobEnd {
    /// Its result.
    Done(Vec<u8>),
    /// The task refused the job; the process goes on.
    Failed(String),
    /// The process stopped or no longer makes sense.
    Gone(String),
}

/// A running sandbox process. Dropping it ends the process.
#[derive(Debug)]
pub struct Child {
    process: tokio::process::Child,
    input: ChildStdin,
    output: ChildStdout,
    jobs: u32,
    /// Holds the limits of the process where the server sets them (Windows).
    _limits: limits::Outer,
}

impl Child {
    /// Starts a process and waits until it reports that its limits are in place.
    ///
    /// # Errors
    ///
    /// Why it did not start.
    pub async fn start(launch: &Launch) -> Result<Self, String> {
        let mut process = command(launch).spawn().map_err(|error| error.to_string())?;
        let limits = limits::Outer::around(&process, launch.memory_mb)?;
        let pipes = process.stdin.take().zip(process.stdout.take());
        let (input, output) = pipes.ok_or("the process has no input or output")?;
        let mut child = Self {
            process,
            input,
            output,
            jobs: 0,
            _limits: limits,
        };
        match child.receive().await {
            Ok((MessageKind::Ready, _)) => Ok(child),
            Ok(_) => Err("the process did not say it is ready".to_string()),
            Err(reason) => Err(format!("{reason} ({})", child.stop().await)),
        }
    }

    /// Jobs done so far.
    pub fn jobs(&self) -> u32 {
        self.jobs
    }

    /// Whether the process still runs.
    pub fn is_running(&mut self) -> bool {
        matches!(self.process.try_wait(), Ok(None))
    }

    /// Ends the process, waits for it and says how it ended.
    pub async fn stop(mut self) -> String {
        // WHY ignored: a process that already ended cannot be ended again.
        let _ = self.process.start_kill();
        match self.process.wait().await {
            Ok(status) => status.to_string(),
            Err(error) => error.to_string(),
        }
    }

    /// Gives the process `payload` for `task` and answers its questions until it is done. The process may use the
    /// processor for `cpu` (it ends itself after that, even when this server is gone).
    pub async fn run(&mut self, task: &str, payload: &[u8], cpu: Duration, answers: &mut Answers<'_>) -> JobEnd {
        self.jobs += 1;
        let job = named_body(&format!("{task} {}", cpu.as_secs().saturating_add(1)), payload);
        match encode(MessageKind::Job, &job) {
            Ok(message) => {
                if let Err(reason) = self.send(&message).await {
                    return JobEnd::Gone(reason);
                }
            }
            Err(error) => return JobEnd::Failed(error.to_string()),
        }
        let mut questions = 0;
        loop {
            let (kind, body) = match self.receive().await {
                Ok(message) => message,
                Err(reason) => return JobEnd::Gone(reason),
            };
            let reply = match kind {
                MessageKind::Done => return JobEnd::Done(body),
                MessageKind::Failure => return JobEnd::Failed(String::from_utf8_lossy(&body).into_owned()),
                // WHY a limit: every question is work for the server, which the limits of the process do not count.
                MessageKind::Question if questions == MAX_QUESTIONS => {
                    return JobEnd::Gone("the job asks too many questions".to_string());
                }
                MessageKind::Question => match split_named_body(&body) {
                    Ok((question, payload)) => answers(question, payload),
                    Err(error) => Err(error.to_string()),
                },
                _ => return JobEnd::Gone("the process sent an unexpected message".to_string()),
            };
            questions += 1;
            let message = match &reply {
                Ok(answer) => encode(MessageKind::Answer, answer),
                Err(reason) => encode(MessageKind::Failure, reason.as_bytes()),
            };
            let sent = match message {
                Ok(message) => self.send(&message).await,
                Err(error) => Err(error.to_string()),
            };
            if let Err(reason) = sent {
                return JobEnd::Gone(reason);
            }
        }
    }

    /// Sends one message.
    async fn send(&mut self, message: &[u8]) -> Result<(), String> {
        self.input
            .write_all(message)
            .await
            .map_err(|_| "the process stopped reading".to_string())
    }

    /// Receives one message.
    async fn receive(&mut self) -> Result<(MessageKind, Vec<u8>), String> {
        let stopped = |_| "the process ended".to_string();
        let mut header = [0; HEADER_BYTES];
        self.output.read_exact(&mut header).await.map_err(stopped)?;
        let (kind, size) = decode_header(header).map_err(|error| error.to_string())?;
        let mut body = vec![0; size];
        self.output.read_exact(&mut body).await.map_err(stopped)?;
        Ok((kind, body))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Not a test of its own: what [`a_started_process_sees_nothing_of_the_environment_of_the_server`] starts.
    #[test]
    #[ignore = "started by another test"]
    fn prints_the_names_of_its_environment() {
        for (name, _) in std::env::vars_os() {
            println!("variable:{}", name.to_string_lossy());
        }
    }

    #[tokio::test]
    async fn a_started_process_sees_nothing_of_the_environment_of_the_server() {
        assert!(std::env::var_os("PATH").is_some(), "this process has an environment");
        let own = std::env::current_exe().expect("own path");
        let output = without_environment(&own)
            .args(["--ignored", "--nocapture", "prints_the_names_of_its_environment"])
            .output()
            .await
            .expect("a process");
        let printed = String::from_utf8_lossy(&output.stdout).into_owned();
        // WHY not whole lines: the test runner prints its own text in front of the first one.
        let names: Vec<&str> = printed
            .lines()
            .filter_map(|line| line.split_once("variable:"))
            .map(|(_, name)| name.trim())
            .collect();
        assert!(names.contains(&ALLOCATOR_SETTING.0), "{printed}");
        // The last two are set inside the process itself: by the measuring of test coverage, and by Windows, which notes
        // the current folder of each drive under names like `=C:`.
        let known = |name: &&str| {
            *name == ALLOCATOR_SETTING.0
                || KEPT_VARIABLES.contains(name)
                || *name == "__LLVM_PROFILE_RT_INIT_ONCE"
                || (cfg!(windows) && name.starts_with('='))
        };
        assert!(names.iter().all(known), "{names:?}");
    }

    #[test]
    fn a_process_learns_nothing_from_the_environment_of_the_server() {
        let launch = Launch {
            program: PathBuf::from("s-cart"),
            memory_mb: 128,
        };
        let command = command(&launch);
        let mut names: Vec<String> = command
            .as_std()
            .get_envs()
            .filter(|(_, value)| value.is_some())
            .map(|(name, _)| name.to_string_lossy().into_owned())
            .collect();
        names.retain(|name| !KEPT_VARIABLES.contains(&name.as_str()));
        assert_eq!(names, ["MIMALLOC_ARENA_RESERVE"]);
        let arguments: Vec<_> = command.as_std().get_args().collect();
        assert_eq!(arguments, [WORKER_ARGUMENT, "128"]);
    }

    #[test]
    fn the_application_starts_its_own_binary() {
        let launch = Launch::this_binary(256, false);
        if !limits::MEMORY_IS_LIMITED {
            assert!(launch.is_err() && Launch::this_binary(256, true).is_ok());
            return;
        }
        let launch = launch.expect("this system limits memory");
        assert_eq!(launch.memory_mb, 256);
        let program = std::fs::canonicalize(&launch.program).expect("the program exists");
        let own = std::env::current_exe()
            .and_then(std::fs::canonicalize)
            .expect("own path");
        assert_eq!(program, own);
    }
}
