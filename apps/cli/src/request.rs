//! Запрос движку из аргументов.

use std::io::Read;
use std::path::Path;

use ro_agent_access::{Failure, Tool};
use ro_arguments::{ArgumentError, Arguments};
use ro_commands::ErrorCode;
use ro_i18n::{Language, tr};
use serde_json::{Map, Value};

use crate::command::misuse;
use crate::help::accepts;

/// Запрос крупнее этого человек и агент не составляют.
const MAX_REQUEST: u64 = 64 << 20;

/// Складывает аргументы в те же поля, что передаёт MCP. Дальше проверка общая.
pub fn build(tool: &Tool, arguments: &Arguments, language: Language) -> Result<Value, Failure> {
    if let Some(name) = arguments.names().find(|name| !accepts(tool, name)) {
        return Err(misuse(ArgumentError::Unknown(name.to_owned())));
    }
    // Правки слишком велики для ключей, остальное можно передать и так и так.
    let is_optional = !matches!(tool.name, "preview" | "apply" | "batch" | "propose");
    let mut fields = match arguments.has("request") || !is_optional {
        true => from_file(arguments)?,
        false => Map::new(),
    };
    let mut values = arguments.values[1..].iter();
    let mut set = |name: &str, value: Option<Value>| {
        if let Some(value) = value {
            fields.insert(name.to_owned(), value);
        }
    };
    let one = |name: &str| arguments.one(name).map_err(misuse);
    let list = |name: &str| {
        let found = arguments.all(name);
        (!found.is_empty()).then(|| Value::from(found))
    };
    match tool.name {
        "capabilities" => {
            set("kind", one("kind")?.map(Value::from));
            set("functions", list("function"));
            set("schemas", list("schema"));
        }
        "preview" | "apply" | "batch" | "propose" | "tabs" => {}
        _ => set("path", values.next().cloned().map(Value::from)),
    }
    if tool.name == "search" {
        set("query", values.next().cloned().map(Value::from));
    }
    if matches!(tool.name, "read" | "search" | "spelling") {
        let at = one("at")?.or(one("range")?);
        set("at", at.map(Value::from));
        set("revision", one("revision")?.map(Value::from));
        set("cursor", one("cursor")?.map(Value::from));
        set("max_bytes", number(one("max-bytes")?, "max-bytes")?);
    }
    if tool.name == "spelling" {
        set("ignore", list("ignore"));
    }
    let fields_wanted = one("fields")?.map(|text| {
        let names = text.split(',').map(|name| Value::from(name.trim()));
        Value::Array(names.collect())
    });
    set("fields", fields_wanted);
    if tool.name == "verify" {
        set("expect", list("expect"));
        set("source", one("source")?.map(Value::from));
    }
    if tool.name == "export" {
        set("output", values.next().cloned().map(Value::from));
        for name in [
            "format", "pages", "process", "layout", "changes", "revision",
        ] {
            set(name, one(name)?.map(Value::from));
        }
        set("dpi", number(one("dpi")?, "dpi")?);
    }
    if tool.name == "snapshot" {
        set("page", number(one("page")?, "page")?);
        set("dpi", number(one("dpi")?, "dpi")?);
        for name in ["image", "changes", "revision"] {
            set(name, one(name)?.map(Value::from));
        }
    }
    if tool.name == "folder" {
        set("output", values.next().cloned().map(Value::from));
        for name in ["match", "format"] {
            set(name, one(name)?.map(Value::from));
        }
        set(
            "recursive",
            arguments.has("recursive").then_some(Value::Bool(true)),
        );
    }
    if tool.name == "merge" {
        set("data", values.next().cloned().map(Value::from));
        set("output", values.next().cloned().map(Value::from));
        for (name, key) in [
            ("at", "at"),
            ("revision", "revision"),
            ("data_revision", "data-revision"),
        ] {
            set(name, one(key)?.map(Value::from));
        }
    }
    if tool.name == "compare" {
        set("with", values.next().cloned().map(Value::from));
        set("output", values.next().cloned().map(Value::from));
        for (name, key) in [
            ("mode", "mode"),
            ("author", "author"),
            ("revision", "revision"),
            ("with_revision", "with-revision"),
        ] {
            set(name, one(key)?.map(Value::from));
        }
    }
    // Язык запроса важнее языка терминала.
    if !fields.contains_key("language") {
        fields.insert("language".into(), language.tag().into());
    }
    if let Some(extra) = values.next() {
        return Err(Failure::with(ErrorCode::InvalidRequest, |language| {
            tr!(
                language,
                "лишний аргумент: {extra}",
                "unexpected argument: {extra}"
            )
        }));
    }
    Ok(Value::Object(fields))
}

/// Числовой ключ.
fn number(text: Option<String>, name: &str) -> Result<Option<Value>, Failure> {
    let wrong = |_| {
        Failure::with(ErrorCode::InvalidRequest, |language| {
            tr!(
                language,
                "--{name}: нужно число",
                "--{name}: a number is needed"
            )
        })
    };
    let number = text.map(|text| text.parse::<u64>().map(Value::from).map_err(wrong));
    number.transpose()
}

fn from_file(arguments: &Arguments) -> Result<Map<String, Value>, Failure> {
    let path = arguments.one("request").map_err(misuse)?;
    let path = path.ok_or_else(|| misuse(ArgumentError::MissingValue("request".into())))?;
    let bytes = if path == "-" {
        let mut bytes = Vec::new();
        let read = std::io::stdin().take(MAX_REQUEST).read_to_end(&mut bytes);
        read.map_err(|_| unreadable(&path))?;
        bytes
    } else {
        std::fs::read(Path::new(&path)).map_err(|_| unreadable(&path))?
    };
    // Редакторы Windows ставят в начало файла метку порядка байтов.
    let text = bytes.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(&bytes);
    serde_json::from_slice(text).map_err(|error| {
        let error = error.to_string();
        Failure::with(ErrorCode::InvalidRequest, |language| {
            tr!(
                language,
                "запрос {path} не разобран: {error}",
                "the request {path} was not understood: {error}"
            )
        })
    })
}

fn unreadable(path: &str) -> Failure {
    Failure::with(ErrorCode::NotFound, |language| {
        tr!(
            language,
            "не удалось прочитать запрос: {path}",
            "could not read the request: {path}"
        )
    })
}
