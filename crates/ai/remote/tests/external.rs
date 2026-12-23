//! Обмен с внешней службой на тестовом получателе.

use ro_ai_context::{Prompt, Provider, ProviderError};
use ro_ai_remote::{ExternalService, Key, Protocol};
use ro_fake_service::{Answer, FakeService, completion, message};
use ro_tasks::Cancel;
use serde_json::json;

const KEY: &str = "secret-value";

fn prompt() -> Prompt {
    Prompt {
        system: "Правила".to_owned(),
        user: "Фрагмент".to_owned(),
        schema: json!({"type": "object"}),
    }
}

fn ask(protocol: Protocol, service: &FakeService) -> Result<String, ProviderError> {
    let external = ExternalService::new(protocol, service.address(), "большая", &Key::new(KEY))?;
    assert!(!external.recipient().is_local);
    external.ask(&prompt(), &Cancel::new())
}

#[test]
fn completions_send_the_key_in_a_header() {
    let service = FakeService::start(|_| completion("{}"));
    assert_eq!(ask(Protocol::Completions, &service).unwrap(), "{}");
    let request = &service.received()[0];
    assert_eq!(request.path, "/v1/chat/completions");
    assert_eq!(request.header("authorization"), Some("Bearer secret-value"));
    assert!(!request.body.to_string().contains(KEY));
    // Многие внешние модели отклоняют этот параметр.
    assert!(request.body.get("temperature").is_none());
}

#[test]
fn messages_follow_their_own_protocol() {
    let service = FakeService::start(|_| message("{\"answer\":\"да\"}"));
    let answer = ask(Protocol::Messages, &service).unwrap();
    assert_eq!(answer, "{\"answer\":\"да\"}");
    let request = &service.received()[0];
    assert_eq!(request.path, "/v1/messages");
    assert_eq!(request.header("x-api-key"), Some(KEY));
    assert_eq!(request.header("anthropic-version"), Some("2026-10-21"));
    assert_eq!(request.body["system"], "Правила");
    assert_eq!(
        request.body["messages"],
        json!([{"role": "user", "content": "Фрагмент"}])
    );
    assert_eq!(
        request.body["output_config"]["format"],
        json!({"type": "json_schema", "schema": {"type": "object"}})
    );
    for (reason, error) in [
        ("refusal", ProviderError::Refused),
        ("max_tokens", ProviderError::Truncated),
        ("end_turn", ProviderError::Unexpected),
    ] {
        let answer = json!({"stop_reason": reason, "content": []});
        let service = FakeService::start(move |_| Answer::Json(200, answer.clone()));
        assert_eq!(ask(Protocol::Messages, &service), Err(error));
    }
}

#[test]
fn incomplete_settings_never_reach_the_network() {
    let key = Key::new(KEY);
    let new = |address: &str, model: &str, key: &Key| {
        let service = ExternalService::new(Protocol::Messages, address, model, key);
        service.map(drop).unwrap_err()
    };
    assert_eq!(
        new("http://example.com", "m", &key),
        ProviderError::NotSecure("example.com".to_owned())
    );
    assert_eq!(new("example.com", "", &key), ProviderError::NoModel);
    assert_eq!(
        new("example.com", "m", &Key::new(" ")),
        ProviderError::NoKey
    );
    let bad = ExternalService::new(
        Protocol::Messages,
        "http://127.0.0.1:1",
        "m",
        &Key::new("a\nb"),
    );
    let answer = bad.unwrap().ask(&prompt(), &Cancel::new());
    assert_eq!(answer, Err(ProviderError::InvalidKey));
}

#[test]
fn key_is_not_printed() {
    assert_eq!(format!("{:?}", Key::new(KEY)), "Key(…)");
    let service =
        FakeService::start(|_| Answer::Json(401, json!({"error": {"message": "bad key"}})));
    let error = ask(Protocol::Messages, &service).unwrap_err();
    assert!(!error.to_string().contains(KEY));
}
