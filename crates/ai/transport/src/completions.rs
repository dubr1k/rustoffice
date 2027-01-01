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
    match service.post("/chat/completions", &body, cancel) {
        // LM Studio с некоторыми локальными моделями завершает генерацию
        // по схеме без финального текста. Внутренние поля не читаем.
        Ok(answer) if service.is_local() && empty_completion(&answer) => {}
        Ok(answer) => return read(&answer),
        Err(ProviderError::Rejected {
            status: 400 | 422, ..
        }) => {}
        Err(error) => return Err(error),
    }
    if let Some(body) = body.as_object_mut() {
        body.remove("response_format");
    }
    read(&service.post("/chat/completions", &body, cancel)?)
}

fn empty_completion(answer: &Value) -> bool {
    let choice = &answer["choices"][0];
    let message = &choice["message"];
    choice["finish_reason"] == "stop"
        && message["refusal"].is_null()
        && message["function_call"].is_null()
        && (message["tool_calls"].is_null()
            || message["tool_calls"].as_array().is_some_and(Vec::is_empty))
        && message["content"]
            .as_str()
            .is_some_and(|s| s.trim().is_empty())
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
    text.filter(|s| !s.trim().is_empty())
        .map(str::to_owned)
        .ok_or(ProviderError::Unexpected)
}
