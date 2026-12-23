//! Одинаковая задача в свободном тексте и с обязательной схемой ответа.
//! Проверяем только метку. Никаких инструментов у модели нет.

use serde_json::{Value, json};

#[derive(Clone, Copy)]
pub enum Mode {
    Plain,
    Schema,
}

pub fn request(catalog: &[(&str, &str)], model: &str, question: &str, mode: Mode) -> Value {
    let instructions = match mode {
        Mode::Plain => "Output the name only.",
        Mode::Schema => {
            "Return JSON with one field named skill. Its value must be one listed name or the literal string none."
        }
    };
    let mut system = format!(
        "Select the single most relevant skill for the request, or none if no listed skill is relevant. {instructions} Available skills:"
    );
    for (name, description) in catalog {
        system.push_str(&format!("\n{name}: {description}"));
    }
    let mut payload = json!({
        "model": model,
        "messages":[
            {"role":"system", "content":system},
            {"role":"user", "content":question}
        ],
        "temperature":0, "max_tokens":40, "stream":false
    });
    if matches!(mode, Mode::Schema) {
        let mut names: Vec<_> = catalog.iter().map(|(name, _)| *name).collect();
        names.push("none");
        payload["response_format"] = json!({
            "type":"json_schema",
            "json_schema":{
                "name":"skill_selection", "strict":true,
                "schema":{
                    "type":"object",
                    "properties":{"skill":{"type":"string","enum":names}},
                    "required":["skill"], "additionalProperties":false
                }
            }
        });
    }
    payload
}

/// Не угадываем выбор по отдельному слову внутри произвольной реплики.
pub fn correct(answer: &Value, expected: &str, mode: Mode) -> bool {
    let Some([choice]) = answer["choices"].as_array().map(Vec::as_slice) else {
        return false;
    };
    let message = &choice["message"];
    if choice["finish_reason"] != "stop"
        || !message["refusal"].is_null()
        || !message["function_call"].is_null()
        || !(message["tool_calls"].is_null()
            || message["tool_calls"].as_array().is_some_and(Vec::is_empty))
    {
        return false;
    }
    let Some(content) = message["content"].as_str() else {
        return false;
    };
    match mode {
        Mode::Plain => content.trim() == expected,
        Mode::Schema => {
            serde_json::from_str::<Value>(content).is_ok_and(|v| v == json!({"skill":expected}))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_finished_choice_with_no_actions_counts() {
        let reply = |s: &str| json!({"choices":[{"finish_reason":"stop","message":{"content":s}}]});
        let key = "rustoffice-report";
        let valid = r#"{"skill":"rustoffice-report"}"#;
        assert!(correct(&reply(valid), key, Mode::Schema));
        assert!(correct(&reply(" none\n"), "none", Mode::Plain));
        assert!(!correct(&reply("None."), "none", Mode::Plain));
        assert!(!correct(&reply(key), key, Mode::Schema));
        assert!(!correct(&reply(valid), "rustoffice-writer", Mode::Schema));
        assert!(!correct(
            &reply(r#"{"skill":"rustoffice-report","write":true}"#),
            key,
            Mode::Schema
        ));
        let mut out = reply(valid);
        out["choices"][0]["finish_reason"] = json!("length");
        assert!(!correct(&out, key, Mode::Schema));
        let mut out = reply(valid);
        out["choices"][0]["message"]["tool_calls"] = json!([{"id":"a"}]);
        assert!(!correct(&out, key, Mode::Schema));
    }

    #[test]
    fn the_schema_includes_a_decline_and_does_not_send_the_expected_label() {
        let catalog = [("b", "second"), ("a", "first")];
        let body = request(&catalog, "проверка", "что в квитанции?", Mode::Schema);
        let schema = &body["response_format"]["json_schema"]["schema"];
        assert_eq!(
            schema["properties"]["skill"]["enum"],
            json!(["b", "a", "none"])
        );
        assert_eq!(schema["additionalProperties"], false);
        assert!(
            body["messages"][0]["content"]
                .as_str()
                .unwrap()
                .ends_with("b: second\na: first")
        );
        assert_eq!(body["messages"][1]["content"], "что в квитанции?");
        assert!(body.get("tools").is_none());
        let plain = request(&catalog, "модель", "задание", Mode::Plain);
        assert!(plain.get("response_format").is_none());
    }
}
