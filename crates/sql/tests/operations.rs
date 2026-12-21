//! Integration tests for the agency and feed SQL handlers, driven through
//! the stem's component over scripted tables.

use bytes::Bytes;
use http::header::CONTENT_TYPE;
use http::{Method, Request, StatusCode};
use omnia::{Provides, Runtime};
use omnia_test::host::sql::{Field, ResultSet, Row, Value as SqlValue};
use omnia_test::host::{self, Backends, Deployment, Ended, Executed, ScriptedTables, precompiled};
use omnia_wasi_http::WasiHttp;
use omnia_wasi_messaging::WasiMessaging;
use omnia_wasi_otel::WasiOtel;
use omnia_wasi_sql::WasiSql;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};
use sql::agency::{AgenciesReply, AgencyReply};
use sql::feed::{DeleteFeedReply, FeedReply, FeedsReply, FeedsWithAgencyReply};

include!(concat!(env!("OUT_DIR"), "/gen.rs"));

fn field_int(name: &str, value: i64) -> Field {
    Field {
        name: name.to_string(),
        value: SqlValue::Int64(Some(value)),
    }
}

fn field_str(name: &str, value: Option<&str>) -> Field {
    Field {
        name: name.to_string(),
        value: SqlValue::Str(value.map(ToString::to_string)),
    }
}

fn agency_row(id: i64, name: &str) -> Row {
    Row {
        fields: vec![
            field_int("agency_id", id),
            field_str("name", Some(name)),
            field_str("url", Some(&format!("https://{}.example.nz", name.to_lowercase()))),
            field_str("timezone", Some("Pacific/Auckland")),
            field_str("created_at", Some("2026-03-19 10:00:00")),
        ],
    }
}

fn feed_row(id: i64, agency_id: i64, description: &str) -> Row {
    Row {
        fields: vec![
            field_int("feed_id", id),
            field_int("agency_id", agency_id),
            field_str("description", Some(description)),
            field_str("created_at", Some("2026-03-19 10:00:00")),
        ],
    }
}

fn joined_row(id: i64, description: &str, agency: &str) -> Row {
    let mut row = feed_row(id, 1, description);
    row.fields.extend([
        field_str("agency_name", Some(agency)),
        field_str("agency_url", Some(&format!("https://{}.example.nz", agency.to_lowercase()))),
        field_str("agency_timezone", Some("Pacific/Auckland")),
    ]);
    row
}

const AGENCY_COLUMNS: [&str; 5] = ["agency_id", "name", "url", "timezone", "created_at"];
const FEED_COLUMNS: [&str; 4] = ["feed_id", "agency_id", "description", "created_at"];
const JOINED_COLUMNS: [&str; 7] = [
    "feed_id",
    "agency_id",
    "description",
    "created_at",
    "agency_name",
    "agency_url",
    "agency_timezone",
];

fn int_param(params: &[SqlValue], index: usize) -> Option<i64> {
    match params.get(index) {
        Some(SqlValue::Int64(value)) => *value,
        _ => None,
    }
}

// Every handler first ensures the schema, so every scripted store
// acknowledges its two `CREATE TABLE` statements.
fn tables() -> ScriptedTables {
    ScriptedTables::default().on_exec(|sql, _| sql.starts_with("CREATE TABLE IF NOT EXISTS"), 0)
}

async fn boot(tables: &ScriptedTables) -> Runtime<impl Provides<WasiHttp>> {
    let backends = Backends::defaults().await.sql(tables.clone());
    let guest = precompiled(SQL_GUEST).expect("guest precompiles");
    Deployment::new()
        .guest("sql", guest)
        .boot(backends, |deployment| {
            deployment.host::<WasiHttp>()?;
            deployment.host::<WasiMessaging>()?;
            deployment.host::<WasiOtel>()?;
            deployment.host::<WasiSql>()?;
            Ok(())
        })
        .await
        .expect("runtime boots")
}

fn after_schema(tables: &ScriptedTables) -> Vec<Executed> {
    let statements = tables.statements();
    assert!(statements[0].sql.starts_with("CREATE TABLE IF NOT EXISTS agency"));
    assert!(statements[1].sql.starts_with("CREATE TABLE IF NOT EXISTS feed"));
    assert!(statements.iter().all(|statement| statement.binding == "default"));
    statements[2..].to_vec()
}

fn agency_body(name: &str) -> Value {
    json!({
        "name": name,
        "url": format!("https://{name}.example.nz").to_lowercase(),
        "timezone": "Pacific/Auckland",
    })
}

async fn send<B: Provides<WasiHttp>>(
    runtime: &Runtime<B>, method: Method, uri: &str, body: Option<Value>,
) -> (StatusCode, Value) {
    let builder = Request::builder().method(method).uri(uri);
    let request = match body {
        Some(value) => {
            builder.header(CONTENT_TYPE, "application/json").body(Bytes::from(value.to_string()))
        }
        None => builder.body(Bytes::new()),
    }
    .expect("request");
    let response = host::send(runtime, request).await.expect("request served");
    let json = serde_json::from_slice(response.body()).unwrap_or(Value::Null);
    (response.status(), json)
}

async fn ok<B: Provides<WasiHttp>, T: DeserializeOwned>(
    runtime: &Runtime<B>, method: Method, uri: &str, body: Option<Value>,
) -> T {
    let (status, value) = send(runtime, method, uri, body).await;
    assert_eq!(status, StatusCode::OK, "{value}");
    serde_json::from_value(value).expect("reply")
}

// Probes for the newest id: `SELECT <pk> FROM <table> ORDER BY <pk> DESC LIMIT 1`.
fn is_max_id_probe(table: &str, sql: &str, params: &[SqlValue]) -> bool {
    sql == format!("SELECT {table}_id FROM {table} ORDER BY {table}_id DESC LIMIT 1")
        && params.is_empty()
}

const AGENCY_FILTER: &str = "WHERE agency_id = $1";

// The max-id probe SQL is the same for an empty and a populated table, so
// each table state is its own scripted store.
#[tokio::test]
async fn create_agency() {
    // Empty table: the first agency takes id 1.
    let empty = tables()
        .on_query(|sql, params| is_max_id_probe("agency", sql, params), newest_id("agency", None))
        .on_exec(|sql, _| sql.starts_with("INSERT INTO agency"), 1);
    let runtime = boot(&empty).await;

    let reply: AgencyReply =
        ok(&runtime, Method::POST, "/examples/agencies", Some(agency_body("Ritchies"))).await;
    runtime.shutdown();
    assert_eq!(reply.agency.agency_id, 1);

    // Populated table: the new agency takes the id after the newest.
    let populated = tables()
        .on_query(
            |sql, params| is_max_id_probe("agency", sql, params),
            newest_id("agency", Some(41)),
        )
        .on_exec(|sql, _| sql.starts_with("INSERT INTO agency"), 1);
    let runtime = boot(&populated).await;

    let reply: AgencyReply =
        ok(&runtime, Method::POST, "/examples/agencies", Some(agency_body("Ritchies"))).await;
    runtime.shutdown();
    assert_eq!(reply.agency.agency_id, 42);

    // The insert names every entity column, binds them as parameters, and
    // carries the assigned id first.
    let issued = after_schema(&populated);
    let [_, insert] = issued.as_slice() else {
        panic!("expected a probe then an insert");
    };
    for column in ["agency_id", "name", "url", "timezone", "created_at"] {
        assert!(insert.sql.contains(column), "insert should name {column}");
    }
    assert!(insert.sql.contains("VALUES ($1, $2, $3, $4, $5)"), "insert should be parameterized");
    assert_eq!(int_param(&insert.params, 0), Some(42));
    assert_eq!(insert.params[1], SqlValue::Str(Some("Ritchies".to_string())));
}

// What the max-id probe selects: the table's id column, and the newest id
// if the table holds any.
fn newest_id(table: &str, id: Option<i64>) -> ResultSet {
    let column = format!("{table}_id");
    let rows = id
        .map(|id| Row {
            fields: vec![field_int(&column, id)],
        })
        .into_iter()
        .collect();
    selected(&[column.as_str()], rows)
}

// The host refuses a row whose field count differs from `columns`.
fn selected(columns: &[&str], rows: Vec<Row>) -> ResultSet {
    ResultSet {
        columns: columns.iter().map(ToString::to_string).collect(),
        rows,
    }
}

#[tokio::test]
async fn list_agencies_limit() {
    let tables = tables().on_query(
        |sql, _| sql.contains("ORDER BY created_at DESC"),
        selected(&AGENCY_COLUMNS, vec![agency_row(2, "Metro"), agency_row(1, "Ritchies")]),
    );
    let runtime = boot(&tables).await;

    let _: AgenciesReply = ok(&runtime, Method::GET, "/examples/agencies", None).await;

    // No limit was requested, so none is bound.
    let issued = after_schema(&tables);
    let [list] = issued.as_slice() else {
        panic!("expected one select");
    };
    assert!(list.params.is_empty(), "{:?}", list.params);
    assert!(!list.sql.contains("LIMIT"));

    // A limit is bound as a parameter, not rendered into the SQL.
    let _: AgenciesReply = ok(&runtime, Method::GET, "/examples/agencies?limit=1", None).await;
    runtime.shutdown();
    let limited = tables.statements().pop().expect("a select ran");
    assert!(limited.sql.contains("LIMIT $1"));
    assert_eq!(int_param(&limited.params, 0), Some(1), "{:?}", limited.params);
}

#[tokio::test]
async fn get_agency() {
    let tables = tables()
        .on_query(agency_fetch(1), selected(&AGENCY_COLUMNS, vec![agency_row(1, "Ritchies")]));
    let runtime = boot(&tables).await;

    let _: AgencyReply = ok(&runtime, Method::GET, "/examples/agencies/1", None).await;
    runtime.shutdown();
}

fn agency_fetch(id: i64) -> impl Fn(&str, &[SqlValue]) -> bool + Send + Sync + use<> {
    move |sql, params| sql.contains(AGENCY_FILTER) && int_param(params, 0) == Some(id)
}

// Only the agency lookup is scripted, so a write after it fails the request.
#[tokio::test]
async fn missing_agency() {
    let tables = tables().on_query(agency_fetch(99), selected(&AGENCY_COLUMNS, vec![]));
    let runtime = boot(&tables).await;
    let patch = json!({ "name": "Ghost" });
    let feed = json!({ "description": "Orphan feed" });

    for (method, uri, body) in [
        (Method::GET, "/examples/agencies/99", None),
        (Method::PATCH, "/examples/agencies/99", Some(patch)),
        (Method::POST, "/examples/agencies/99/feeds", Some(feed)),
    ] {
        let request = format!("{method} {uri}");
        let (status, reply) = send(&runtime, method, uri, body).await;
        assert_eq!(status, StatusCode::NOT_FOUND, "{request}: {reply}");
        assert_eq!(reply["error"], "not_found", "{request}");
    }
    runtime.shutdown();
}

#[tokio::test]
async fn update_agency_partial() {
    // The existence check and the fetch-after-update are the same select,
    // so one rule answers both.
    let tables = tables()
        .on_query(
            |sql, _| sql.contains(AGENCY_FILTER),
            selected(&AGENCY_COLUMNS, vec![agency_row(1, "Ritchies Transport")]),
        )
        .on_exec(|sql, _| sql.starts_with("UPDATE agency SET "), 1);
    let runtime = boot(&tables).await;

    let _: AgencyReply = ok(
        &runtime,
        Method::PATCH,
        "/examples/agencies/1",
        Some(json!({ "name": "Ritchies Transport" })),
    )
    .await;
    runtime.shutdown();

    // Check, update, fetch again in one committed transaction — and the
    // update touches only the name.
    let issued = after_schema(&tables);
    let [before, update, after] = issued.as_slice() else {
        panic!("expected fetch, update, fetch");
    };
    let transactions = tables.transactions();
    let [transaction] = transactions.as_slice() else {
        panic!("expected one transaction");
    };
    assert_eq!(transaction.ended, Some(Ended::Committed));
    assert_eq!(transaction.statements.len(), 3, "{:?}", transaction.statements);
    assert_eq!(before.sql, after.sql);
    assert!(update.sql.contains("SET name = $1"), "update should set only the name");
    assert!(!update.sql.contains("timezone"), "update should not touch unset columns");
    assert!(update.sql.contains("WHERE agency_id = $2"), "update should filter by id");
    assert_eq!(update.params[0], SqlValue::Str(Some("Ritchies Transport".to_string())));
    assert_eq!(int_param(&update.params, 1), Some(1));
}

// No `UPDATE` rule is scripted, so a write before the rejection fails the
// request.
#[tokio::test]
async fn empty_patch() {
    let tables = tables()
        .on_query(agency_fetch(1), selected(&AGENCY_COLUMNS, vec![agency_row(1, "Ritchies")]));
    let runtime = boot(&tables).await;

    let (status, body) =
        send(&runtime, Method::PATCH, "/examples/agencies/1", Some(json!({}))).await;
    runtime.shutdown();
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    assert_eq!(body["error"], "bad_request");
}

#[tokio::test]
async fn create_feed_existing() {
    let tables = tables()
        .on_query(agency_fetch(1), selected(&AGENCY_COLUMNS, vec![agency_row(1, "Ritchies")]))
        .on_query(|sql, params| is_max_id_probe("feed", sql, params), newest_id("feed", Some(1)))
        .on_exec(|sql, _| sql.starts_with("INSERT INTO feed"), 1);
    let runtime = boot(&tables).await;

    let reply: FeedReply = ok(
        &runtime,
        Method::POST,
        "/examples/agencies/1/feeds",
        Some(json!({ "description": "Ferry timetables" })),
    )
    .await;
    runtime.shutdown();
    assert_eq!(reply.feed.feed_id, 2);
    assert_eq!(reply.feed.agency_id, 1);

    let insert = tables.statements().pop().expect("an insert ran");
    assert!(insert.sql.contains("VALUES ($1, $2, $3, $4)"), "insert should be parameterized");
    assert_eq!(int_param(&insert.params, 0), Some(2));
    assert_eq!(int_param(&insert.params, 1), Some(1));
}

#[tokio::test]
async fn feeds_by_agency() {
    const FEED_FILTER: &str = "FROM feed WHERE agency_id = $1";
    let tables = tables().on_query(
        |sql, params| sql.contains(FEED_FILTER) && int_param(params, 0) == Some(1),
        selected(
            &FEED_COLUMNS,
            vec![feed_row(2, 1, "Ferry timetables"), feed_row(1, 1, "Bus routes and schedules")],
        ),
    );
    let runtime = boot(&tables).await;

    let _: FeedsReply = ok(&runtime, Method::GET, "/examples/agencies/1/feeds", None).await;
    runtime.shutdown();

    let issued = after_schema(&tables);
    let [list] = issued.as_slice() else {
        panic!("expected one select");
    };
    assert!(list.sql.contains("ORDER BY created_at DESC"), "{}", list.sql);
}

#[tokio::test]
async fn all_feeds() {
    let tables = tables().on_query(
        |sql, _| sql.contains("LEFT JOIN agency"),
        selected(
            &JOINED_COLUMNS,
            vec![
                joined_row(2, "Ferry timetables", "Ritchies"),
                joined_row(1, "Bus routes", "Ritchies"),
            ],
        ),
    );
    let runtime = boot(&tables).await;

    let _: FeedsWithAgencyReply = ok(&runtime, Method::GET, "/examples/feeds", None).await;
    runtime.shutdown();

    // The select renders the join, the aliases, the sort, and the default limit.
    let issued = after_schema(&tables);
    let [list] = issued.as_slice() else {
        panic!("expected one select");
    };
    assert!(
        list.sql.contains("LEFT JOIN agency ON feed.agency_id = agency.agency_id"),
        "{}",
        list.sql
    );
    for alias in [
        "agency.name AS agency_name",
        "agency.url AS agency_url",
        "agency.timezone AS agency_timezone",
    ] {
        assert!(list.sql.contains(alias), "{}", list.sql);
    }
    assert!(list.sql.contains("ORDER BY feed.created_at DESC"), "{}", list.sql);
    assert_eq!(int_param(&list.params, 0), Some(100), "default limit should be bound");
}

#[tokio::test]
async fn delete_feed_missing() {
    const FEED_ID_FILTER: &str = "WHERE feed_id = $1";
    let tables = tables()
        .on_exec(
            |sql, params| sql.starts_with("DELETE FROM feed") && int_param(params, 0) == Some(1),
            1,
        )
        .on_exec(|sql, _| sql.starts_with("DELETE FROM feed"), 0);
    let runtime = boot(&tables).await;

    let reply: DeleteFeedReply = ok(&runtime, Method::DELETE, "/examples/feeds/1", None).await;
    assert_eq!(reply.feed_id, 1);

    let (status, body) = send(&runtime, Method::DELETE, "/examples/feeds/2", None).await;
    runtime.shutdown();
    assert_eq!(status, StatusCode::NOT_FOUND);
    assert_eq!(body["error"], "not_found");

    let delete = tables.statements().pop().expect("a delete ran");
    assert!(delete.sql.contains(FEED_ID_FILTER), "{}", delete.sql);
}
