//! Feature-Test: the owner learns when the queue worker or the scheduler does not run.
// @aidlc-unit installer-deploy
// @aidlc-story US-installer-deploy-docker-compose-stack
// @aidlc-adr ADR-installer-deploy-process-heartbeat-health

mod support;

use gp247_core::installer_deploy::application::heartbeat::{RecordWorkerHeartbeat, run_heartbeat};
use laravel::prelude::*;
use laravel::queue;
use support::install::{configured, install, run};

/// Status of the doctor line `name`.
async fn doctor_status(app: &Application, name: &str) -> String {
    let envelope = run(app, &["gp247:doctor"]).await;
    let rows = envelope["data"]["checks"].as_array().expect("checks").clone();
    let row = rows.iter().find(|row| row["name"] == name).expect("doctor line");
    row["status"].as_str().expect("status").to_string()
}

/// Never started: the doctor warns and the health check fails. Running: both are fine. Stopped: they say so again.
#[laravel::test(app = configured)]
async fn a_stopped_worker_or_scheduler_is_noticed(app: Application) {
    install(&app).await;
    for (process, line) in [("worker", "queue_worker"), ("scheduler", "scheduler")] {
        assert_eq!(doctor_status(&app, line).await, "warn", "{process} never started");
        assert_eq!(
            run(&app, &["gp247:health", process]).await["error"]["code"],
            "unhealthy"
        );
    }
    run_heartbeat().await.expect("heartbeat");
    for (process, line) in [("worker", "queue_worker"), ("scheduler", "scheduler")] {
        assert_eq!(doctor_status(&app, line).await, "pass", "{process} runs");
        assert_eq!(run(&app, &["gp247:health", process]).await["ok"], true);
    }
    app.travel(10.minutes());
    for (process, line) in [("worker", "queue_worker"), ("scheduler", "scheduler")] {
        assert_eq!(doctor_status(&app, line).await, "warn", "{process} stopped");
        assert_eq!(run(&app, &["gp247:health", process]).await["ok"], false);
    }
}

/// While the worker is stopped, only one sign of life waits in the queue, however often the scheduler runs.
#[laravel::test(app = configured)]
async fn heartbeats_do_not_pile_up_behind_a_stopped_worker() {
    let queue = queue::fake();
    for _ in 0..5 {
        run_heartbeat().await.expect("heartbeat");
    }
    queue.assert_pushed_times::<RecordWorkerHeartbeat>(1);
}

/// A sign of life that got lost (a queue cleared by hand) is asked for again before the worker counts as stopped.
#[laravel::test(app = configured)]
async fn a_lost_heartbeat_is_replaced(app: Application) {
    let queue = queue::fake();
    run_heartbeat().await.expect("heartbeat");
    app.travel(4.minutes());
    run_heartbeat().await.expect("heartbeat");
    queue.assert_pushed_times::<RecordWorkerHeartbeat>(2);
}
