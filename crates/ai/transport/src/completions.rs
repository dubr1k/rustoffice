//! Протокол chat/completions. Его понимают Ollama, LM Studio, llama.cpp и
//! большинство внешних служб.

use ro_ai_context::{Prompt, ProviderError};
use ro_tasks::Cancel;
use serde_json::{Value, json};

use crate::Service;

/// Модели, которые объявила служба.
pub fn models(service: &Service, cancel: &Cancel) -> Result<Vec<String>, ProviderError> {
    let answer = service.get("/models", cancel)?;
    let list = answer["data"].as_array().ok_or(ProviderError::Unexpected)?;
    let names = list.iter().filter_map(|model| model["id"].as_str());
    Ok(names.map(str::to_owned).collect())
}

/// Просит ответ по схеме. Если служба её не понимает, запрос повторяется
/// без схемы: вид ответа описан и словами.
pub fn ask(
    service: &Service,
    model: &str,
    temperature: Option<f64>,
    prompt: &Prompt,
    cancel: &Cancel,
) -> Result<String, ProviderError> {
    let mut body = json!({
        "model": model,
        "stream": false,
        "messages": [
            {"role": "system", "content": prompt.system},
            {"role": "user", "content": prompt.user},
        ],
        "response_format": {
            "type": "json_schema",
            "json_schema": {"name": "suggestion", "strict": true, "schema": prompt.schema},
        },
    });
    if let Some(temperature) = temperature {
        body["temperature"] = temperature.into();
    }
    let answer = match service.post("/chat/completions", &body, cancel) {
        Err(ProviderError::Rejected {
            status: 400 | 422, ..
        }) => {
            if let Some(body) = body.as_object_mut() {
                body.remove("response_format");
            }
            service.post("/chat/completions", &body, cancel)?
        }
        answer => answer?,
    };
    read(&answer)
}

fn read(answer: &Value) -> Result<String, ProviderError> {
    let choice = &answer["choices"][0];
    if choice["message"]["refusal"].is_string() {
        return Err(ProviderError::Refused);
    }
    match choice["finish_reason"].as_str() {
        Some("length") => return Err(ProviderError::Truncated),
        Some("content_filter") => return Err(ProviderError::Refused),
        _ => {}
    }
    let text = choice["message"]["content"].as_str();
    text.map(str::to_owned).ok_or(ProviderError::Unexpected)
}
