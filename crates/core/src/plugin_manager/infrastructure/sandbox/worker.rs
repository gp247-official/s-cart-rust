//! The other side of the conversation: what the application's binary does when the server starts it as a sandbox
//! process. It never builds the application — no settings, no database, no network — and only does the tasks it is
//! given, within the limits it puts on itself before it says it is ready.
// @aidlc-unit plugin-manager
// @aidlc-story US-frontend-template-dev-render-process-isolation
// @aidlc-adr ADR-frontend-template-dev-render-process-isolation

use std::io::{self, Read, Write};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::process::ExitCode;
use std::sync::{Arc, Mutex, PoisonError};

use super::limits;
use crate::plugin_manager::application::sandbox::{AskServer, SandboxTasks};
use crate::plugin_manager::domain::sandbox::{
    HEADER_BYTES, MAX_MEMORY_MB, MIN_MEMORY_MB, MessageKind, STACK_BYTES, decode_header, encode, named_body,
    split_named_body,
};

/// First argument of a sandbox process, followed by its memory in MB.
pub const WORKER_ARGUMENT: &str = "gp247:sandbox-worker";

/// Runs this process as a sandbox process when it was started as one. Call it first in `main`, before the application
/// is built.
///
/// AI-DLC: unit plugin-manager · story US-frontend-template-dev-render-process-isolation
pub fn run_if_requested(tasks: impl FnOnce() -> SandboxTasks) -> Option<ExitCode> {
    let mut arguments = std::env::args_os().skip(1);
    if arguments.next()? != WORKER_ARGUMENT {
        return None;
    }
    let memory = arguments.next().and_then(|value| value.to_str()?.parse::<u64>().ok());
    Some(match serve(memory, tasks()) {
        Ok(()) => ExitCode::SUCCESS,
        Err(reason) => {
            // WHY stderr: this process has no log of its own; the server's captures it.
            let _ = writeln!(io::stderr(), "sandbox process: {reason}");
            ExitCode::FAILURE
        }
    })
}

/// Puts the limits in place, then works until the server closes the input.
fn serve(memory_mb: Option<u64>, tasks: SandboxTasks) -> Result<(), String> {
    let memory_mb = memory_mb
        .filter(|memory| (MIN_MEMORY_MB..=MAX_MEMORY_MB).contains(memory))
        .ok_or("the memory limit is missing or out of range")?;
    limits::apply_to_this_process(memory_mb)?;
    std::thread::Builder::new()
        .stack_size(STACK_BYTES)
        .spawn(move || work(&Server::standard(), &tasks))
        .map_err(|error| error.to_string())?
        .join()
        .map_err(|_| "the work thread stopped".to_string())?
}

/// The server at the other end of two pipes.
struct Server {
    pipes: Mutex<(Box<dyn Read + Send>, Box<dyn Write + Send>)>,
}

impl Server {
    /// The server at the standard input and output.
    fn standard() -> Arc<Self> {
        Self::new(io::stdin(), io::stdout())
    }

    fn new(input: impl Read + Send + 'static, output: impl Write + Send + 'static) -> Arc<Self> {
        Arc::new(Self {
            pipes: Mutex::new((Box::new(input), Box::new(output))),
        })
    }

    /// Sends one message.
    fn send(&self, kind: MessageKind, body: &[u8]) -> Result<(), String> {
        let message = encode(kind, body).map_err(|error| error.to_string())?;
        let mut pipes = self.pipes.lock().unwrap_or_else(PoisonError::into_inner);
        pipes
            .1
            .write_all(&message)
            .and_then(|()| pipes.1.flush())
            .map_err(|error| error.to_string())
    }

    /// Receives one message; `None` when the server closed the pipe.
    fn receive(&self) -> Result<Option<(MessageKind, Vec<u8>)>, String> {
        let mut pipes = self.pipes.lock().unwrap_or_else(PoisonError::into_inner);
        let mut header = [0; HEADER_BYTES];
        match pipes.0.read_exact(&mut header) {
            Err(error) if error.kind() == io::ErrorKind::UnexpectedEof => return Ok(None),
            other => other.map_err(|error| error.to_string())?,
        }
        let (kind, size) = decode_header(header).map_err(|error| error.to_string())?;
        let mut body = vec![0; size];
        pipes.0.read_exact(&mut body).map_err(|error| error.to_string())?;
        Ok(Some((kind, body)))
    }
}

impl AskServer for Server {
    fn ask(&self, question: &str, payload: &[u8]) -> Result<Vec<u8>, String> {
        self.send(MessageKind::Question, &named_body(question, payload))?;
        match self.receive()? {
            Some((MessageKind::Answer, answer)) => Ok(answer),
            Some((MessageKind::Failure, reason)) => Err(String::from_utf8_lossy(&reason).into_owned()),
            _ => Err("the server did not answer".to_string()),
        }
    }
}

/// Does one job after the other until the server closes the pipe.
fn work(server: &Arc<Server>, tasks: &SandboxTasks) -> Result<(), String> {
    server.send(MessageKind::Ready, b"")?;
    let ask: Arc<dyn AskServer> = server.clone();
    while let Some((kind, body)) = server.receive()? {
        if kind != MessageKind::Job {
            return Err("the server sent something else than a job".to_string());
        }
        let result = do_job(&body, tasks, &ask);
        match result {
            Ok(done) => server.send(MessageKind::Done, &done)?,
            Err(reason) => server.send(MessageKind::Failure, reason.as_bytes())?,
        }
    }
    Ok(())
}

/// Does the job in `body`: `<task> <processor seconds>`, a line break, the payload.
fn do_job(body: &[u8], tasks: &SandboxTasks, server: &Arc<dyn AskServer>) -> Result<Vec<u8>, String> {
    let (head, payload) = split_named_body(body).map_err(|error| error.to_string())?;
    let (task, seconds) = head.split_once(' ').ok_or("the job has no time limit")?;
    let seconds: u64 = seconds.parse().map_err(|_| "the job has no time limit")?;
    limits::allow_processor_time(seconds)?;
    catch_unwind(AssertUnwindSafe(|| tasks.run(task, payload, server)))
        .unwrap_or_else(|_| Err("the task panicked".to_string()))
}

#[cfg(test)]
mod tests {
    use std::io::Cursor;

    use super::*;
    use crate::plugin_manager::application::sandbox::SandboxTask;

    /// Asks the server for a word and repeats it; panics on `panic`.
    struct Echo;

    impl SandboxTask for Echo {
        fn name(&self) -> &'static str {
            "echo"
        }

        fn run(&self, payload: &[u8], server: &Arc<dyn AskServer>) -> Result<Vec<u8>, String> {
            assert_ne!(payload, b"panic");
            server.ask("word", payload)
        }
    }

    /// Output that can be read back.
    #[derive(Clone, Default)]
    struct Shared(Arc<Mutex<Vec<u8>>>);

    impl Write for Shared {
        fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
            self.0.lock().unwrap().extend_from_slice(bytes);
            Ok(bytes.len())
        }

        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }

    /// Everything the process says when the server sends `messages`, and how its work ends.
    fn conversation(messages: &[(MessageKind, &[u8])]) -> (Vec<(MessageKind, String)>, Result<(), String>) {
        let input: Vec<u8> = messages
            .iter()
            .flat_map(|(kind, body)| encode(*kind, body).unwrap())
            .collect();
        let output = Shared::default();
        let echo: Arc<dyn SandboxTask> = Arc::new(Echo);
        let end = work(
            &Server::new(Cursor::new(input), output.clone()),
            &SandboxTasks::with([echo]),
        );
        let said = output.0.lock().unwrap().clone();
        let reader = Server::new(Cursor::new(said), Vec::new());
        let mut heard = Vec::new();
        while let Some((kind, body)) = reader.receive().unwrap() {
            heard.push((kind, String::from_utf8(body).unwrap()));
        }
        (heard, end)
    }

    #[test]
    fn a_job_asks_the_server_and_returns_its_result() {
        let (heard, end) = conversation(&[
            (MessageKind::Job, b"echo 3600\npayload"),
            (MessageKind::Answer, b"hello"),
            (MessageKind::Job, b"echo 3600\nagain"),
            (MessageKind::Failure, b"no such word"),
        ]);
        assert_eq!(end, Ok(()));
        assert_eq!(
            heard,
            [
                (MessageKind::Ready, String::new()),
                (MessageKind::Question, "word\npayload".to_string()),
                (MessageKind::Done, "hello".to_string()),
                (MessageKind::Question, "word\nagain".to_string()),
                (MessageKind::Failure, "no such word".to_string()),
            ]
        );
    }

    #[test]
    fn bad_jobs_fail_and_the_process_goes_on() {
        let (heard, end) = conversation(&[
            (MessageKind::Job, b"echo 3600\npanic"),
            (MessageKind::Job, b"unknown 3600\n"),
            (MessageKind::Job, b"echo\npayload"),
            (MessageKind::Job, b"echo soon\npayload"),
        ]);
        assert_eq!(end, Ok(()));
        let reasons: Vec<&str> = heard.iter().skip(1).map(|(_, body)| body.as_str()).collect();
        assert_eq!(
            reasons,
            [
                "the task panicked",
                "there is no sandbox task `unknown`",
                "the job has no time limit",
                "the job has no time limit",
            ]
        );
    }

    #[test]
    fn anything_but_a_job_ends_the_process() {
        let (_, end) = conversation(&[(MessageKind::Answer, b"hello")]);
        assert!(end.is_err());
        let (heard, end) = conversation(&[]);
        assert_eq!((heard.len(), end), (1, Ok(())), "a closed pipe is a normal end");
    }

    #[test]
    fn a_process_without_a_sensible_memory_limit_refuses_to_work() {
        for memory in [None, Some(0), Some(MAX_MEMORY_MB + 1)] {
            assert!(serve(memory, SandboxTasks::with([])).is_err());
        }
    }
}
