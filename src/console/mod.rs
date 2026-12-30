mod inspire;

use laravel::schedule::{self, Schedule};

#[schedule::tasks]
fn schedule(schedule: &mut Schedule) {
    // WHY: a worker crash or a cleared queue can strand a workflow run; recover requeues it, prune keeps the tables small
    // (order status side effects — ADR-shop-admin-order-status-durable-workflow).
    schedule.command("workflow:recover").every_five_minutes();
    schedule.command("workflow:prune").daily();
    // Failed jobs are kept a week for the owner to look at and retry.
    schedule.command("queue:flush --hours=168").daily();
}
