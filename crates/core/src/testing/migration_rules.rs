//! Rules a migration follows so that a site can be updated while it is open and go back to the version before
//! (ADR-installer-deploy-destructive-migration-gate).
//!
//! The rules read the source of the migration, so they are a safety net for what an author forgot, not a proof: SQL put
//! together in an unusual way can slip through, and the review of a migration still matters.
// @aidlc-unit installer-deploy
// @aidlc-story US-installer-deploy-zero-downtime-upgrade
// @aidlc-adr ADR-installer-deploy-destructive-migration-gate

/// Calls of the framework's schema and query builders that lose data or that the version before may not survive.
/// `.drop_` and `.rename_` cover every column, key and constraint; only indexes that are not unique may go freely.
const BREAKING_CALLS: [&str; 8] = [
    ".drop(",
    ".drop_",
    ".rename(",
    ".rename_",
    ".change()",
    ".truncate(",
    ".delete()",
    ".update(",
];
/// Calls that start like a breaking one and change no data.
const HARMLESS_CALLS: [&str; 2] = [".drop_index(", ".rename_index("];
/// Lines of `alter` that make the database refuse what the version before still writes.
const NEW_RULES: [&str; 4] = ["table.unique(", "table.foreign(", "table.check(", "table.primary("];
/// Lines of `alter` that add no column, or columns that may be empty.
const NO_REQUIRED_COLUMN: [&str; 14] = [
    ".nullable()",
    ".default(",
    ".use_current()",
    ".stored_as(",
    ".virtual_as(",
    ".change()",
    "table.drop_",
    "table.rename_",
    "table.index(",
    "table.vector_index(",
    "table.timestamps()",
    "table.soft_deletes()",
    "table.remember_token()",
    "table.nullable_",
];
/// What may be done to an existing column without anybody noticing.
const HARMLESS_COLUMN_CHANGES: [&str; 3] = ["DROP NOT NULL", "SET DEFAULT", "SET STATISTICS"];
/// Words before `UPDATE` that make it part of another statement.
const NOT_AN_UPDATE: [&str; 7] = ["ON", "FOR", "DO", "OR", "BEFORE", "AFTER", "OF"];

/// Source split into code and text: comments are gone, and every string literal stands apart.
struct Source {
    /// The code without white space; a literal is replaced by `"<number>"`, its position in `texts`.
    code: String,
    /// The string literals, as written.
    texts: Vec<String>,
}

impl Source {
    fn read(source: &str) -> Self {
        let chars: Vec<char> = source.chars().collect();
        let (mut code, mut texts, mut at) = (String::new(), Vec::new(), 0);
        while at < chars.len() {
            let rest = &chars[at..];
            if rest.starts_with(&['/', '/']) {
                at += rest.iter().position(|c| *c == '\n').unwrap_or(rest.len());
            } else if rest.starts_with(&['/', '*']) {
                let end = rest.windows(2).skip(2).position(|pair| pair == ['*', '/']);
                at += end.map_or(rest.len(), |end| end + 4);
            } else if let Some((text, length)) = literal(rest) {
                code.push_str(&format!("\"{}\"", texts.len()));
                texts.push(text);
                at += length;
            } else {
                if !rest[0].is_whitespace() {
                    code.push(rest[0]);
                }
                at += 1;
            }
        }
        Self { code, texts }
    }

    /// The literal that follows each `call` in the code, such as the table of `.alter(`.
    fn arguments<'a>(&'a self, call: &'a str) -> impl Iterator<Item = &'a str> + 'a {
        self.code.match_indices(call).filter_map(move |(at, _)| {
            let number = self.code[at + call.len()..].strip_prefix('"')?.split('"').next()?;
            self.texts.get(number.parse::<usize>().ok()?).map(String::as_str)
        })
    }

    /// The code inside the brackets that follow each `call`.
    fn bodies<'a>(&'a self, call: &'a str) -> impl Iterator<Item = &'a str> + 'a {
        self.code.match_indices(call).map(move |(at, _)| {
            let rest = &self.code[at + call.len()..];
            let mut depth = 1_usize;
            let end = rest.find(|c| {
                depth = match c {
                    '(' => depth + 1,
                    ')' => depth - 1,
                    _ => depth,
                };
                depth == 0
            });
            &rest[..end.unwrap_or(rest.len())]
        })
    }
}

/// The string literal `chars` starts with, and its length in the source.
fn literal(chars: &[char]) -> Option<(String, usize)> {
    let hashes = match chars {
        ['r', rest @ ..] => rest.iter().take_while(|c| **c == '#').count(),
        _ => 0,
    };
    let raw = chars[0] == 'r';
    let open = usize::from(raw) + hashes;
    if chars.get(open) != Some(&'"') {
        return None;
    }
    let (mut text, mut at) = (String::new(), open + 1);
    while at < chars.len() {
        match chars[at] {
            '\\' if !raw => {
                text.push(chars.get(at + 1).copied().unwrap_or(' '));
                at += 2;
            }
            '"' if chars[at + 1..].iter().take_while(|c| **c == '#').count() >= hashes => {
                return Some((text, at + 1 + hashes));
            }
            other => {
                text.push(other);
                at += 1;
            }
        }
    }
    Some((text, chars.len()))
}

/// `sql` in capitals, without quotes, with single spaces, also around brackets.
fn plain(sql: &str) -> String {
    let words: Vec<String> = sql
        .replace('"', "")
        .replace('(', " ( ")
        .replace(')', " ) ")
        .split_whitespace()
        .map(str::to_uppercase)
        .collect();
    format!("{} ", words.join(" "))
}

/// `sql` after the word that follows `phrase` (a table, an index), with that word; `IF EXISTS` and the like are left out.
fn named<'a>(sql: &'a str, phrase: &str) -> Option<(&'a str, &'a str)> {
    let mut rest = &sql[sql.find(phrase)? + phrase.len()..];
    loop {
        let (word, after) = rest.trim_start().split_once(' ')?;
        if !["IF", "NOT", "EXISTS", "ONLY", "CONCURRENTLY"].contains(&word) {
            return Some((word.trim_end_matches([',', ';']), after));
        }
        rest = after;
    }
}

/// The parts of `list` between the commas that are not inside brackets.
fn parts(list: &str) -> Vec<&str> {
    let mut depth = 0_i32;
    list.split(|c| {
        depth += match c {
            '(' => 1,
            ')' => -1,
            _ => 0,
        };
        c == ',' && depth == 0
    })
    .map(str::trim)
    .collect()
}

/// What one action of `ALTER TABLE` does that the version before may not survive.
fn breaking_action(action: &str) -> Option<String> {
    let first: Vec<&str> = action.split(' ').take(2).collect();
    match first[..] {
        ["DROP" | "RENAME", ..] => Some(format!("ALTER TABLE … {}", first.join(" "))),
        ["ALTER", ..] if !HARMLESS_COLUMN_CHANGES.iter().any(|change| action.contains(change)) => {
            Some("ALTER COLUMN".into())
        }
        [
            "ADD",
            "CONSTRAINT" | "UNIQUE" | "CHECK" | "FOREIGN" | "PRIMARY" | "EXCLUDE",
        ] => Some("a new rule for existing rows and for the version before".into()),
        ["ADD", ..] if action.contains("NOT NULL") && !action.contains("DEFAULT") && !action.contains("GENERATED") => {
            Some("a required column without a default".into())
        }
        _ => None,
    }
}

/// What `sql` does that the version before may not survive.
fn breaking_sql(sql: &str, created: &[String]) -> Option<String> {
    let new = |table: &str| created.iter().any(|name| name == table);
    for lost in [
        "DROP TABLE ",
        "DROP SCHEMA ",
        "DROP VIEW ",
        "DROP TYPE ",
        "DELETE FROM ",
    ] {
        if sql.contains(lost) {
            return Some(lost.trim().to_string());
        }
    }
    let words: Vec<&str> = sql.split(' ').collect();
    if words.contains(&"TRUNCATE") {
        return Some("TRUNCATE".into());
    }
    let updates = words.iter().enumerate().any(|(at, word)| {
        *word == "UPDATE"
            && at
                .checked_sub(1)
                .is_none_or(|before| !NOT_AN_UPDATE.contains(&words[before]))
    });
    if updates && words.contains(&"SET") {
        return Some("UPDATE".into());
    }
    // WHY by its name: nothing else tells whether the index kept values unique, which the version before may rely on.
    // `CONCURRENTLY` clears what a failed run left before the index is built again.
    if let Some((index, _)) = named(sql, "DROP INDEX ")
        && !sql.contains("CONCURRENTLY")
        && ["UNIQ", "_UQ"].iter().any(|mark| index.contains(mark))
    {
        return Some(format!("DROP INDEX {index}"));
    }
    if sql.contains("CREATE UNIQUE INDEX") && named(sql, " ON ").is_some_and(|(table, _)| !new(table)) {
        return Some("CREATE UNIQUE INDEX on a table in use".into());
    }
    let (table, actions) = named(sql, "ALTER TABLE ")?;
    if new(table) {
        return None;
    }
    parts(actions).into_iter().find_map(breaking_action)
}

/// What is wrong with the migration whose source is `source`, one line each; empty when it follows the rules.
///
/// Parameters: `declared` — whether a crate declares it with
/// [`breaking_migrations`](crate::installer_deploy::application::breaking::breaking_migrations).
///
/// AI-DLC: unit installer-deploy · story US-installer-deploy-zero-downtime-upgrade
pub fn problems(source: &str, declared: bool) -> Vec<String> {
    let source = Source::read(source);
    let statements: Vec<String> = source.texts.iter().map(|text| plain(text)).collect();
    let created: Vec<String> = statements
        .iter()
        .filter_map(|sql| named(sql, "CREATE TABLE ").map(|(table, _)| table.to_string()))
        .chain(source.arguments(".create(").map(str::to_uppercase))
        .collect();
    let in_use = |table: &str| !created.iter().any(|name| name == table);
    let altered: Vec<&str> = source
        .bodies(".alter(")
        .flat_map(|body| body.split(';'))
        .filter_map(|line| line.find("table.").map(|at| &line[at..]))
        .collect();

    let mut breaking: Vec<String> = statements
        .iter()
        .filter_map(|sql| breaking_sql(sql, &created))
        .collect();
    let calls = HARMLESS_CALLS
        .iter()
        .fold(source.code.clone(), |code, call| code.replace(call, ""));
    breaking.extend(
        BREAKING_CALLS
            .iter()
            .filter(|call| calls.contains(*call))
            .map(ToString::to_string),
    );
    breaking.extend(altered.iter().filter_map(|line| {
        if NEW_RULES.iter().any(|rule| line.starts_with(rule)) {
            Some(format!(
                "a new rule for existing rows and for the version before: {line}"
            ))
        } else if NO_REQUIRED_COLUMN.iter().any(|part| line.contains(part)) {
            None
        } else {
            Some(format!("a required column without a default: {line}"))
        }
    }));
    let mut problems = Vec::new();
    if !declared {
        problems.extend(breaking.iter().map(|what| {
            format!("{what}: declare it with `breaking_migrations(config).add(name, what is lost)`, or do it one version later")
        }));
    }

    let builds_index = |line: &&str| line.contains(".index(") || line.contains("table.unique(");
    let blocking_index = statements.iter().any(|sql| {
        (sql.contains("CREATE INDEX ") || sql.contains("CREATE UNIQUE INDEX "))
            && !sql.contains("CONCURRENTLY")
            && named(sql, " ON ").is_some_and(|(table, _)| in_use(table))
    }) || altered
        .iter()
        .any(|line| builds_index(line) && !line.contains(".online()"));
    if blocking_index {
        problems.push(
            "an index on a table in use blocks every write until it is built: use `schema::add_index` or `.online()`"
                .into(),
        );
    }

    let waits_for_a_lock = BREAKING_CALLS.iter().any(|call| calls.contains(call))
        || statements
            .iter()
            .any(|sql| !sql.contains("CONCURRENTLY") && breaking_sql(sql, &created).is_some())
        || blocking_index
        || statements
            .iter()
            .any(|sql| named(sql, "ALTER TABLE ").is_some_and(|(table, _)| in_use(table)))
        || altered.iter().any(|line| !line.contains(".online()"));
    if waits_for_a_lock && !limits_the_wait(&source, &statements) {
        problems.push(
            "changes a table in use without a limit on the wait: call `limit_lock_wait(tx)` first, or set `lock_timeout` \
             when the migration has no transaction"
                .into(),
        );
    }
    problems
}

/// Whether the wait for a lock is limited before the first statement runs.
fn limits_the_wait(source: &Source, statements: &[String]) -> bool {
    let Some((_, function)) = source.code.split_once("fnmigrate(") else {
        return false;
    };
    let Some((parameters, body)) = function.split_once('{') else {
        return false;
    };
    if !parameters.contains("Transaction") {
        // An online index needs no limit; the caller asks only when there is something else.
        return statements.iter().any(|sql| sql.contains("LOCK_TIMEOUT"));
    }
    let first = [".query(", ".schema(", "query!(", "apply_statements(", "db::"]
        .iter()
        .filter_map(|call| body.find(call))
        .min();
    body.find("limit_lock_wait(")
        .is_some_and(|limit| first.is_none_or(|first| limit < first))
}

#[cfg(test)]
mod tests {
    use super::problems;

    /// A migration that runs `body` in a transaction, with the lock limit.
    fn migration(body: &str) -> String {
        format!(
            "pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {{\n limit_lock_wait(tx).await?;\n {body}\n}}"
        )
    }

    /// Whether undeclared `body` is reported, and nothing is once it is declared.
    fn must_be_declared(body: &str) -> bool {
        let source = migration(body);
        !problems(&source, false).is_empty() && problems(&source, true).is_empty()
    }

    #[test]
    fn sql_that_loses_data_must_be_declared() {
        for sql in [
            r#"DROP TABLE IF EXISTS "orders""#,
            r#"alter table orders  drop   column "note""#,
            r#"ALTER TABLE "orders" RENAME COLUMN "a" TO "b""#,
            r#"ALTER TABLE orders ALTER COLUMN total TYPE integer"#,
            r#"ALTER TABLE orders ALTER COLUMN total SET NOT NULL"#,
            r#"ALTER TABLE orders ADD COLUMN "kind" text NOT NULL"#,
            r#"DELETE FROM "orders" WHERE total = 0"#,
            r#"UPDATE "orders" SET total = 0 WHERE total IS NULL"#,
            "TRUNCATE orders",
            r#"DROP INDEX "orders_code_unique""#,
            "ALTER TABLE orders DROP note",
            "ALTER TABLE orders ALTER a TYPE numeric(15,2), ALTER COLUMN b SET DEFAULT 0",
            "ALTER TABLE orders ADD COLUMN a numeric(15,2), DROP COLUMN b",
            "ALTER TABLE orders RENAME a TO b",
            "ALTER TABLE orders ADD CONSTRAINT positive CHECK (total >= 0)",
        ] {
            assert!(
                must_be_declared(&format!("tx.query(r##\"{sql}\"##).statement().await")),
                "{sql}"
            );
        }
    }

    #[test]
    fn builder_calls_that_lose_data_must_be_declared() {
        for call in [
            "table.drop_column(\"note\");",
            "table.string(\"id\").nullable().change();",
            "table.rename_column(\"a\", \"b\");",
            "table.string(\"kind\");",
            "table.drop_constrained_foreign_id(\"author_id\");",
            "table.drop_timestamps();",
            "table.drop_soft_deletes();",
            "table.foreign(\"author_id\").references(\"id\").on(\"authors\");",
        ] {
            let body = format!("tx.schema().alter(\"orders\", |table| {{ {call} }}).await");
            assert!(must_be_declared(&body), "{call}");
        }
        assert!(must_be_declared("tx.schema().drop_if_exists(\"drafts\").await"));
        assert!(must_be_declared("db::table(\"orders\").filter(old).delete().await"));
        assert!(must_be_declared(
            "db::table(\"orders\").filter(old).update(values! { total: 0 }).await"
        ));
    }

    #[test]
    fn adding_is_free() {
        for body in [
            r##"tx.query(r#"ALTER TABLE "orders" ADD COLUMN IF NOT EXISTS "note" text"#).statement().await"##,
            r##"tx.query("ALTER TABLE orders ADD COLUMN kind text NOT NULL DEFAULT ''").statement().await"##,
            r##"tx.query("ALTER TABLE orders ALTER COLUMN note DROP NOT NULL").statement().await"##,
            r##"tx.query("INSERT INTO kinds (id) VALUES (1) ON CONFLICT (id) DO UPDATE SET n = 1").statement().await"##,
            r##"tx.schema().alter("orders", |table| { table.string("note").nullable(); table.integer("n").default(0); }).await"##,
            r##"tx.schema().alter("orders", |table| { table.timestamps(); table.soft_deletes(); table.drop_index("orders_n"); }).await"##,
            r##"tx.query("ALTER TABLE orders ADD COLUMN last_update text, ADD COLUMN \"set\" text").statement().await"##,
            r##"tx.query("DROP INDEX orders_note_index").statement().await"##,
        ] {
            assert_eq!(problems(&migration(body), false), [""; 0], "{body}");
        }
    }

    #[test]
    fn a_new_table_needs_nothing() {
        let sql = r##"
            //! Undoing it means DROP TABLE new, which loses it.
            const STATEMENTS: &[&str] = &[
                r#"CREATE TABLE IF NOT EXISTS "new" ("id" bigint NOT NULL, "order_id" bigint REFERENCES o ON DELETE CASCADE)"#,
                r#"CREATE UNIQUE INDEX IF NOT EXISTS "new_unique" ON "new" ("id")"#,
            ];
            /* DELETE FROM old */
            pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> { apply_statements(tx, STATEMENTS).await }"##;
        assert_eq!(problems(sql, false), [""; 0]);
        let builder = r##"pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
            tx.schema().create("new", |table| { table.id(); table.string("code").unique(); }).await }"##;
        assert_eq!(problems(builder, false), [""; 0]);
    }

    #[test]
    fn changing_a_table_in_use_limits_the_wait() {
        let source = r##"pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
            tx.query("ALTER TABLE orders ADD COLUMN note text").statement().await }"##;
        let found = problems(source, false);
        assert_eq!(found.len(), 1);
        assert!(found[0].contains("limit_lock_wait"), "{found:?}");

        let late = r##"pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
            tx.query("ALTER TABLE orders ADD COLUMN note text").statement().await?; limit_lock_wait(tx).await }"##;
        assert_eq!(problems(late, false).len(), 1, "too late");

        let alone = |limit: &str| {
            format!(
                "pub async fn migrate(db: &Connection) -> laravel::Result<()> {{ {limit}
                db.query(\"ALTER TABLE orders ADD COLUMN note text\").statement().await }}"
            )
        };
        assert_eq!(problems(&alone(""), false).len(), 1);
        let limited = alone("db.query(\"SET lock_timeout = '5s'\").statement().await?;");
        assert_eq!(problems(&limited, false), [""; 0]);
    }

    #[test]
    fn an_index_on_a_table_in_use_is_built_online() {
        let blocking = migration(r##"tx.query("CREATE INDEX orders_note ON orders (note)").statement().await"##);
        assert!(problems(&blocking, false)[0].contains(".online()"));
        let online = r##"pub async fn migrate(db: &Connection) -> laravel::Result<()> {
            db.query("DROP INDEX CONCURRENTLY IF EXISTS orders_note").statement().await?;
            db.schema().alter("orders", |table| { table.index("note").online(); }).await }"##;
        assert_eq!(problems(online, false), [""; 0]);
    }

    #[test]
    fn a_unique_index_on_a_table_in_use_is_declared() {
        // The version before may still write what the index refuses.
        let source = r##"pub async fn migrate(db: &Connection) -> laravel::Result<()> {
            db.query("CREATE UNIQUE INDEX CONCURRENTLY o ON orders (code)").statement().await }"##;
        assert_eq!(problems(source, false).len(), 1);
        assert!(!problems(source, false)[0].is_empty());
        let builder = r##"pub async fn migrate(db: &Connection) -> laravel::Result<()> {
            db.schema().alter("orders", |table| { table.unique("code").online(); }).await }"##;
        assert!(
            problems(builder, false)
                .iter()
                .any(|problem| problem.contains("a new rule"))
        );
    }
}
