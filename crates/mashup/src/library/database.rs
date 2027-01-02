//! Базы данных. Список таблиц читается сразу, а сама таблица — только при
//! обращении к её полю `Data`.

use std::sync::Arc;

use super::{Arguments, Row, option, wrong_type};
use crate::eval::Eval;
use crate::fault::{Fault, Later};
use crate::host::DatabaseRequest;
use crate::table::{Names, Table};
use crate::value::{Cell, Value};

/// Таблицы и представления, которые пользователь вправе читать. Разделы
/// секционированных таблиц входят в саму таблицу.
const TABLES: &str = "SELECT n.nspname::text, c.relname::text, \
    CASE WHEN c.relkind IN ('v', 'm') THEN 'View' ELSE 'Table' END \
    FROM pg_catalog.pg_class c \
    JOIN pg_catalog.pg_namespace n ON n.oid = c.relnamespace \
    WHERE c.relkind IN ('r', 'p', 'v', 'm', 'f') AND NOT c.relispartition \
    AND n.nspname <> 'information_schema' AND n.nspname !~ '^pg_' \
    AND pg_catalog.has_schema_privilege(n.oid, 'USAGE') \
    AND pg_catalog.has_table_privilege(c.oid, 'SELECT') \
    ORDER BY 1, 2";

pub(super) const TABLE: &[Row] = &[
    ("PostgreSQL.Database", 2, 3, |e, a| {
        let options = a.at(2);
        let mut request = DatabaseRequest {
            server: a.text(0)?.trim().to_owned(),
            database: a.text(1)?.trim().to_owned(),
            text: String::new(),
            seconds: None,
        };
        if let Some(limit) = option(options, "CommandTimeout")? {
            let Value::Duration(ticks) = limit else {
                return Err(wrong_type(limit, "duration"));
            };
            request.seconds = Some((ticks / crate::moment::TICKS_PER_SECOND).max(1) as u64);
        }
        match option(options, "Query")? {
            Some(Value::Text(text)) => {
                request.text = text.to_string();
                e.host.read_database(&request).map(Value::Table)
            }
            Some(other) => Err(wrong_type(other, "text")),
            None => navigation(e, &request),
        }
    }),
    ("Value.NativeQuery", 2, 4, |e, a| {
        if a.has(2) {
            return Err(Fault::expression(
                "параметры в Value.NativeQuery не поддерживаются, запишите значения в текст запроса",
                "parameters in Value.NativeQuery are not supported, write the values in the query text",
            ));
        }
        let Value::Table(table) = a.at(0) else {
            return Err(wrong_type(a.at(0), "table"));
        };
        // Подключение узнаётся по любой ещё не прочитанной таблице списка.
        let source = table
            .rows
            .iter()
            .flat_map(|row| row.iter())
            .find_map(|cell| match &**cell.as_ref().err()?.later()? {
                Later::Database(source) => Some(source),
                Later::Feed(_) => None,
            });
        let source = source.ok_or_else(|| {
            Fault::expression(
                "первым аргументом нужна база данных: PostgreSQL.Database(…)",
                "the first argument must be a database: PostgreSQL.Database(…)",
            )
        })?;
        let request = DatabaseRequest {
            text: a.text(1)?.to_string(),
            ..source.clone()
        };
        e.host.read_database(&request).map(Value::Table)
    }),
];

fn quoted(name: &str) -> String {
    format!("\"{}\"", name.replace('"', "\"\""))
}

fn navigation(eval: &mut Eval<'_>, request: &DatabaseRequest) -> Cell {
    let found = eval.host.read_database(&DatabaseRequest {
        text: TABLES.to_owned(),
        ..request.clone()
    })?;
    let mut rows = Vec::with_capacity(found.rows.len());
    for row in found.rows.iter() {
        let [Ok(Value::Text(schema)), Ok(Value::Text(item)), Ok(kind)] = &row[..] else {
            continue;
        };
        let data = Fault::postponed(Later::Database(DatabaseRequest {
            text: format!("SELECT * FROM {}.{}", quoted(schema), quoted(item)),
            ..request.clone()
        }));
        rows.push(Arc::from([
            Ok(Value::text(format!("{schema}.{item}"))),
            Err(data),
            Ok(Value::Text(schema.clone())),
            Ok(Value::Text(item.clone())),
            Ok(kind.clone()),
        ]));
    }
    let names = ["Name", "Data", "Schema", "Item", "Kind"];
    let names = Names::new(names.iter().map(|own| Arc::from(*own)).collect())?;
    Ok(Value::Table(Table::new(names, rows)))
}
