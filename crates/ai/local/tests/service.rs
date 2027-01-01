//! Обмен с локальной службой на тестовом получателе.

use std::thread;
use std::time::{Duration, Instant};

use ro_ai_context::{Prompt, Provider, ProviderError};
use ro_ai_local::{LocalService, models};
use ro_fake_service::{Answer, FakeService, completion};
use ro_tasks::Cancel;
use serde_json::json;

fn prompt() -> Prompt {
    Prompt {
        system: "Правила".to_owned(),
        user: "Фрагмент".to_owned(),
        schema: json!({"type": "object"}),
    }
}

fn ask(service: &FakeService) -> Result<String, ProviderError> {
    let local = LocalService::new(service.address(), "малая")?;
    local.ask(&prompt(), &Cancel::new())
}

#[test]
fn request_contains_only_the_prompt() {
    let service = FakeService::start(|_| completion("{\"answer\":\"да\"}"));
    assert_eq!(ask(&service).unwrap(), "{\"answer\":\"да\"}");
    let [request] = &service.received()[..] else {
        panic!("запрос должен быть один");
    };
    assert_eq!(
        (request.method.as_str(), request.path.as_str()),
        ("POST", "/v1/chat/completions")
    );
    assert_eq!(request.body["model"], "малая");
    assert_eq!(request.body["messages"][0]["content"], "Правила");
    assert_eq!(request.body["messages"][1]["content"], "Фрагмент");
    assert_eq!(request.body["messages"].as_array().unwrap().len(), 2);
    assert_eq!(
        request.body["response_format"]["json_schema"]["schema"],
        prompt().schema
    );
    assert_eq!(request.header("authorization"), None);
    assert_eq!(request.header("user-agent"), Some("RustOffice"));
}

#[test]
fn service_without_schema_support_is_asked_again() {
    let service = FakeService::start(|request| match request.body["response_format"] {
        serde_json::Value::Null => completion("{}"),
        _ => Answer::Json(400, json!({"error": {"message": "unknown field"}})),
    });
    assert_eq!(ask(&service).unwrap(), "{}");
    assert_eq!(service.received().len(), 2);
}

#[test]
fn empty_local_completion_retries_once_without_schema() {
    let service = FakeService::start(|request| {
        if request.body.get("response_format").is_none() {
            return completion(r#"{"answer":"готово"}"#);
        }
        Answer::Json(
            200,
            json!({"choices":[{"finish_reason":"stop",
            "message":{"content":"","reasoning_content":"not an answer","tool_calls":[]}}]}),
        )
    });
    assert_eq!(ask(&service).unwrap(), r#"{"answer":"готово"}"#);
    let requests = service.received();
    assert_eq!(requests.len(), 2);
    let mut expected = requests[0].body.clone();
    expected.as_object_mut().unwrap().remove("response_format");
    assert_eq!(requests[1].body, expected);

    let blank = FakeService::start(|_| completion(" "));
    assert_eq!(ask(&blank), Err(ProviderError::Unexpected));
    assert_eq!(blank.received().len(), 2);
}

#[test]
fn never_retry_refusal_truncation_or_tool_call() {
    for (finish, message, error) in [
        (
            "stop",
            json!({"content":"","refusal":"no"}),
            ProviderError::Refused,
        ),
        ("length", json!({"content":""}), ProviderError::Truncated),
        (
            "tool_calls",
            json!({"content":"","tool_calls":[{}]}),
            ProviderError::Unexpected,
        ),
    ] {
        let service = FakeService::start(move |_| {
            Answer::Json(
                200,
                json!({"choices":[{"finish_reason":finish, "message":message}]}),
            )
        });
        assert_eq!(ask(&service), Err(error));
        assert_eq!(service.received().len(), 1);
    }
}

#[test]
fn waiting_stops_at_once() {
    let service = FakeService::start(|_| Answer::Silent);
    let local = LocalService::new(service.address(), "m").unwrap();
    let cancel = Cancel::new();
    let (copy, started) = (cancel.clone(), Instant::now());
    thread::spawn(move || {
        thread::sleep(Duration::from_millis(100));
        copy.cancel();
    });
    let answer = local.ask(&prompt(), &cancel);
    assert_eq!(answer, Err(ProviderError::Cancelled));
    assert!(started.elapsed() < Duration::from_secs(5));
    // Служба видит закрытое соединение и может прекратить расчёт.
    while service.abandoned() == 0 {
        assert!(started.elapsed() < Duration::from_secs(5));
        thread::sleep(Duration::from_millis(5));
    }
}

#[test]
fn failures_are_told_apart() {
    let finish =
        |reason: &str| json!({"choices": [{"finish_reason": reason, "message": {"content": "{"}}]});
    let cases = [
        (
            Answer::Json(
                500,
                json!({"error": {"message": "нет\n  памяти", "code": 1}}),
            ),
            ProviderError::Rejected {
                status: 500,
                message: "нет памяти".to_owned(),
            },
        ),
        (
            Answer::Json(404, json!({"error": "model not found"})),
            ProviderError::Rejected {
                status: 404,
                message: "model not found".to_owned(),
            },
        ),
        (
            Answer::Json(302, json!({})),
            ProviderError::Rejected {
                status: 302,
                message: String::new(),
            },
        ),
        (
            Answer::Json(200, finish("length")),
            ProviderError::Truncated,
        ),
        (
            Answer::Json(200, finish("content_filter")),
            ProviderError::Refused,
        ),
        (Answer::Json(200, json!({})), ProviderError::Unexpected),
        (
            Answer::Raw("<html>не та служба</html>"),
            ProviderError::Unexpected,
        ),
    ];
    for (answer, expected) in cases {
        let answer = std::sync::Mutex::new(Some(answer));
        let service = FakeService::start(move |_| answer.lock().unwrap().take().unwrap());
        assert_eq!(ask(&service), Err(expected));
    }
}

#[test]
fn only_this_computer_is_accepted() {
    for address in [
        "example.com",
        "http://10.0.0.1:11434",
        "https://localhost.example.com",
    ] {
        let service = LocalService::new(address, "m");
        assert!(matches!(service.map(drop), Err(ProviderError::NotLocal(_))));
    }
    let service = LocalService::new("localhost:1", " ");
    assert_eq!(service.map(drop), Err(ProviderError::NoModel));
    // Порт закрыт: ошибка остаётся ошибкой.
    let service = LocalService::new("localhost:1", "m").unwrap();
    let answer = service.ask(&prompt(), &Cancel::new());
    assert!(matches!(answer, Err(ProviderError::Unreachable { .. })));
}

#[test]
fn models_are_listed() {
    let list = json!({"object": "list", "data": [{"id": "a"}, {"id": "b"}, {"name": "?"}]});
    let service = FakeService::start(move |_| Answer::Json(200, list.clone()));
    let found = models(service.address(), &Cancel::new()).unwrap();
    assert_eq!(found, ["a", "b"]);
    assert_eq!(service.received()[0].path, "/v1/models");
}

#[test]
fn cancelled_before_sending_does_not_contact_the_service() {
    let service = FakeService::start(|_| completion("{}"));
    let local = LocalService::new(service.address(), "m").unwrap();
    let cancel = Cancel::new();
    cancel.cancel();
    assert_eq!(local.ask(&prompt(), &cancel), Err(ProviderError::Cancelled));
    assert_eq!(
        models(service.address(), &cancel),
        Err(ProviderError::Cancelled)
    );
    assert!(service.received().is_empty());
}
