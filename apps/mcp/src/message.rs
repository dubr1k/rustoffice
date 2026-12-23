//! Сообщения JSON-RPC 2.0.

use serde_json::{Value, json};

pub const PARSE_ERROR: i64 = -32700;
pub const INVALID_REQUEST: i64 = -32600;
pub const METHOD_NOT_FOUND: i64 = -32601;
pub const INVALID_PARAMS: i64 = -32602;
pub const INTERNAL_ERROR: i64 = -32603;

/// Ошибка протокола. Ошибки самих инструментов передаются в результате,
/// чтобы модель могла их исправить.
#[derive(Debug, Clone, PartialEq)]
pub struct ProtocolError {
    pub code: i64,
    pub message: String,
    pub data: Option<Value>,
}

impl ProtocolError {
    pub fn new(code: i64, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
            data: None,
        }
    }
}

/// Входящее сообщение.
#[derive(Debug, Clone, PartialEq)]
pub enum Incoming {
    Request {
        id: Value,
        method: String,
        params: Value,
    },
    Notification {
        method: String,
        params: Value,
    },
    /// Ответ клиента. Сервер ничего не запрашивает, поэтому пропускает его.
    Response,
}

impl Incoming {
    /// При ошибке возвращает номер запроса, если его удалось прочитать.
    pub fn parse(line: &[u8]) -> Result<Self, (Value, ProtocolError)> {
        let value: Value = serde_json::from_slice(line)
            .map_err(|_| (Value::Null, ProtocolError::new(PARSE_ERROR, "Parse error")))?;
        let id = value.get("id").cloned();
        let is_id = |id: &Value| id.is_string() || id.is_i64() || id.is_u64();
        let wrong = |text: &str| {
            let id = id.clone().filter(is_id).unwrap_or(Value::Null);
            (id, ProtocolError::new(INVALID_REQUEST, text))
        };
        if value.get("jsonrpc").and_then(Value::as_str) != Some("2.0") {
            return Err(wrong("Expected a JSON-RPC 2.0 object"));
        }
        let Some(method) = value.get("method") else {
            let is_response = value.get("result").is_some() || value.get("error").is_some();
            return match is_response {
                true => Ok(Self::Response),
                false => Err(wrong("Missing method")),
            };
        };
        let method = method
            .as_str()
            .ok_or_else(|| wrong("Method must be a string"))?;
        let method = method.to_owned();
        let params = value.get("params").cloned().unwrap_or_else(|| json!({}));
        if !params.is_object() {
            return Err(wrong("Params must be an object"));
        }
        match id {
            None => Ok(Self::Notification { method, params }),
            Some(ref known) if is_id(known) => Ok(Self::Request {
                id: known.clone(),
                method,
                params,
            }),
            Some(_) => Err(wrong("Request id must be a string or an integer")),
        }
    }
}

pub fn result(id: &Value, result: Value) -> Value {
    json!({"jsonrpc": "2.0", "id": id, "result": result})
}

pub fn error(id: &Value, error: &ProtocolError) -> Value {
    let mut body = json!({"code": error.code, "message": error.message});
    if let Some(data) = &error.data {
        body["data"] = data.clone();
    }
    json!({"jsonrpc": "2.0", "id": id, "error": body})
}

pub fn notification(method: &str, params: Value) -> Value {
    json!({"jsonrpc": "2.0", "method": method, "params": params})
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(line: &str) -> Result<Incoming, (Value, ProtocolError)> {
        Incoming::parse(line.as_bytes())
    }

    #[test]
    fn messages_are_told_apart() {
        let request = parse(r#"{"jsonrpc":"2.0","id":1,"method":"ping"}"#).unwrap();
        assert!(matches!(request, Incoming::Request { ref method, .. } if method == "ping"));
        let notice = r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#;
        assert!(matches!(parse(notice), Ok(Incoming::Notification { .. })));
        let answer = parse(r#"{"jsonrpc":"2.0","id":7,"result":{}}"#);
        assert_eq!(answer, Ok(Incoming::Response));
        let code = |line: &str| parse(line).unwrap_err();
        assert_eq!(code("{").1.code, PARSE_ERROR);
        let broken = Incoming::parse(b"{\"jsonrpc\":\"2.0\",\"method\":\"\xFF\"}");
        assert_eq!(broken.unwrap_err().1.code, PARSE_ERROR);
        assert_eq!(code("[]").1.code, INVALID_REQUEST);
        let wrong = code(r#"{"jsonrpc":"2.0","id":"a","method":"x","params":[]}"#);
        assert_eq!((wrong.0, wrong.1.code), (json!("a"), INVALID_REQUEST));
        assert_eq!(
            code(r#"{"jsonrpc":"2.0","id":null,"method":"x"}"#).0,
            Value::Null
        );
    }
}
