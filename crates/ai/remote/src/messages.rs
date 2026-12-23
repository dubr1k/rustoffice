//! Протокол `/v1/messages`.

use ro_ai_context::{Prompt, ProviderError};
use ro_ai_transport::{Address, Service};
use ro_tasks::Cancel;
use serde_json::{Value, json};

use crate::Key;

const VERSION: &str = "2026-10-21";
/// Предел ответа вместе с рассуждением модели.
const MAX_TOKENS: u32 = 16_000;

pub(crate) fn service(address: Address, key: &Key) -> Service {
    Service::new(address)
        .with_header("x-api-key", key.reveal().to_owned())
        .with_header("anthropic-version", VERSION.to_owned())
}

pub(crate) fn ask(
    service: &Service,
    model: &str,
    prompt: &Prompt,
    cancel: &Cancel,
) -> Result<String, ProviderError> {
    let body = json!({
        "model": model,
        "max_tokens": MAX_TOKENS,
        "system": prompt.system,
        "messages": [{"role": "user", "content": prompt.user}],
        "output_config": {"format": {"type": "json_schema", "schema": prompt.schema}},
    });
    read(&service.post("/messages", &body, cancel)?)
}

fn read(answer: &Value) -> Result<String, ProviderError> {
    match answer["stop_reason"].as_str() {
        Some("refusal") => return Err(ProviderError::Refused),
        Some("max_tokens") => return Err(ProviderError::Truncated),
        _ => {}
    }
    // Блоки рассуждения и незнакомых видов пропускаются.
    let blocks = answer["content"].as_array();
    let blocks = blocks.ok_or(ProviderError::Unexpected)?.iter();
    let text: String = blocks
        .filter(|block| block["type"] == "text")
        .filter_map(|block| block["text"].as_str())
        .collect();
    match text.is_empty() {
        true => Err(ProviderError::Unexpected),
        false => Ok(text),
    }
}
