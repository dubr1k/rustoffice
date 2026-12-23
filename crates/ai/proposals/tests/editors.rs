//! Путь предложения от выделения до отмены в каждом редакторе.
//!
//! Вместо модели отвечает обработчик: он получает настоящий запрос и
//! возвращает заранее известный ответ.

use std::sync::Mutex;

use ro_ai_context::{Context, ContextError, Freshness, Prompt, Provider, ProviderError, Recipient};
use ro_ai_proposals::{Mention, Proposal, ProposalError, prompt, repair};
use ro_commands::{Edit, items, plan};
use ro_documents::{DocumentKind, OpenDocument, OpenOptions};
use ro_i18n::{Language, Localize, Phrase};
use ro_tasks::Cancel;
use serde_json::{Value, json};

const RU: Language = Language::Russian;
const LABEL: Phrase = Phrase::new("Подготовка", "Setup");

/// Обработчик вместо модели.
struct Handler {
    answer: Value,
    seen: Mutex<Vec<Prompt>>,
}

impl Handler {
    fn new(answer: Value) -> Self {
        Self {
            answer,
            seen: Mutex::default(),
        }
    }
}

impl Provider for Handler {
    fn recipient(&self) -> Recipient {
        Recipient {
            host: "test".to_owned(),
            model: "handler".to_owned(),
            is_local: true,
        }
    }

    fn ask(&self, prompt: &Prompt, _: &Cancel) -> Result<String, ProviderError> {
        self.seen.lock().unwrap().push(prompt.clone());
        Ok(self.answer.to_string())
    }
}

fn options() -> OpenOptions {
    let mut options = OpenOptions::default();
    options.environment.language = RU;
    options
}

fn blank(kind: DocumentKind) -> OpenDocument {
    OpenDocument::blank(kind, &options()).unwrap()
}

fn change(document: &mut OpenDocument, list: Value) {
    let edits: Vec<Edit> = serde_json::from_value(list).unwrap();
    let plan = plan(document, &edits, LABEL, RU).unwrap();
    plan.apply(document).unwrap();
}

fn addresses(document: &OpenDocument) -> Vec<String> {
    let found = items(document, None, RU).unwrap().into_iter();
    found.map(|item| item.at).collect()
}

fn text(document: &OpenDocument, at: &str) -> String {
    let found = items(document, Some(at), RU).unwrap();
    let texts: Vec<String> = found.into_iter().map(|item| item.text).collect();
    texts.join("\n")
}

fn context(document: &OpenDocument, scope: &[&str]) -> Context {
    let scope = scope.iter().map(|at| (*at).to_owned()).collect();
    Context::of(document, scope).unwrap()
}

fn ask(
    document: &OpenDocument,
    context: &Context,
    answer: Value,
) -> Result<Proposal, ProposalError> {
    let handler = Handler::new(answer);
    let reply = handler
        .ask(&prompt(context, "Сделай лучше", RU), &Cancel::new())
        .unwrap();
    Proposal::read(document, context, &reply, RU)
}

/// AI01: отказ ничего не меняет, повторный запрос применяется и отменяется
/// одним шагом.
fn accept_after_refusal(document: &mut OpenDocument, scope: &[&str], edits: Value) -> Vec<String> {
    let before = items(document, None, RU).unwrap();
    let file = document.write().unwrap();
    let revision = document.revision();
    let asked = context(document, scope);
    let answer = json!({"answer": "Готово", "edits": edits});
    let refused = ask(document, &asked, answer.clone()).unwrap();
    assert!(refused.suggestions.iter().all(|known| known.is_accepted));
    drop(refused);
    assert_eq!(document.revision(), revision);
    assert_eq!(document.write().unwrap(), file);

    let proposal = ask(document, &asked, answer).unwrap();
    assert_eq!(proposal.answer, "Готово");
    let count = proposal.apply(document, RU).unwrap();
    assert_eq!(count, proposal.suggestions.len());
    let after = items(document, None, RU).unwrap();
    assert_ne!(after, before);
    let shown = proposal.suggestions.iter().flat_map(|known| &known.changes);
    let shown = shown
        .map(|change| format!("{}: {} → {}", change.at, change.before, change.after))
        .collect();
    assert!(document.undo());
    assert_eq!(items(document, None, RU).unwrap(), before);
    assert_eq!(document.write().unwrap(), file);
    assert!(document.redo());
    assert_eq!(items(document, None, RU).unwrap(), after);
    shown
}

fn writer() -> (OpenDocument, Vec<String>) {
    let mut document = blank(DocumentKind::Writer);
    let first = addresses(&document)[0].clone();
    change(
        &mut document,
        json!([
            {"op": "set_text", "at": first, "text": "Отчёт за март"},
            {"op": "insert_after", "at": first, "text": "Выручка выросла очень сильно\nСекретный абзац"},
        ]),
    );
    let ids = addresses(&document);
    (document, ids)
}

fn table() -> OpenDocument {
    let mut document = blank(DocumentKind::Sheets);
    let sheet = sheet_name(&document);
    change(
        &mut document,
        json!([{"op": "set_cells", "at": format!("{sheet}!A1"), "values": [
            ["Количество", "Цена", "Сумма"], [4, 12.5, null], [null, null, null], ["Тайна", null, null],
        ]}]),
    );
    document
}

fn sheet_name(document: &OpenDocument) -> String {
    let OpenDocument::Sheets(opened) = document else {
        unreachable!()
    };
    let book = opened.session.model();
    let first = book.first_sheet().unwrap();
    book.book.sheet(first).unwrap().name.clone()
}

/// Страница с картинкой вместо текста и распознанными словами.
fn scan() -> OpenDocument {
    let objects = [
        "<</Type/Catalog/Pages 2 0 R>>",
        "<</Type/Pages/Count 1/Kids[3 0 R]>>",
        "<</Type/Page/Parent 2 0 R/MediaBox[0 0 300 400]/Resources<<>>>>",
    ];
    let mut output = b"%PDF-1.5\n".to_vec();
    let mut table = String::from("xref\n0 4\n0000000000 65535 f \n");
    for (index, body) in objects.iter().enumerate() {
        table.push_str(&format!("{:010} 00000 n \n", output.len()));
        output.extend_from_slice(format!("{} 0 obj\n{body}\nendobj\n", index + 1).as_bytes());
    }
    let start = output.len();
    table.push_str(&format!(
        "trailer\n<</Size 4/Root 1 0 R>>\nstartxref\n{start}\n%%EOF"
    ));
    output.extend_from_slice(table.as_bytes());
    let mut document = OpenDocument::open(output, &options()).unwrap();
    assert_eq!(
        Context::of(&document, vec!["1".to_owned()]),
        Err(ContextError::Nothing)
    );
    change(
        &mut document,
        json!([{
            "op": "add_text_layer", "page": 1, "rect": [10, 10, 200, 40], "language": "rus",
            "words": [
                {"text": "Оплата", "rect": [10, 10, 60, 12], "confidence": 93.0},
                {"text": "счету", "rect": [80, 10, 40, 12], "confidence": 61.0},
            ],
        }]),
    );
    document
}

#[test]
fn writer_paragraph_is_replaced() {
    let (mut document, ids) = writer();
    let shown = accept_after_refusal(
        &mut document,
        &[&ids[1]],
        json!([{"op": "set_text", "at": ids[1], "text": "Выручка выросла"}]),
    );
    let expected = format!("{}: Выручка выросла очень сильно → Выручка выросла", ids[1]);
    assert_eq!(shown, [expected]);
    assert_eq!(text(&document, &ids[2]), "Секретный абзац");
}

#[test]
fn writer_lines_become_paragraphs() {
    let (document, ids) = writer();
    let asked = context(&document, &[&ids[1]]);
    let edits = json!([{"op": "set_text", "at": ids[1], "text": "Раз\n\nДва\nТри\n"}]);
    let proposal = ask(&document, &asked, json!({"answer": "", "edits": edits})).unwrap();
    let mut copy = document.clone();
    proposal.apply(&mut copy, RU).unwrap();
    let found = items(&copy, None, RU).unwrap().into_iter();
    let texts: Vec<String> = found.map(|item| item.text).collect();
    assert_eq!(
        texts,
        ["Отчёт за март", "Раз", "Два", "Три", "Секретный абзац"]
    );
}

#[test]
fn sheets_formula_is_suggested_in_the_language_of_the_window() {
    let mut document = table();
    let sheet = sheet_name(&document);
    let scope = format!("{sheet}!A1:C2");
    let shown = accept_after_refusal(
        &mut document,
        &[&scope],
        json!([{"op": "set_cells", "at": format!("{sheet}!C2"), "values": [["=IF(A2>0,ROUND(A2*B2,1),0.5)"]]}]),
    );
    assert_eq!(shown.len(), 1);
    assert!(
        shown[0].contains("=ЕСЛИ(A2>0;ОКРУГЛ(A2*B2;1);0,5)"),
        "{shown:?}"
    );
    assert_eq!(text(&document, &format!("{sheet}!C2")), "50");
}

#[test]
fn slide_title_is_replaced() {
    let mut document = blank(DocumentKind::Slides);
    let title = addresses(&document)
        .into_iter()
        .find(|at| at.contains('/'))
        .unwrap();
    let shown = accept_after_refusal(
        &mut document,
        &[&title],
        json!([{"op": "set_text", "at": title, "text": "Итоги марта"}]),
    );
    assert!(shown[0].ends_with("→ Итоги марта"), "{shown:?}");
}

#[test]
fn markdown_lines_keep_their_places() {
    let source = "# Отчет\n\nПервая\nВторая\nТретья\n\nСекрет\n";
    let mut document = OpenDocument::open(source.as_bytes(), &options()).unwrap();
    let edits = json!([
        {"op": "set_text", "at": "1", "text": "# Отчёт за март"},
        {"op": "insert_after", "at": "1", "text": "\nКратко"},
        {"op": "set_text", "at": "3:4", "text": "- первая и вторая"},
        {"op": "delete", "at": "5"},
    ]);
    accept_after_refusal(&mut document, &["1:5"], edits);
    assert_eq!(
        document.write().unwrap(),
        "# Отчёт за март\n\nКратко\n\n- первая и вторая\n\nСекрет\n".as_bytes()
    );
}

#[test]
fn recognized_word_is_corrected() {
    let mut document = scan();
    let shown = accept_after_refusal(
        &mut document,
        &["1/w1", "1/w2"],
        json!([
            {"op": "set_text", "at": "1/w2", "text": "счёту"},
            // Слово не изменилось, показывать его незачем.
            {"op": "set_text", "at": "1/w1", "text": "Оплата"},
        ]),
    );
    assert_eq!(shown, ["1/w2: счету → счёту"]);
}

#[test]
fn recipient_sees_only_the_selection() {
    // AI03: соседние абзацы, ячейки и слайды в запрос не попадают.
    let (document, ids) = writer();
    let asked = context(&document, &[&ids[1]]);
    let sent = prompt(&asked, "Сократи", RU);
    let whole = format!("{}{}{}", sent.system, sent.user, sent.schema);
    assert!(sent.user.contains("Instruction: Сократи"));
    assert!(sent.user.contains("Выручка выросла очень сильно"));
    for other in ["Секретный", "Отчёт за март", ids[2].as_str()] {
        assert!(!whole.contains(other), "{other}");
    }

    let document = table();
    let sheet = sheet_name(&document);
    let sent = prompt(
        &context(&document, &[&format!("{sheet}!A1:C2")]),
        "Объясни",
        RU,
    );
    assert!(sent.user.contains("12.5"), "{}", sent.user);
    assert!(!sent.user.contains("Тайна"));
}

#[test]
fn prompt_identifies_empty_cells_only_in_the_selection() {
    let document = table();
    let range = format!("{}!A1:C2", sheet_name(&document));
    let asked = context(&document, &[&range]);
    let sent = prompt(&asked, "Заполни пустые ячейки", RU);
    assert!(sent.user.contains(&range));
    assert!(sent.user.contains("!C2] (empty)"));
    assert_eq!(sent.user.matches("(empty)").count(), 1);
    assert!(!sent.user.contains("!C3]"));
    assert!(
        sent.system
            .contains("empty cells inside the selected range")
    );
    assert!(!sent.system.contains("Use only addresses from the fragment"));
    assert!(
        !sent
            .system
            .contains(&format!("{}!A1", sheet_name(&document)))
    );
    let answer = json!({"answer":"","edits":[{"op":"set_cells","at":"C2","values":[["=A2*B2"]]}]});
    let proposed = ask(&document, &asked, answer).unwrap();
    assert!(proposed.suggestions[0].changes[0].after.contains("50"));

    let (writer, ids) = writer();
    let asked = context(&writer, &[&ids[1]]);
    let sent = prompt(&asked, "Сократи", RU);
    assert!(sent.system.contains("Use only addresses from the fragment"));
    assert!(!sent.system.contains("empty cells"));
}

#[test]
fn empty_cell_hints_skip_hidden_and_merged_cells_and_whole_columns() {
    let mut document = table();
    let OpenDocument::Sheets(opened) = &mut document else {
        unreachable!()
    };
    let mut book = opened.session.model().clone();
    let sheet = book.first_sheet().unwrap();
    book.book.set_hidden_rows(sheet, [3], [4]);
    book.layouts[0].hidden_columns.insert(1);
    book.layouts[0]
        .merged
        .push(ro_calc::Range::parse("C3:D3").unwrap());
    opened.session = ro_session::Session::new(book);
    let asked = context(&document, &["A2:D5"]);
    assert!(asked.text().contains("!C2] (empty)"));
    for cell in ["B3", "A4", "D5", "C3", "D3"] {
        assert!(!asked.text().contains(&format!("!{cell}]")), "{cell}");
    }
    let asked = context(&document, &["A:D"]);
    assert!(asked.text().contains("Количество"));
    assert!(!asked.text().contains("(empty)"));
}

#[test]
fn hidden_rows_and_columns_stay_private() {
    let mut document = table();
    let OpenDocument::Sheets(opened) = &mut document else {
        unreachable!()
    };
    let mut book = opened.session.model().clone();
    let sheet = book.first_sheet().unwrap();
    book.book.set_hidden_rows(sheet, [3], []);
    opened.session = ro_session::Session::new(book);
    let asked = context(&document, &[&format!("{}!A1:C4", sheet_name(&document))]);
    assert_eq!(asked.hidden, 1);
    assert!(!asked.text().contains("Тайна"), "{}", asked.text());
    assert!(asked.text().contains("Количество"));
}

#[test]
fn proposal_cannot_write_into_hidden_or_filtered_cells() {
    let mut document = table();
    // В XLSX отфильтрованную строку отличает от скрытой вручную
    // действующее условие отбора. Проверяем обе после повторного открытия.
    change(
        &mut document,
        json!([
            {"op":"set_cells","at":"A3","values":[[4]]},
            {"op":"set_cells","at":"A5","values":[["Тайна вне фильтра"]]},
            {"op":"filter","at":"A1:C4","column":"A","value":"4"},
        ]),
    );
    let OpenDocument::Sheets(opened) = &mut document else {
        unreachable!()
    };
    let mut book = opened.session.model().clone();
    let sheet = book.first_sheet().unwrap();
    let filtered = book.book.sheet(sheet).unwrap().filtered_rows.clone();
    book.book.set_hidden_rows(sheet, [4], filtered);
    opened.session = ro_session::Session::new(book);
    let mut document = OpenDocument::open(document.write().unwrap(), &options()).unwrap();
    let OpenDocument::Sheets(opened) = &mut document else {
        unreachable!()
    };
    let mut book = opened.session.model().clone();
    let data = book.book.sheet(book.first_sheet().unwrap()).unwrap();
    assert!(data.filtered_rows.contains(&3));
    assert!(data.hidden_rows.contains(&4));
    book.layouts[0].hidden_columns.insert(1);
    opened.session = ro_session::Session::new(book);
    let asked = context(&document, &[&format!("{}!A1:C6", sheet_name(&document))]);
    assert!(!asked.text().contains("Тайна"));
    assert!(!asked.text().contains("Цена"));
    let before = document.write().unwrap();
    let visible = json!({"op":"set_cells","at":"C2","values":[[50]]});
    for (at, values) in [
        ("A4", json!([[1]])),
        ("A5", json!([[1]])),
        ("B6", json!([[1]])),
        ("C3", json!([[1], [2], [3], [4]])),
        ("A3:C3", json!([[1, 2, 3]])),
    ] {
        let hidden = json!({"op":"set_cells","at":at,"values":values});
        let answer = json!({"answer":"","edits":[visible,hidden]});
        assert_eq!(
            ask(&document, &asked, answer),
            Err(ProposalError::OutOfScope(at.into()))
        );
    }
    let answer = json!({"answer":"","edits":[visible]});
    let proposal = ask(&document, &asked, answer).unwrap();
    assert_eq!(document.write().unwrap(), before);
    assert_eq!(proposal.apply(&mut document, RU), Ok(1));
    assert!(document.undo());
    assert_eq!(document.write().unwrap(), before);
}

#[test]
fn hidden_sheets_stay_out_of_context_and_proposals() {
    for visibility in [
        ro_sheets::SheetVisibility::Hidden,
        ro_sheets::SheetVisibility::VeryHidden,
    ] {
        let mut document = table();
        let OpenDocument::Sheets(opened) = &mut document else {
            unreachable!()
        };
        let mut book = opened.session.model().clone();
        book.layouts[0].visibility = visibility;
        opened.session = ro_session::Session::new(book);
        let asked = context(&document, &[&format!("{}!A1:C4", sheet_name(&document))]);
        assert!(asked.text().is_empty());
        let answer = json!({"answer":"","edits":[{"op":"set_cells","at":"A1","values":[[1]]}]});
        assert_eq!(
            ask(&document, &asked, answer),
            Err(ProposalError::OutOfScope("A1".into()))
        );
    }
}

#[test]
fn unknown_operation_rejects_the_whole_answer() {
    let (document, ids) = writer();
    let revision = document.revision();
    let asked = context(&document, &[&ids[1]]);
    let good = json!({"op": "set_text", "at": ids[1], "text": "Коротко"});
    let read = |bad: Value| {
        let answer = json!({"answer": "", "edits": [good, bad]});
        ask(&document, &asked, answer).unwrap_err()
    };
    for name in ["run_macro", "replace_text", "format", ""] {
        assert_eq!(
            read(json!({"op": name, "at": ids[1]})),
            ProposalError::UnknownOperation(name.to_owned())
        );
    }
    assert_eq!(
        read(json!({"op": "set_text", "at": ids[1], "text": "x", "path": "/etc"})),
        ProposalError::InvalidOperation("set_text".to_owned())
    );
    assert_eq!(
        read(json!({"op": "set_text", "at": ids[2], "text": "x"})),
        ProposalError::OutOfScope(ids[2].clone())
    );
    assert_eq!(
        Proposal::read(&document, &asked, "Не знаю", RU),
        Err(ProposalError::NotJson)
    );
    assert_eq!(document.revision(), revision);
    assert_eq!(text(&document, &ids[1]), "Выручка выросла очень сильно");
}

#[test]
fn formula_with_an_error_is_rejected_with_a_reason() {
    let document = table();
    let sheet = sheet_name(&document);
    let asked = context(&document, &[&format!("{sheet}!A1:C2")]);
    let edits = json!([{"op": "set_cells", "at": format!("{sheet}!C2"), "values": [["=SUM(A2"]]}]);
    let error = ask(&document, &asked, json!({"answer": "", "edits": edits})).unwrap_err();
    assert!(matches!(error, ProposalError::Invalid(_)));
    assert!(error.localize(RU).starts_with("ответ отклонён: "));
    assert!(error.to_string().starts_with("the answer was rejected: "));
}

#[test]
fn changed_document_needs_a_new_review() {
    // AI02: ответ пришёл после правок.
    let (mut document, ids) = writer();
    let asked = context(&document, &[&ids[1]]);
    let answer = json!({"answer": "", "edits": [
        {"op": "set_text", "at": ids[1], "text": "Коротко"},
    ]});
    let mut proposal = ask(&document, &asked, answer.clone()).unwrap();
    // Изменился другой абзац: предложение проверяется заново.
    change(
        &mut document,
        json!([{"op": "set_text", "at": ids[2], "text": "Новый"}]),
    );
    assert_eq!(proposal.context.freshness(&document), Freshness::Moved);
    assert_eq!(
        proposal.apply(&mut document, RU),
        Err(ProposalError::Outdated)
    );
    assert_eq!(proposal.refresh(&document, RU), Ok(true));
    let mut copy = document.clone();
    assert_eq!(proposal.apply(&mut copy, RU), Ok(1));
    // Изменился сам фрагмент: ответ больше не про него.
    change(
        &mut document,
        json!([{"op": "set_text", "at": ids[1], "text": "Другое"}]),
    );
    assert_eq!(proposal.apply(&mut document, RU), Err(ProposalError::Lost));
    assert_eq!(proposal.refresh(&document, RU), Err(ProposalError::Lost));
    assert_eq!(
        ask(&document, &asked, answer.clone()),
        Err(ProposalError::Lost)
    );
    // Ответ не применяется к другому документу с такими же адресами.
    let (other, _) = writer();
    assert_eq!(ask(&other, &asked, answer), Err(ProposalError::Lost));
    assert_eq!(text(&document, &ids[1]), "Другое");
}

#[test]
fn review_is_repeated_when_the_result_differs() {
    let mut document = table();
    let sheet = sheet_name(&document);
    let total = format!("{sheet}!E1");
    change(
        &mut document,
        json!([{"op": "set_cells", "at": total, "values": [["=B2*2"]]}]),
    );
    let asked = context(&document, &[&format!("{sheet}!B2")]);
    let edits = json!([{"op": "set_cells", "at": format!("{sheet}!B2"), "values": [[20]]}]);
    let mut proposal = ask(&document, &asked, json!({"answer": "", "edits": edits})).unwrap();
    let shown = |proposal: &Proposal| proposal.consequences[0].after.clone();
    assert_eq!(shown(&proposal), "40");
    // Правка та же, но влияет на итог иначе.
    change(
        &mut document,
        json!([{"op": "set_cells", "at": total, "values": [["=B2*3"]]}]),
    );
    assert_eq!(proposal.refresh(&document, RU), Ok(false));
    assert_eq!(shown(&proposal), "60");
    assert_eq!(proposal.refresh(&document, RU), Ok(true));
    // Без единой правки последствий нет и применять нечего.
    proposal.suggestions[0].is_accepted = false;
    proposal.refresh(&document, RU).unwrap();
    assert!(proposal.consequences.is_empty());
    assert_eq!(
        proposal.apply(&mut document, RU),
        Err(ProposalError::Nothing)
    );
}

#[test]
fn part_of_the_suggestions_can_be_refused() {
    let source = "Раз\nДва\nТри\n";
    let mut document = OpenDocument::open(source.as_bytes(), &options()).unwrap();
    let asked = context(&document, &["1:3"]);
    let edits = json!([
        {"op": "insert_after", "at": "1", "text": "Полтора"},
        {"op": "set_text", "at": "2", "text": "ДВА"},
        {"op": "delete", "at": "3"},
    ]);
    let mut proposal = ask(&document, &asked, json!({"answer": "", "edits": edits})).unwrap();
    proposal.suggestions[0].is_accepted = false;
    assert_eq!(proposal.apply(&mut document, RU), Ok(2));
    assert_eq!(text(&document, "1:2"), "Раз\nДВА");
}

#[test]
fn large_selection_is_refused_instead_of_cut() {
    let line = "слово ".repeat(100);
    let source = format!("{line}\n").repeat(100);
    let document = OpenDocument::open(source.as_bytes(), &options()).unwrap();
    let wanted = Context::of(&document, vec!["1:100".to_owned()]);
    assert_eq!(wanted, Err(ContextError::TooLarge));
    assert!(Context::of(&document, vec!["1:20".to_owned()]).is_ok());
    assert!(Context::of(&document, vec!["9999".to_owned()]).is_err());
}

#[test]
fn schema_follows_the_rules_of_strict_services() {
    fn visit(schema: &Value) {
        if schema["type"] == "object" {
            assert_eq!(schema["additionalProperties"], false);
            let known = schema["properties"].as_object().unwrap().len();
            assert_eq!(schema["required"].as_array().unwrap().len(), known);
        }
        match schema {
            Value::Object(fields) => fields.values().for_each(visit),
            Value::Array(list) => list.iter().for_each(visit),
            _ => {}
        }
    }
    let (document, ids) = writer();
    visit(&prompt(&context(&document, &[&ids[0]]), "", RU).schema);
    let document = table();
    let scope = format!("{}!A1:B2", sheet_name(&document));
    visit(&prompt(&context(&document, &[&scope]), "", RU).schema);
}

#[test]
fn doubtful_formula_waits_for_the_user() {
    let document = table();
    let sheet = sheet_name(&document);
    let asked = context(&document, &[&format!("{sheet}!A1:C3")]);
    let set = |at: &str, text: &str| json!({"op": "set_cells", "at": format!("{sheet}!{at}"), "values": [[text]]});
    let edits = json!([set("C2", "=A2*B2"), set("C3", "=A3/B3")]);
    let proposal = ask(&document, &asked, json!({"answer": "", "edits": edits})).unwrap();
    let accepted: Vec<bool> = proposal
        .suggestions
        .iter()
        .map(|own| own.is_accepted)
        .collect();
    assert_eq!(accepted, [true, false]);
    // Ошибка деления и пустые исходные ячейки.
    assert_eq!(proposal.suggestions[1].changes[0].doubts.len(), 2);
    let again = repair(&asked, "Посчитай", &proposal.suggestions, RU);
    assert!(again.user.contains("#ДЕЛ/0!") || again.user.contains("#DIV/0!"));
}

#[test]
fn whole_slide_gets_new_slides_in_order() {
    let mut document = blank(DocumentKind::Slides);
    let slide = addresses(&document)[0].clone();
    assert!(!slide.contains('/'));
    let add = |title: &str| json!({"op": "add_slide", "after": slide, "title": title, "text": "Раз\nДва"});
    accept_after_refusal(
        &mut document,
        &[&slide],
        json!([add("Первый"), add("Второй")]),
    );
    let OpenDocument::Slides(opened) = &document else {
        unreachable!()
    };
    let slides = &opened.session.model().slides;
    let titles: Vec<String> = slides.iter().skip(1).map(|own| own.title()).collect();
    // Прежний второй слайд остаётся за новыми.
    assert_eq!(titles[..2], ["Первый", "Второй"]);
}

#[test]
fn answer_links_only_to_places_of_the_fragment() {
    let document = scan();
    let asked = context(&document, &["1"]);
    let text = "Оплата по счёту [1/w1; 1/w2]. Срок не указан [7/3], см. [приложение].";
    let proposal = ask(&document, &asked, json!({"answer": text, "edits": []})).unwrap();
    let place = |at: &str| Mention::Place {
        at: at.to_owned(),
        label: "с. 1".to_owned(),
    };
    let expected = [
        Mention::Text("Оплата по счёту ".to_owned()),
        place("1/w1"),
        place("1/w2"),
        Mention::Text(". Срок не указан [7/3], см. [приложение].".to_owned()),
    ];
    assert_eq!(proposal.cited.lines, [expected]);
    assert_eq!(proposal.cited.unknown, ["7/3"]);
}
