//! The keyword search every admin list shares: the condition a list adds to its query for the search box.
// @aidlc-unit admin-shell
// @aidlc-story US-UI-002
// @aidlc-adr ADR-compat-foundation-framework-first

use laravel::db::{self, col};

use crate::admin_shell::domain::list_query::{ListQuery, ListSpec};

/// Keeps the rows that contain the keyword of `query` in any searchable column of `spec`; `None` (no filter) when
/// nothing was typed.
///
/// A list without a searchable column is not filtered: its keyword has nothing to match.
///
/// AI-DLC: unit admin-shell · story US-UI-002
pub fn keyword_filter(spec: &ListSpec, query: &ListQuery) -> Option<db::Condition> {
    db::any_present(
        spec.search_columns()
            .map(|column| col(column.key).contains_if_some(&query.keyword)),
    )
}

#[cfg(test)]
mod tests {
    use laravel::config::database::{ConnectionConfig, Database};
    use laravel::db::DatabaseManager;

    use super::*;
    use crate::admin_shell::domain::list_query::{ListColumn, SortDir};

    /// A column of a list.
    const fn column(key: &'static str, searchable: bool) -> ListColumn {
        ListColumn {
            key,
            label: key,
            sortable: true,
            searchable,
        }
    }

    /// A list of `columns`.
    const fn list(columns: &'static [ListColumn]) -> ListSpec {
        ListSpec {
            columns,
            default_sort: "name",
            default_dir: SortDir::Asc,
        }
    }

    const ONE: ListSpec = list(&[column("name", true), column("sort", false)]);
    const TWO: ListSpec = list(&[column("name", true), column("sort", false), column("alias", true)]);

    /// List state searching for `keyword`.
    fn query(keyword: Option<&str>) -> ListQuery {
        ListQuery {
            keyword: keyword.map(str::to_string),
            sort: "name",
            dir: SortDir::Asc,
            page: 1,
            per_page: 20,
        }
    }

    /// The query lists ran before [`keyword_filter`], written with `when_some` and `db::any`.
    fn spelled_out(rows: db::Builder, spec: &ListSpec, query: &ListQuery) -> db::Builder {
        rows.when_some(query.keyword.clone(), |rows, keyword| {
            rows.filter(db::any(spec.search_columns().map(|c| col(c.key).contains(&keyword))))
        })
    }

    #[laravel::test]
    async fn the_filter_is_the_query_the_lists_ran_before() {
        // WHY a connection nobody opens: compiling a query needs its driver, not a server.
        let connection = DatabaseManager::new(&Database::default(), ".")
            .connect(ConnectionConfig::new("postgres://nobody@127.0.0.1:1/none"))
            .expect("connection");
        for spec in [&ONE, &TWO] {
            for keyword in [None, Some("lamp"), Some("100%_\\")] {
                let query = query(keyword);
                let rows = || connection.table("items").filter(col("store_id").eq("1"));
                let before = spelled_out(rows(), spec, &query).to_sql().expect("sql before");
                let after = rows().filter(keyword_filter(spec, &query)).to_sql().expect("sql after");
                assert_eq!(after.text(), before.text(), "{keyword:?}");
                assert_eq!(after.bindings(), before.bindings(), "{keyword:?}");
            }
        }
    }

    #[test]
    fn no_keyword_means_no_filter() {
        assert!(keyword_filter(&TWO, &query(None)).is_none());
        assert!(keyword_filter(&TWO, &query(Some("lamp"))).is_some());
    }

    #[test]
    fn a_list_without_a_searchable_column_is_not_filtered() {
        const NONE: ListSpec = list(&[column("sort", false)]);
        assert!(keyword_filter(&NONE, &query(Some("lamp"))).is_none());
    }
}
