//! The sandbox processes of the application: started when first needed, kept for the next job, ended and replaced when
//! a job breaks a limit. The server shares no memory with them, and waits a bounded time: for a free process, for a new
//! one to start and for the job.
// @aidlc-unit plugin-manager
// @aidlc-story US-frontend-template-dev-render-process-isolation
// @aidlc-adr ADR-frontend-template-dev-render-process-isolation

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

use tokio::sync::Semaphore;

use super::idle::IdleList;
use crate::plugin_manager::infrastructure::sandbox::child::{Child, JobEnd, Launch};

/// Jobs that may wait per process before more are refused as busy.
const QUEUE_PER_WORKER: usize = 64;
/// Longest a new process may take until it is ready.
const START_TIMEOUT: Duration = Duration::from_secs(5);
/// After a process could not be started, jobs are refused at once for this long instead of trying every time.
const START_PAUSE: Duration = Duration::from_secs(5);
/// How long a process waits for the next job of its owner before it ends.
const IDLE_TIME: Duration = Duration::from_secs(5 * 60);
/// Jobs one process does before a fresh one takes its place, so slow growth never reaches the memory limit.
const JOBS_PER_PROCESS: u32 = 1000;

/// Answers the questions of a running job, inside the caller's request: question and payload in, answer out.
pub type Answers<'a> = dyn FnMut(&str, &[u8]) -> Result<Vec<u8>, String> + Send + 'a;

/// Why a job gave no result.
///
/// AI-DLC: unit plugin-manager · story US-frontend-template-dev-render-process-isolation
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum SandboxError {
    /// Every process is working and the queue is full, or none became free in time.
    #[error("every sandbox process is busy")]
    Busy,
    /// The job used too much memory or time; its process was ended.
    #[error("the job was stopped: {0}")]
    LimitExceeded(String),
    /// The job ended with an error.
    #[error("the job failed: {0}")]
    Failed(String),
    /// No process could be started.
    #[error("no sandbox process could be started: {0}")]
    Unavailable(String),
}

/// Which processes a job uses.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Lane {
    /// Pages of the storefront.
    Pages,
    /// Checks of packages, which may take long: they never take a process away from the storefront.
    Checks,
}

/// A piece of work for a sandbox process.
///
/// AI-DLC: unit plugin-manager · story US-frontend-template-dev-render-process-isolation
#[derive(Debug, Clone, Copy)]
pub struct SandboxJob<'a> {
    lane: Lane,
    owner: &'a str,
    task: &'a str,
    payload: &'a [u8],
    timeout: Duration,
}

impl<'a> SandboxJob<'a> {
    /// A page a visitor waits for. `owner` names the packages whose views it renders: a process works for one owner
    /// only, so what one package leaves in memory never breaks the page of another.
    pub fn page(owner: &'a str, task: &'a str, payload: &'a [u8], timeout: Duration) -> Self {
        Self {
            lane: Lane::Pages,
            owner,
            task,
            payload,
            timeout,
        }
    }

    /// The check of a package.
    pub fn check(task: &'a str, payload: &'a [u8], timeout: Duration) -> Self {
        Self {
            lane: Lane::Checks,
            ..Self::page("", task, payload, timeout)
        }
    }
}

/// The processes of one lane.
#[derive(Debug)]
struct Workers {
    count: usize,
    jobs_per_process: u32,
    slots: Semaphore,
    waiting: AtomicUsize,
    idle: IdleList<Child>,
}

/// Counts a waiting job until it is dropped, so a caller that goes away is no longer counted.
struct Waiting<'a>(&'a AtomicUsize);

impl Drop for Waiting<'_> {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::Relaxed);
    }
}

impl Workers {
    fn new(count: usize, jobs_per_process: u32) -> Self {
        Self {
            count,
            jobs_per_process,
            slots: Semaphore::new(count),
            waiting: AtomicUsize::new(0),
            idle: IdleList::new(IDLE_TIME),
        }
    }

    /// The right to use one process, waiting at most `timeout` for it.
    async fn slot(&self, timeout: Duration) -> Result<tokio::sync::SemaphorePermit<'_>, SandboxError> {
        if let Ok(permit) = self.slots.try_acquire() {
            return Ok(permit);
        }
        let before = self.waiting.fetch_add(1, Ordering::Relaxed);
        let _waiting = Waiting(&self.waiting);
        if before >= self.count.saturating_mul(QUEUE_PER_WORKER) {
            return Err(SandboxError::Busy);
        }
        match tokio::time::timeout(timeout, self.slots.acquire()).await {
            Ok(Ok(permit)) => Ok(permit),
            _ => Err(SandboxError::Busy),
        }
    }

    /// Ends processes idle for other owners, so that with a new one there are never more than allowed.
    fn make_room(&self) {
        // WHY this many: each slot in use holds a process, the caller's own included.
        self.idle.shrink_to(self.slots.available_permits());
    }

    /// Keeps `child` for the next job of `owner`, unless it did its share.
    fn give_back(&self, owner: &str, child: Child) {
        if child.jobs() < self.jobs_per_process {
            self.idle.put(owner, child);
        }
    }
}

/// Where jobs run.
enum Runner {
    /// In processes started like this.
    Processes(Launch),
    /// Nowhere: this system has no limits to give a process.
    Nowhere(String),
    /// In this process, for tests of crates that have no application binary to start.
    #[cfg(feature = "testing")]
    InProcess(super::SandboxTasks),
}

/// Runs jobs in sandbox processes; one per application.
///
/// AI-DLC: unit plugin-manager · story US-frontend-template-dev-render-process-isolation
pub struct SandboxPool {
    runner: Runner,
    pages: Workers,
    checks: Workers,
    /// When a process last could not be started, and why.
    failed_start: Mutex<Option<(Instant, String)>>,
}

impl std::fmt::Debug for SandboxPool {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SandboxPool")
            .field("workers", &self.pages.count)
            .finish_non_exhaustive()
    }
}

impl SandboxPool {
    fn with_runner(runner: Runner, workers: usize) -> Self {
        let workers = if workers == 0 {
            std::thread::available_parallelism().map_or(2, usize::from)
        } else {
            workers
        };
        Self {
            runner,
            pages: Workers::new(workers, JOBS_PER_PROCESS),
            // WHY one job each: packages are checked rarely, an idle process would hold its memory all the time.
            checks: Workers::new(1, 1),
            failed_start: Mutex::default(),
        }
    }

    /// A pool of `workers` processes (`0` = one per CPU) started with `launch`; an error of `launch` answers every job.
    pub fn new(launch: Result<Launch, String>, workers: usize) -> Self {
        let runner = match launch {
            Ok(launch) => Runner::Processes(launch),
            Err(reason) => Runner::Nowhere(reason),
        };
        Self::with_runner(runner, workers)
    }

    /// A pool that runs `tasks` inside this process. No limit of memory applies: only for tests with harmless views.
    #[cfg(feature = "testing")]
    pub fn in_process(tasks: super::SandboxTasks, workers: usize) -> Self {
        Self::with_runner(Runner::InProcess(tasks), workers)
    }

    /// Pages that hold a process now, for tests that act while a page renders.
    ///
    /// AI-DLC: unit plugin-manager · story US-frontend-template-dev-render-process-isolation
    #[cfg(feature = "testing")]
    pub fn pages_at_work(&self) -> usize {
        self.pages.count.saturating_sub(self.pages.slots.available_permits())
    }

    /// Runs `job`; `answers` answers its questions on the caller's task, inside the caller's request.
    ///
    /// # Errors
    ///
    /// [`SandboxError`].
    ///
    /// AI-DLC: unit plugin-manager · story US-frontend-template-dev-render-process-isolation
    pub async fn run(&self, job: SandboxJob<'_>, answers: &mut Answers<'_>) -> Result<Vec<u8>, SandboxError> {
        let workers = match job.lane {
            Lane::Pages => &self.pages,
            Lane::Checks => &self.checks,
        };
        let launch = match &self.runner {
            Runner::Processes(launch) => launch,
            Runner::Nowhere(reason) => return Err(SandboxError::Unavailable(reason.clone())),
            #[cfg(feature = "testing")]
            Runner::InProcess(tasks) => {
                let _slot = workers.slot(job.timeout).await?;
                return in_process::run(tasks.clone(), job.task, job.payload, job.timeout, answers).await;
            }
        };
        let _slot = workers.slot(job.timeout).await?;
        let mut child = match workers.idle.take(job.owner, Child::is_running) {
            Some(child) => child,
            None => {
                workers.make_room();
                self.start(launch).await?
            }
        };
        // WHY dropped children are ended: a caller that goes away leaves a process with a job nobody waits for.
        let end = tokio::time::timeout(job.timeout, child.run(job.task, job.payload, job.timeout, answers)).await;
        match end {
            Ok(JobEnd::Done(result)) => {
                workers.give_back(job.owner, child);
                Ok(result)
            }
            Ok(JobEnd::Failed(reason)) => {
                workers.give_back(job.owner, child);
                Err(SandboxError::Failed(reason))
            }
            Ok(JobEnd::Gone(reason)) => {
                let exit = child.stop().await;
                Err(SandboxError::LimitExceeded(format!("{reason} ({exit})")))
            }
            Err(_) => {
                child.stop().await;
                let seconds = job.timeout.as_secs_f32();
                Err(SandboxError::LimitExceeded(format!("not finished after {seconds} s")))
            }
        }
    }

    /// Starts a process and waits until its limits are in place.
    async fn start(&self, launch: &Launch) -> Result<Child, SandboxError> {
        if let Some((at, reason)) = &*self.failed_start()
            && at.elapsed() < START_PAUSE
        {
            return Err(SandboxError::Unavailable(reason.clone()));
        }
        let reason = match tokio::time::timeout(START_TIMEOUT, Child::start(launch)).await {
            Ok(Ok(child)) => return Ok(child),
            Ok(Err(reason)) => reason,
            Err(_) => "the process did not become ready".to_string(),
        };
        *self.failed_start() = Some((Instant::now(), reason.clone()));
        Err(SandboxError::Unavailable(reason))
    }

    fn failed_start(&self) -> std::sync::MutexGuard<'_, Option<(Instant, String)>> {
        self.failed_start.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// Runs tasks inside the test process, over the same questions and answers as a sandbox process.
#[cfg(feature = "testing")]
mod in_process {
    use std::sync::{Arc, mpsc};
    use std::time::Duration;

    use super::super::{AskServer, SandboxTasks};
    use super::{Answers, SandboxError};
    use crate::plugin_manager::domain::sandbox::STACK_BYTES;

    /// What the task thread sends.
    enum Event {
        Question(String, Vec<u8>, mpsc::Sender<Result<Vec<u8>, String>>),
        End(Result<Vec<u8>, String>),
    }

    /// The server, reached through a channel.
    struct Channel(tokio::sync::mpsc::UnboundedSender<Event>);

    impl AskServer for Channel {
        fn ask(&self, question: &str, payload: &[u8]) -> Result<Vec<u8>, String> {
            let (reply, answer) = mpsc::channel();
            let event = Event::Question(question.to_string(), payload.to_vec(), reply);
            self.0.send(event).map_err(|_| "the server is gone".to_string())?;
            answer.recv().map_err(|_| "the server is gone".to_string())?
        }
    }

    /// Runs `task` of `tasks` on a thread of its own.
    pub async fn run(
        tasks: SandboxTasks,
        task: &str,
        payload: &[u8],
        timeout: Duration,
        answers: &mut Answers<'_>,
    ) -> Result<Vec<u8>, SandboxError> {
        let (events, mut inbox) = tokio::sync::mpsc::unbounded_channel();
        let (task, payload) = (task.to_string(), payload.to_vec());
        std::thread::Builder::new()
            .stack_size(STACK_BYTES)
            .spawn(move || {
                let server: Arc<dyn AskServer> = Arc::new(Channel(events.clone()));
                let result = tasks.run(&task, &payload, &server);
                // WHY ignored: a closed inbox only means nobody waits any more.
                let _ = events.send(Event::End(result));
            })
            .map_err(|error| SandboxError::Unavailable(error.to_string()))?;
        let work = async {
            while let Some(event) = inbox.recv().await {
                match event {
                    Event::End(result) => return result.map_err(SandboxError::Failed),
                    Event::Question(question, payload, reply) => {
                        // WHY ignored: as above.
                        let _ = reply.send(answers(&question, &payload));
                    }
                }
            }
            Err(SandboxError::LimitExceeded("the task thread ended".to_string()))
        };
        tokio::time::timeout(timeout, work)
            .await
            .unwrap_or_else(|_| Err(SandboxError::LimitExceeded("not finished in time".to_string())))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Installed views may only run inside the server in tests: every line that makes it possible is compiled with the
    /// `testing` feature alone, which release binaries never have.
    #[test]
    fn running_tasks_inside_the_server_exists_only_for_tests() {
        let lines: Vec<&str> = include_str!("pool.rs")
            .lines()
            .take_while(|line| *line != "#[cfg(test)]")
            .map(str::trim)
            .collect();
        let gate = "#[cfg(feature = \"testing\")]";
        let entries = [
            "InProcess(",
            "Runner::InProcess(tasks) => {",
            "pub fn in_process(",
            "mod in_process {",
        ];
        for entry in entries {
            let at = lines
                .iter()
                .position(|line| line.starts_with(entry))
                .unwrap_or_else(|| panic!("`{entry}` moved: update this test"));
            assert_eq!(lines[at - 1], gate, "`{entry}` must stay behind the testing feature");
        }
    }

    #[tokio::test]
    async fn a_system_without_limits_refuses_every_job() {
        let pool = SandboxPool::new(Err("no limits here".to_string()), 2);
        let job = SandboxJob::page("a", "render", b"", Duration::from_secs(1));
        let end = pool.run(job, &mut |_, _| Ok(Vec::new())).await;
        assert_eq!(end, Err(SandboxError::Unavailable("no limits here".to_string())));
        assert!(format!("{pool:?}").contains("workers: 2"));
    }

    #[tokio::test]
    async fn a_full_queue_answers_busy_at_once_and_a_wait_ends_in_time() {
        let workers = Workers::new(1, 1);
        let held = workers.slot(Duration::from_secs(1)).await.expect("free");
        let late = workers.slot(Duration::from_millis(20)).await;
        assert_eq!(late.err(), Some(SandboxError::Busy), "nobody gave the process back");
        assert_eq!(
            workers.waiting.load(Ordering::Relaxed),
            0,
            "a caller that left is not counted"
        );
        workers.waiting.store(QUEUE_PER_WORKER, Ordering::Relaxed);
        let refused = workers.slot(Duration::from_secs(60)).await;
        assert_eq!(refused.err(), Some(SandboxError::Busy));
        workers.waiting.store(0, Ordering::Relaxed);
        drop(held);
        assert!(workers.slot(Duration::from_secs(1)).await.is_ok());
    }
}
