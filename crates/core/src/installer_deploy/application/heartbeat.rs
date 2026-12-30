//! Heartbeats of the queue worker and the scheduler, kept in the shared cache.
// @aidlc-unit installer-deploy
// @aidlc-story US-installer-deploy-docker-compose-stack
// @aidlc-adr ADR-installer-deploy-process-heartbeat-health

use laravel::cache;
use laravel::prelude::*;
use laravel::queue::{Queueable, job};

use crate::installer_deploy::domain::heartbeat::Process;

/// Records that `process` is running now.
///
/// # Errors
///
/// Cache failures.
///
/// AI-DLC: unit installer-deploy · story US-installer-deploy-docker-compose-stack
pub async fn beat(process: Process) -> laravel::Result<()> {
    cache::put(process.key(), laravel::now().timestamp().as_second(), 7.days()).await
}

/// Seconds since the last heartbeat of `process`; `None` when it was not seen for a week.
///
/// # Errors
///
/// Cache failures.
pub async fn age_secs(process: Process) -> laravel::Result<Option<i64>> {
    let last = cache::get::<i64>(process.key()).await?;
    Ok(last.map(|last| laravel::now().timestamp().as_second() - last))
}

/// Queued every minute; the worker that runs it shows it is alive. Only one waits at a time, so a stopped worker does not
/// pile them up.
///
/// AI-DLC: unit installer-deploy · story US-installer-deploy-docker-compose-stack
#[derive(Debug, Queueable)]
pub struct RecordWorkerHeartbeat;

// WHY three minutes: a lost heartbeat (a queue cleared by hand) is replaced before the worker counts as stopped.
#[job(name = "core.heartbeat.worker", tries = 1, unique_for = 3.minutes())]
impl RecordWorkerHeartbeat {
    async fn handle(self) -> laravel::Result<()> {
        beat(Process::Worker).await
    }
}

/// One scheduler run: records the scheduler and asks the worker for a sign of life unless one is still waiting.
///
/// # Errors
///
/// Cache or queue failures.
///
/// AI-DLC: unit installer-deploy · story US-installer-deploy-docker-compose-stack
pub async fn run_heartbeat() -> laravel::Result<()> {
    beat(Process::Scheduler).await?;
    RecordWorkerHeartbeat.dispatch().await?;
    Ok(())
}
