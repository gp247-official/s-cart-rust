// The five tables of the framework's durable workflows (runs, steps, waits, resumes, attributes); the order status
// side effects of the shop run on them (ADR-shop-admin-order-status-durable-workflow decision 5).
// Only creates tables. Undoing it drops them and loses every workflow run still waiting or retrying.
laravel::workflow::tables!();
