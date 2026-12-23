//! Две эпохи протокола.
//!
//! С версии 2026-07-28 каждый запрос сам несёт версию и сведения о клиенте.
//! До неё версию согласовывал вызов `initialize` в начале сеанса. Сервер
//! понимает оба порядка, потому что клиенты обновляются не одновременно.

use serde_json::{Value, json};

use crate::message::{INVALID_PARAMS, ProtocolError};

pub const MODERN: &str = "2026-07-28";
/// Новые первыми. Версии 2025-03-26 нет: она требует принимать пакеты
/// JSON-RPC, от которых протокол сразу же отказался.
pub const LEGACY: &[&str] = &["2025-11-25", "2025-06-18", "2024-11-05"];

const VERSION_KEY: &str = "io.modelcontextprotocol/protocolVersion";
const CAPABILITIES_KEY: &str = "io.modelcontextprotocol/clientCapabilities";
const SERVER_KEY: &str = "io.modelcontextprotocol/serverInfo";
const UNSUPPORTED_VERSION: i64 = -32022;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Era {
    Modern,
    Legacy,
}

/// По какому порядку отвечать на запрос. `is_initialized` — сеанс уже открыт
/// вызовом `initialize`.
pub fn era(params: &Value, is_initialized: bool) -> Result<Era, ProtocolError> {
    let meta = params.get("_meta");
    let field = |name: &str| meta.and_then(|meta| meta.get(name));
    let Some(version) = field(VERSION_KEY) else {
        return match is_initialized {
            true => Ok(Era::Legacy),
            false => Err(missing(VERSION_KEY)),
        };
    };
    let version = version.as_str().ok_or_else(|| missing(VERSION_KEY))?;
    if version != MODERN {
        return Err(ProtocolError {
            data: Some(json!({"supported": supported(), "requested": version})),
            ..ProtocolError::new(UNSUPPORTED_VERSION, "Unsupported protocol version")
        });
    }
    match field(CAPABILITIES_KEY) {
        Some(capabilities) if capabilities.is_object() => Ok(Era::Modern),
        _ => Err(missing(CAPABILITIES_KEY)),
    }
}

fn missing(name: &str) -> ProtocolError {
    ProtocolError::new(
        INVALID_PARAMS,
        format!("Missing required _meta field {name}"),
    )
}

/// Версии, которые клиент может указать в самом запросе. Старые сюда не
/// входят: их выбирает `initialize`.
pub fn supported() -> Value {
    json!([MODERN])
}

/// Версия для сеанса старого порядка. Незнакомую клиент получает заменённой
/// на самую новую из известных и решает сам.
pub fn negotiate(requested: Option<&str>) -> &'static str {
    let known = LEGACY.iter().find(|version| Some(**version) == requested);
    known.copied().unwrap_or(LEGACY[0])
}

pub fn server_info() -> Value {
    json!({
        "name": "rustoffice-mcp",
        "title": "RustOffice by dubr1k",
        "version": env!("CARGO_PKG_VERSION"),
    })
}

/// Дополняет результат полями, обязательными в новом порядке.
pub fn complete(era: Era, mut result: Value) -> Value {
    if era == Era::Modern {
        result["resultType"] = json!("complete");
        result["_meta"] = json!({SERVER_KEY: server_info()});
    }
    result
}

/// То же для ответов, которые клиент вправе запомнить на час.
pub fn cacheable(era: Era, result: Value) -> Value {
    let mut result = complete(era, result);
    if era == Era::Modern {
        result["ttlMs"] = json!(3_600_000);
        result["cacheScope"] = json!("private");
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    fn meta(version: &str) -> Value {
        json!({"_meta": {VERSION_KEY: version, CAPABILITIES_KEY: {}}})
    }

    #[test]
    fn request_shows_its_era() {
        assert_eq!(era(&meta(MODERN), false), Ok(Era::Modern));
        assert_eq!(era(&meta(MODERN), true), Ok(Era::Modern));
        assert_eq!(era(&json!({}), true), Ok(Era::Legacy));
        assert_eq!(era(&json!({}), false).unwrap_err().code, INVALID_PARAMS);
        let unknown = era(&meta("1900-01-01"), false).unwrap_err();
        assert_eq!(unknown.code, UNSUPPORTED_VERSION);
        assert_eq!(unknown.data.unwrap()["requested"], "1900-01-01");
        let partial = json!({"_meta": {VERSION_KEY: MODERN}});
        assert_eq!(era(&partial, false).unwrap_err().code, INVALID_PARAMS);
    }

    #[test]
    fn old_clients_get_a_known_version() {
        assert_eq!(negotiate(Some("2025-06-18")), "2025-06-18");
        assert_eq!(negotiate(Some("2030-01-01")), LEGACY[0]);
        assert_eq!(negotiate(None), LEGACY[0]);
    }
}
