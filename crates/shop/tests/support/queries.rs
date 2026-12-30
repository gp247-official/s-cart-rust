//! What the Feature-Tests about speed look at: the queries a page runs on a table, and how PostgreSQL answers them.

use std::sync::{Arc, Mutex};

use laravel::db::{self, AssertSqlSafe};

/// The queries that read rows of one table, since it began to listen.
#[derive(Clone)]
pub struct Heard {
    from: String,
    queries: Arc<Mutex<Vec<String>>>,
}

impl Heard {
    /// Listens to the queries that select from `table`.
    pub fn on(table: &str) -> Self {
        let heard = Self {
            from: format!(" from \"{table}\""),
            queries: Arc::default(),
        };
        let listener = heard.clone();
        db::listen(move |query| {
            if query.sql.starts_with("select ") && query.sql.contains(&listener.from) {
                listener.queries.lock().expect("queries").push(query.sql.clone());
            }
        });
        heard
    }

    /// Takes the queries heard so far: those that count, and the others.
    pub fn take(&self) -> (Vec<String>, Vec<String>) {
        std::mem::take(&mut *self.queries.lock().expect("queries"))
            .into_iter()
            .partition(|sql| sql.contains("count(*)"))
    }
}

/// How PostgreSQL runs `sql`, whatever its values are, on a table too large to be read whole. Asked once in a test.
pub async fn plan(sql: &str) -> String {
    let database = db::default_connection().expect("the test database");
    let values = (1..).take_while(|number| sql.contains(&format!("${number}")));
    let nothing = values.map(|_| "NULL").collect::<Vec<_>>().join(", ");
    let execute = if nothing.is_empty() {
        "EXPLAIN EXECUTE asked".to_string()
    } else {
        format!("EXPLAIN EXECUTE asked({nothing})")
    };
    let settings = "SET LOCAL enable_seqscan = off; SET LOCAL enable_bitmapscan = off;
                    SET LOCAL plan_cache_mode = force_generic_plan";
    database
        // gp247-sql-safe: the text is a query the application has just run, without its values.
        .query(AssertSqlSafe(format!("{settings}; PREPARE asked AS {sql}")))
        .unprepared()
        .await
        .expect("prepared");
    let lines: Vec<String> = database
        // gp247-sql-safe: the word NULL, as often as the query takes a value.
        .query(AssertSqlSafe(execute))
        .select_as()
        .await
        .expect("plan");
    lines.join("\n")
}
