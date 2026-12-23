//! Запросы и ответы между агентом и окном.

use std::path::PathBuf;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::contract::Response;
use crate::{Failure, Request};

/// Запрос к окну: та же команда и те же поля, что в CLI и MCP.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Ask {
    pub tool: String,
    pub arguments: Value,
    /// Папка, от которой отсчитываются пути рисунков в правках.
    pub folder: PathBuf,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Reply {
    Done(Value),
    Failed(Failure),
}

impl Ask {
    pub fn read(bytes: &[u8]) -> Option<Self> {
        serde_json::from_slice(bytes).ok()
    }

    pub(super) fn write(&self) -> Vec<u8> {
        serde_json::to_vec(self).unwrap_or_default()
    }

    pub fn request(&self) -> Result<Request, Failure> {
        Request::parse(&self.tool, self.arguments.clone())
    }
}

/// Ответ окна.
pub fn answer(outcome: Result<Response, Failure>) -> Vec<u8> {
    let reply = match outcome {
        Ok(response) => Reply::Done(serde_json::to_value(response).unwrap_or_default()),
        Err(failure) => Reply::Failed(failure),
    };
    serde_json::to_vec(&reply).unwrap_or_default()
}

/// Ответ в том виде, в каком его выдал бы движок на файле.
pub(super) fn read(tool: &str, bytes: &[u8]) -> Result<Response, Failure> {
    let strange = || {
        Failure::invalid(
            "окно ответило непонятно: версии окна и программы для агентов различаются",
            "the window gave an unclear answer: the versions of the window and of the agent program differ",
        )
    };
    match serde_json::from_slice(bytes) {
        Ok(Reply::Done(value)) => Response::read(tool, value).ok_or_else(strange),
        Ok(Reply::Failed(failure)) => Err(failure),
        Err(_) => Err(strange()),
    }
}
