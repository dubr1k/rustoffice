//! Одни и те же команды работают со всеми редакторами.

use ro_commands::{
    CommandError, Edit, ErrorCode, Expectation, Item, compare, is_within, items, operation_example,
    operation_schema, operations, overview, plan, warnings,
};
use ro_documents::{DocumentKind, OpenDocument, OpenOptions};
use ro_i18n::{Language, Localize, Phrase};
use serde_json::json;

const LABEL: Phrase = Phrase::new("Команда", "Command");
const RU: Language = Language::Russian;

fn options(language: Language) -> OpenOptions {
    let mut options = OpenOptions::default();
    options.environment.language = language;
    options.environment.now = 46_375.5;
    options
}

fn blank(kind: DocumentKind) -> OpenDocument {
    OpenDocument::blank(kind, &options(RU)).unwrap()
}

fn markdown_file(text: &str) -> OpenDocument {
    OpenDocument::open(text.as_bytes(), &options(RU)).unwrap()
}

/// Одностраничный PDF со строкой текста.
fn pdf() -> OpenDocument {
    pdf_with_content("BT /F 20 Tf 30 300 Td (Total: 50) Tj ET")
}

fn pdf_with_content(content: &str) -> OpenDocument {
    let objects = [
        "<</Type/Catalog/Pages 2 0 R>>".to_owned(),
        "<</Type/Pages/Count 1/Kids[3 0 R]>>".into(),
        "<</Type/Page/Parent 2 0 R/MediaBox[0 0 300 400]/Contents 4 0 R/Resources<</Font<</F 5 0 R>>>>>>".into(),
        format!("<</Length {}>>\nstream\n{content}\nendstream", content.len()),
        "<</Type/Font/Subtype/Type1/BaseFont/Helvetica>>".into(),
    ];
    let mut output = b"%PDF-1.5\n".to_vec();
    let mut table = String::from("xref\n0 6\n0000000000 65535 f \n");
    for (index, body) in objects.iter().enumerate() {
        table.push_str(&format!("{:010} 00000 n \n", output.len()));
        output.extend_from_slice(format!("{} 0 obj\n{body}\nendobj\n", index + 1).as_bytes());
    }
    let start = output.len();
    table.push_str(&format!(
        "trailer\n<</Size 6/Root 1 0 R>>\nstartxref\n{start}\n%%EOF"
    ));
    output.extend_from_slice(table.as_bytes());
    OpenDocument::open(output, &options(RU)).unwrap()
}

fn edits(value: serde_json::Value) -> Vec<Edit> {
    serde_json::from_value(value).expect("правки")
}

/// Применяет правки, записывает файл, читает его снова и сверяет содержимое.
fn run(
    document: &mut OpenDocument,
    list: serde_json::Value,
    language: Language,
) -> Result<Vec<(String, String, String)>, CommandError> {
    let before = items(document, None, language)?;
    let plan = plan(document, &edits(list), LABEL, language)?;
    // Предпросмотр ничего не меняет.
    assert_eq!(items(document, None, language)?, before);
    let changes = plan.changes.iter().chain(&plan.consequences);
    let changes = changes
        .map(|change| {
            (
                change.at.clone(),
                change.before.clone(),
                change.after.clone(),
            )
        })
        .collect();
    plan.apply(document)?;
    let after = items(document, None, language)?;
    let again = OpenDocument::open(document.write()?, &options(language))?;
    assert_eq!(compare(document, &again, language)?, []);
    // Весь список отменяется одним шагом.
    assert!(document.undo());
    assert_eq!(items(document, None, language)?, before);
    assert!(document.redo());
    assert_eq!(items(document, None, language)?, after);
    Ok(changes)
}

fn texts(document: &OpenDocument, at: Option<&str>) -> Vec<(String, String)> {
    let found = items(document, at, RU).unwrap();
    let pair = |item: Item| (item.at, item.text);
    found.into_iter().map(pair).collect()
}

#[test]
fn addresses_of_the_copy() {
    let mut document = blank(DocumentKind::Writer);
    let first = texts(&document, None)[0].0.clone();
    for text in ["второй", "первый"] {
        let list = json!([{"op": "insert_after", "at": first, "text": text}]);
        run(&mut document, list, RU).unwrap();
    }
    let added = texts(&document, None);
    let copy = OpenDocument::open(document.write().unwrap(), &options(RU)).unwrap();
    let saved = texts(&copy, None);
    assert_ne!(added, saved);
    for (before, after) in added.iter().zip(&saved) {
        let moved = ro_commands::address_in_copy(&document, &copy, &before.0);
        assert_eq!(moved.as_ref().unwrap_or(&before.0), &after.0);
    }
    assert_eq!(ro_commands::address_in_copy(&document, &copy, "p99"), None);
}

fn change(at: &str, before: &str, after: &str) -> (String, String, String) {
    (at.into(), before.into(), after.into())
}

#[test]
fn pdf_header_position_is_reported_in_preview_and_invalid_offsets_are_refused() {
    let document = pdf();
    let request = edits(
        json!([{"op":"add_page_labels","at":"1","top":true,"align":"left","edge_margin":0,"side_margin":23.25}]),
    );
    let prepared = plan(&document, &request, LABEL, RU).unwrap();
    let rect = prepared.changes[0].rect.unwrap();
    assert_eq!([rect[0], rect[1]], [23.25, 0.0]);
    for request in [
        json!({"op":"add_page_labels","at":"1","align":"middle"}),
        json!({"op":"add_page_labels","at":"1","side_margin":2}),
        json!({"op":"add_page_labels","at":"1","edge_margin":500}),
    ] {
        assert!(plan(&document, &edits(json!([request])), LABEL, RU).is_err());
    }
    assert!(!document.is_dirty());
}

#[test]
fn every_operation_is_described_and_parsed() {
    let variants = operations().iter().flat_map(|info| {
        let kinds = info.kinds.iter();
        kinds.flat_map(move |kind| Language::ALL.map(|language| (info, *kind, language)))
    });
    for (info, kind, language) in variants {
        let example = operation_example(info, kind, language);
        if language == Language::English {
            assert!(example.to_string().is_ascii(), "{example}");
        }
        let edit: Edit = serde_json::from_value(example.clone()).unwrap();
        assert_eq!(edit.name(), info.name);
        // Пример содержит обязательные поля и только описанные.
        let fields = example.as_object().unwrap();
        for field in info.fields {
            assert!(
                !field.required || fields.contains_key(field.name),
                "{}",
                info.name
            );
            let mut partial = example.clone();
            partial.as_object_mut().unwrap().remove(field.name);
            let parsed = serde_json::from_value::<Edit>(partial);
            assert_eq!(
                parsed.is_err(),
                field.required,
                "{}.{}",
                info.name,
                field.name
            );
        }
        let known = |name: &String| name == "op" || info.fields.iter().any(|f| f.name == *name);
        assert!(fields.keys().all(known), "{}", info.name);
        let mut extra = example.clone();
        extra["typo"] = json!(1);
        assert!(serde_json::from_value::<Edit>(extra).is_err());
        for language in Language::ALL {
            let schema = operation_schema(info, language);
            assert_eq!(schema["properties"]["op"]["const"], info.name);
            assert_eq!(
                schema["properties"].as_object().unwrap().len(),
                info.fields.len() + 1
            );
        }
    }
    for kind in DocumentKind::ALL {
        assert!(ro_commands::operations_for(kind).count() > 2);
    }
    let codes: std::collections::HashSet<u8> = ErrorCode::ALL.map(ErrorCode::exit_code).into();
    assert_eq!(codes.len(), ErrorCode::ALL.len());
}

#[test]
fn writer() {
    let mut document = blank(DocumentKind::Writer);
    let first = texts(&document, None)[0].0.clone();
    let list = json!([
        {"op": "set_text", "at": first, "text": "Отчёт"},
        {"op": "set_style", "at": first, "style": "Заголовок 1"},
        {"op": "insert_after", "at": first, "text": "Черновик за март\nИтог 37,5"},
        {"op": "replace_text", "find": "37,5", "with": "50"},
        {"op": "format", "at": first, "find": "Отч", "italic": true, "color": "#FF0000"},
    ]);
    run(&mut document, list, RU).unwrap();
    let lines = texts(&document, None);
    let words: Vec<&str> = lines.iter().map(|(_, text)| text.as_str()).collect();
    assert_eq!(words, ["Отчёт", "Черновик за март", "Итог 50"]);
    let outline = overview(&document, RU);
    assert_eq!(outline.counts["paragraphs"], 3);
    assert_eq!(outline.outline[0].text, "Отчёт");
    assert_eq!(outline.outline[0].details["heading"], 1);
    let (second, third) = (&lines[1].0, &lines[2].0);
    let range = format!("{second}:{third}");
    assert_eq!(texts(&document, Some(&range)).len(), 2);
    let deleted = run(&mut document, json!([{"op": "delete", "at": second}]), RU).unwrap();
    assert_eq!(deleted, [change(second, "Черновик за март", "")]);
    assert_eq!(texts(&document, None).len(), 2);
}

/// Оформление доступно агенту в том же объёме, что и в окне.
#[test]
fn format_covers_the_window() {
    let mut document = blank(DocumentKind::Writer);
    let at = texts(&document, None)[0].0.clone();
    let list = json!([
        {"op": "set_text", "at": at, "text": "Пункт плана"},
        {"op": "format", "at": at, "strike": true, "align": "center", "list": "bullets"},
    ]);
    let changes = run(&mut document, list, RU).unwrap();
    let summary = "зачёркивание: да, выравнивание: по центру, список: маркеры";
    assert_eq!(changes[1], change(&at, "Пункт плана", summary));
    let OpenDocument::Writer(opened) = &document else {
        panic!("открыт не DOCX");
    };
    let model = opened.session.model();
    let paragraph = &model.paragraphs()[0];
    let layout = model.paragraph_format(paragraph);
    assert_eq!(layout.alignment, Some(ro_writer::Alignment::Center));
    assert!(paragraph.list.is_some());
    let run_format = &paragraph.content.runs()[0].format;
    assert_eq!(run_format.strike, Some(true));
    let list = json!([{"op": "format", "at": at, "list": "none", "strike": false}]);
    run(&mut document, list, RU).unwrap();
    assert!(
        !items(&document, None, RU).unwrap()[0]
            .details
            .contains_key("list")
    );

    let mut document = blank(DocumentKind::Sheets);
    let list = json!([{"op": "format", "at": "A1:B1", "fill": "#FFF2CC", "strike": true,
        "align": "end"}]);
    let changes = run(&mut document, list, Language::English).unwrap();
    let summary = "strikethrough: yes, fill: #FFF2CC, alignment: right";
    assert_eq!(changes[0].2, summary);
    let look = |document: &OpenDocument| {
        let OpenDocument::Sheets(opened) = document else {
            panic!("открыта не таблица");
        };
        let book = opened.session.model();
        let cell = ro_calc::Cell::parse("B1").unwrap();
        let key = ro_calc::CellKey::new(book.first_sheet().unwrap(), cell);
        let format = book.format(key);
        (format.fill, format.strike, format.horizontal)
    };
    let right = ro_sheets::HorizontalAlign::Right;
    assert_eq!(look(&document), (Some([255, 242, 204]), true, right));
    let list = json!([{"op": "format", "at": "B1", "fill": "none"}]);
    run(&mut document, list, RU).unwrap();
    assert_eq!(look(&document), (None, true, right));

    // Свойство без смысла не пропускается молча.
    let mut deck = blank(DocumentKind::Slides);
    let cells = [
        json!({"op": "format", "at": "A1", "list": "bullets"}),
        json!({"op": "format", "at": "A1", "align": "justify"}),
        json!({"op": "format", "at": "A1", "find": "x", "bold": true}),
    ];
    let wrong = cells
        .into_iter()
        .map(|edit| run(&mut document, json!([edit]), RU));
    let mut wrong: Vec<_> = wrong.collect();
    let number = json!([{"op": "format", "at": "#1/title", "number_format": "0.00"}]);
    wrong.push(run(&mut deck, number, RU));
    for result in wrong {
        assert_eq!(result.unwrap_err().code, ErrorCode::Unsupported);
    }
}

#[test]
fn sheets_in_both_languages() {
    for (language, formula, shown) in [
        (RU, "=СУММ(A1*B1;0)", "=СУММ(A1*B1;0) → 37,5"),
        (Language::English, "=SUM(A1*B1,0)", "=SUM(A1*B1,0) → 37.5"),
    ] {
        let mut document = blank(DocumentKind::Sheets);
        let sheet = overview(&document, language).outline[0].text.clone();
        let at = |cell: &str| format!("{sheet}!{cell}");
        let list = json!([{"op": "set_cells", "at": at("A1"), "values": [[3, 12.5, formula]]}]);
        let changes = run(&mut document, list, language).unwrap();
        assert_eq!(changes[2], change(&at("C1"), "", shown));
        let list = json!([{"op": "set_cells", "at": at("A1"), "values": [[4]]}]);
        let changes = run(&mut document, list, language).unwrap();
        let decimal = language.pick("37,5", "37.5");
        // Итог изменился как следствие правки.
        assert_eq!(
            changes,
            [
                change(&at("A1"), "3", "4"),
                change(&at("C1"), decimal, "50")
            ]
        );
        let cell = &items(&document, Some(&at("C1")), language).unwrap()[0];
        assert_eq!(cell.details["formula"], *formula);
        assert_eq!(cell.details["value"], 50.0);
        assert_eq!(cell.details["value_source"], "computed");
        assert_eq!(cell.details["calculation_state"], "current");
        let check = |text: String| {
            Expectation::parse(&text)
                .unwrap()
                .check(&document, language)
        };
        assert_eq!(check(format!("{}=50", at("C1"))).unwrap(), None);
        assert_eq!(
            check(format!("{}=51", at("C1"))).unwrap().as_deref(),
            Some("50")
        );
        assert!(check("Нет такого!A1=1".into()).is_err());
    }
}

#[test]
fn sheets_fill_format_and_names() {
    let mut document = blank(DocumentKind::Sheets);
    let list = json!([
        {"op": "set_cells", "at": "A1:B2", "values": [[1, 10], [2, 20]]},
        {"op": "set_cells", "at": "C1", "values": [["=A1*B1"]]},
        {"op": "fill", "from": "C1", "to": "C2"},
        {"op": "set_name", "name": "Цены", "formula": "=$B$1:$B$2"},
        {"op": "set_cells", "at": "D1", "values": [["=СУММ(Цены)", "15.03.2026"]]},
        {"op": "set_cells", "at": "E2", "values": [["15.03.2026"]], "interpret": true},
        {"op": "format", "at": "C1:C2", "number_format": "0.00", "bold": true},
        {"op": "recalculate", "all": true},
    ]);
    run(&mut document, list, RU).unwrap();
    assert_eq!(texts(&document, Some("C1:C2"))[1].1, "40,00");
    assert_eq!(texts(&document, Some("D1"))[0].1, "30");
    assert_eq!(texts(&document, Some("цены")).len(), 2);
    // Без `$` и листа имя указывало бы на разные ячейки в разных формулах.
    let names = json!([{"op": "set_name", "name": "Итог", "formula": "=C2+Лист1!C1:C1"}]);
    let changes = run(&mut document, names, RU).unwrap();
    assert_eq!(changes[0].2, "=Лист1!$C$2+Лист1!$C$1:$C$1");
    let types = |at: &str| {
        let found = items(&document, Some(at), RU).unwrap();
        found[0].details["value_type"].clone()
    };
    // Строка остаётся строкой, пока распознавание не попросили явно.
    assert_eq!(types("E1"), "text");
    assert_eq!(types("E2"), "number");
    let error = run(
        &mut document,
        json!([{"op": "set_cells", "at": "A1:B2", "values": [[1]]}]),
        RU,
    );
    let error = error.unwrap_err();
    assert_eq!(
        (error.code, error.edit),
        (ErrorCode::InvalidRequest, Some(0))
    );
}

#[test]
fn a_misplaced_number_of_a_rule_is_refused() {
    let mut document = blank(DocumentKind::Sheets);
    let mut rule = |field: &str| {
        let mut rule = json!({
            "op": "conditional_format", "at": "A1:A9", "when": "top", "bold": true,
        });
        let number = if field == "count" {
            json!(2)
        } else {
            json!("2")
        };
        rule[field] = number;
        run(&mut document, json!([rule]), RU)
    };
    assert!(rule("value").is_err());
    assert!(rule("count").unwrap()[0].2.contains('2'));
}

#[test]
fn sheets_rows_columns_and_names() {
    let mut document = blank(DocumentKind::Sheets);
    let sheet = overview(&document, RU).outline[0].text.clone();
    let at = |place: &str| format!("{sheet}!{place}");
    let list = json!([
        {"op": "set_cells", "at": "A1:B3", "values": [["Чай", 10], ["Кофе", 20], ["Сок", 30]]},
        {"op": "set_cells", "at": "B5", "values": [["=СУММ(B1:B3)"]]},
        {"op": "set_cells", "at": "C5", "values": [["=B2"]]},
    ]);
    run(&mut document, list, RU).unwrap();
    // Сдвинутые, но не изменившиеся формулы в следствия не входят.
    let list = json!([{"op": "insert_rows", "at": at("2:3")}]);
    let changes = run(&mut document, list, RU).unwrap();
    assert_eq!(changes, [change(&at("2:3"), "", "вставлено строк: 2")]);
    let formula = |document: &OpenDocument, cell: &str| {
        let found = items(document, Some(&at(cell)), RU).unwrap();
        found[0].details["formula"].as_str().unwrap().to_owned()
    };
    assert_eq!(formula(&document, "B7"), "=СУММ(B1:B5)");
    let list = json!([{"op": "delete_rows", "at": at("A4")}]);
    let changes = run(&mut document, list, RU).unwrap();
    assert_eq!(
        changes,
        [
            change(&at("4:4"), "Кофе | 20", "удалено строк: 1"),
            change(&at("B6"), "60", "40"),
            change(&at("C6"), "20", "#ССЫЛКА!"),
        ]
    );
    let list = json!([
        {"op": "insert_columns", "at": at("A:A")},
        {"op": "delete_columns", "at": at("D1:E1")},
        {"op": "rename_sheet", "at": sheet, "name": "Отчёт за март"},
    ]);
    let changes = run(&mut document, list, Language::English).unwrap();
    assert_eq!(changes[0], change(&at("A:A"), "", "columns inserted: 1"));
    assert_eq!(
        changes[1],
        change(&at("D:E"), "#REF!", "columns deleted: 2")
    );
    assert_eq!(changes[2], change(&sheet, &sheet, "Отчёт за март"));
    assert_eq!(texts(&document, Some("'Отчёт за март'!C6"))[0].1, "40");
    for (op, place) in [
        ("insert_rows", "B:C"),
        ("delete_columns", "3:4"),
        ("delete_rows", "Отчёт за март"),
    ] {
        let error = run(&mut document, json!([{"op": op, "at": place}]), RU).unwrap_err();
        let text = error.to_string();
        assert!(text.contains("are needed"), "{op} {place}: {text}");
    }
}

#[test]
fn slide_spelling_reports_the_title_once_at_its_shape() {
    let mut document = blank(DocumentKind::Slides);
    let list = edits(json!([{"op":"set_text", "at":"#1/title", "text":"превет"}]));
    plan(&document, &list, LABEL, RU)
        .unwrap()
        .apply(&mut document)
        .unwrap();
    let shape = items(&document, Some("#1/title"), RU).unwrap()[0]
        .at
        .clone();
    for at in [None, Some("#1"), Some("#1/title")] {
        let mut found = Vec::new();
        ro_commands::misspellings(
            &document,
            at,
            RU,
            &ro_spelling::Own::default(),
            &mut |issue| {
                if issue.word == "превет" {
                    found.push(issue.at);
                }
                true
            },
        )
        .unwrap();
        assert_eq!(found.as_slice(), std::slice::from_ref(&shape));
    }
}

#[test]
fn slides() {
    let mut document = blank(DocumentKind::Slides);
    let found = items(&document, Some("#1"), RU).unwrap();
    let slide = found[0].at.clone();
    let title = format!("{slide}/title");
    let shape = found[1].at.clone();
    let list = json!([
        {"op": "set_text", "at": title, "text": "Итог 37,5"},
        {"op": "replace_text", "at": slide, "find": "37,5", "with": "50"},
        {"op": "set_frame", "at": shape, "x": 36, "width": 400.5},
        {"op": "format", "at": title, "size": 30, "bold": false},
        {"op": "set_hidden", "at": "#1", "hidden": true},
    ]);
    let changes = run(&mut document, list, RU).unwrap();
    assert_eq!(changes[1], change(&shape, "Итог 37,5", "Итог 50"));
    assert_eq!(changes[4], change("#1", "нет", "да"));
    let item = &items(&document, Some(&shape), RU).unwrap()[0];
    assert_eq!(item.text, "Итог 50");
    assert_eq!(item.details["frame"][0], 36.0);
    assert_eq!(item.details["frame"][2], 400.5);
}

#[test]
fn animation_and_transitions_are_set_from_requests() {
    let mut document = blank(DocumentKind::Slides);
    let list = json!([
        {"op": "set_text", "at": "#2/s257/o3", "text": "первый\nвторой"},
    ]);
    assert!(run(&mut document, list, RU).is_err());
    let list = json!([
        {"op": "set_text", "at": "s257/o3", "text": "первый\nвторой"},
        {"op": "add_effect", "at": "#2/title", "effect": "fly_in", "option": "from_left", "duration": 0.7},
        {"op": "add_effect", "at": "s257/o3", "effect": "fade", "by_paragraph": true, "start": "after", "delay": 0.25},
        {"op": "set_transition", "at": "#2", "transition": "split", "option": "horizontal_in", "duration": 1.2, "after": 5},
    ]);
    let changes = run(&mut document, list, RU).unwrap();
    assert_eq!(changes[1].2, "Вылет");
    assert_eq!(
        (changes[3].1.as_str(), changes[3].2.as_str()),
        ("нет", "Разделение")
    );
    let details =
        |document: &OpenDocument| items(document, Some("#2"), RU).unwrap()[0].details.clone();
    let known = details(&document);
    let effects = known["effects"].as_array().unwrap();
    assert_eq!(effects.len(), 3);
    assert_eq!(effects[0]["option"], "from_left");
    assert_eq!(effects[0]["duration"], 0.7);
    assert_eq!(
        (&effects[1]["start"], &effects[2]["start"]),
        (&json!("after"), &json!("click"))
    );
    assert_eq!(effects[2]["paragraphs"], json!([2, 2]));
    assert_eq!(known["transition"]["option"], "horizontal_in");
    assert_eq!(known["transition"]["after"], 5.0);
    let wrong = [
        json!({"op": "add_effect", "at": "#2/title", "effect": "нет"}),
        json!({"op": "add_effect", "at": "#2/title", "effect": "fly_in", "option": "sideways"}),
        json!({"op": "add_effect", "at": "#2/title", "effect": "fade", "duration": -1}),
        json!({"op": "set_transition", "at": "#2", "transition": "push", "option": "in"}),
    ];
    for edit in wrong {
        let error = run(&mut document, json!([edit]), RU).unwrap_err();
        assert_eq!(error.code, ErrorCode::InvalidRequest);
    }
    let list = json!([
        {"op": "add_effect", "at": "#2/title", "effect": "custom_path", "path": [[72, 0], [72, 36]],
         "by_text": "letter", "interval": 0.05, "trigger": "s257/o3"},
    ]);
    run(&mut document, list, RU).unwrap();
    let known = details(&document);
    let effect = &known["effects"][3];
    assert_eq!(effect["path"], json!([[72.0, 0.0], [72.0, 36.0]]));
    assert_eq!(
        (&effect["by_text"], &effect["interval"], &effect["trigger"]),
        (&json!("letter"), &json!(0.05), &json!("s257/o3"))
    );
    let wrong = [
        json!({"op": "add_effect", "at": "#2/title", "effect": "custom_path"}),
        json!({"op": "add_effect", "at": "#2/title", "effect": "fade", "path": [[1, 1]]}),
        json!({"op": "add_effect", "at": "#2/title", "effect": "fade", "interval": 1}),
        json!({"op": "add_effect", "at": "#2/title", "effect": "fade", "trigger": "#1/title"}),
    ];
    for edit in wrong {
        let error = run(&mut document, json!([edit]), RU).unwrap_err();
        assert_eq!(error.code, ErrorCode::InvalidRequest);
    }
    let list = json!([
        {"op": "clear_effects", "at": "s257/o3"},
        {"op": "set_transition", "at": "#2", "transition": "none"},
    ]);
    let changes = run(&mut document, list, RU).unwrap();
    assert_eq!(changes[0].1, "эффектов: 2");
    let known = details(&document);
    assert_eq!(known["effects"].as_array().unwrap().len(), 2);
    assert!(!known.contains_key("transition"));
}

#[test]
fn slides_and_shapes_are_built_from_requests() {
    let mut document = blank(DocumentKind::Slides);
    let list = json!([
        {"op": "add_slide", "after": "#1", "layout": "obj"},
        {"op": "set_text", "at": "#2/title", "text": "План"},
        {"op": "add_shape", "at": "#2", "shape": "star", "rect": [72, 300, 120, 100], "text": "Важно"},
        {"op": "add_shape", "at": "#2", "shape": "text", "rect": [300, 300, 200, 40], "text": "Сноска"},
        {"op": "add_table", "at": "#2", "values": [["Товар", "Сумма"], ["Бумага", 12.5]]},
        {"op": "set_notes", "at": "#2", "text": "Начать с плана"},
        {"op": "set_background", "at": "#2", "fill": "#102030"},
        {"op": "duplicate", "at": "#2"},
        {"op": "move_slide", "at": "#3", "to": 1},
    ]);
    let changes = run(&mut document, list, RU).unwrap();
    let (star, table) = (changes[2].0.clone(), changes[4].0.clone());
    assert_eq!(changes[8].2, "1");
    let list = json!([
        {"op": "set_look", "at": star, "fill": "accent2", "line": "none", "shadow": true, "shape": "heart"},
        {"op": "set_layer", "at": star, "order": "back"},
        {"op": "format", "at": star, "align": "end", "list": "bullets", "font": "Georgia", "color": "bg1"},
        {"op": "set_text", "at": format!("{table}/r2c1"), "text": "Скрепки"},
        {"op": "insert_rows", "at": format!("{table}/r2")},
        {"op": "delete_columns", "at": format!("{table}/c2")},
        {"op": "set_look", "at": format!("{table}/r1c1"), "fill": "#FFCC00"},
        {"op": "set_layout", "at": "#3", "layout": "title"},
        {"op": "set_theme", "at": "#1", "theme": "ocean"},
    ]);
    let changes = run(&mut document, list, RU).unwrap();
    assert_eq!(changes[1].2, "1/5");
    assert_eq!(changes[4], change(&format!("{table}/r2"), "2 × 2", "3 × 2"));
    assert_eq!(changes[8].2, "Ocean");
    let wrong = json!([{"op": "set_theme", "at": "#1", "theme": "нет такой"}]);
    let error = run(&mut document, wrong, RU).unwrap_err();
    assert_eq!(error.code, ErrorCode::InvalidRequest);
    // Документ записывается и читается таким же.
    let saved = OpenDocument::open(document.write().unwrap(), &options(RU)).unwrap();
    let read = |at: &str| items(&saved, Some(at), RU).unwrap();
    let shape = &read(&star)[0];
    assert_eq!((&*shape.kind, shape.text.as_str()), ("shape", "Важно"));
    assert_eq!(shape.details["geometry"], "heart");
    assert_eq!(
        read(&table)[0].details["table"],
        json!([["Товар"], [""], ["Скрепки"]])
    );
    let slide = star.split('/').next().unwrap();
    assert_eq!(read(slide)[0].details["notes"], "Начать с плана");
    assert_eq!(read("#1")[0].text, "План");

    let list = json!([{"op": "delete", "at": star}, {"op": "delete", "at": "#1"}]);
    run(&mut document, list, RU).unwrap();
    assert!(items(&document, Some(&star), RU).is_err());
    for wrong in [
        json!({"op": "add_shape", "at": "#1", "shape": "кот", "rect": [0, 0, 9, 9]}),
        json!({"op": "set_look", "at": "#1/title", "dash": "нет"}),
        json!({"op": "move_slide", "at": "#1", "to": 99}),
        json!({"op": "add_table", "at": "#1", "values": []}),
    ] {
        let error = run(&mut document, json!([wrong]), RU).unwrap_err();
        assert_eq!(error.code, ErrorCode::InvalidRequest, "{wrong}");
    }
}

#[test]
fn sections_group_slides() {
    let mut document = blank(DocumentKind::Slides);
    assert!(!overview(&document, RU).counts.contains_key("sections"));
    let list = json!([
        {"op": "duplicate", "at": "#2"},
        {"op": "add_section", "at": "#2", "name": "Итоги"},
        {"op": "add_section", "at": "#3", "name": "Планы"},
        {"op": "move_section", "at": "section3", "to": 1},
        {"op": "rename_section", "at": "section2", "name": "Начало"},
    ]);
    let changes = run(&mut document, list, RU).unwrap();
    assert_eq!(changes[2].2, "Планы");
    assert_eq!((&*changes[3].1, &*changes[3].2), ("3", "1"));
    assert_eq!(
        (&*changes[4].1, &*changes[4].2),
        ("Секция по умолчанию", "Начало")
    );
    let show = |document: &OpenDocument| -> Vec<String> {
        let outline = overview(document, RU).outline.into_iter();
        outline
            .map(|item| match &*item.kind {
                "section" => format!("{} {}", item.text, item.details["slides"]),
                _ => item.at,
            })
            .collect()
    };
    let expected = ["Планы 1", "s258", "Начало 1", "s256", "Итоги 1", "s257"];
    assert_eq!(show(&document), expected);
    // Адрес из ответа постоянен, номер — нет.
    let id = changes[2].0.clone();
    let found = &items(&document, Some(&id), RU).unwrap();
    assert_eq!((found.len(), &*found[0].kind), (1, "section"));
    assert_eq!(found[0].details["first"], "s258");
    let slide = &items(&document, Some("s258"), RU).unwrap()[0];
    assert_eq!(slide.details["section"], id.as_str());
    let list = json!([
        {"op": "move_slide", "at": "s258", "to": 1, "section": "section3"},
        {"op": "delete_section", "at": id},
    ]);
    let changes = run(&mut document, list, RU).unwrap();
    assert_eq!(changes[0].2, "2 (Итоги)");
    assert_eq!(changes[1].1, "Планы");
    assert_eq!(
        show(&document),
        ["Начало 1", "s256", "Итоги 2", "s258", "s257"]
    );
    for (wrong, code) in [
        (
            json!({"op": "add_section", "at": "#1", "name": " "}),
            ErrorCode::InvalidRequest,
        ),
        (
            json!({"op": "move_section", "at": "section1", "to": 3}),
            ErrorCode::InvalidRequest,
        ),
        (
            json!({"op": "delete_section", "at": "section9"}),
            ErrorCode::NotFound,
        ),
        (
            json!({"op": "move_slide", "at": "#1", "to": 1, "section": "s256"}),
            ErrorCode::NotFound,
        ),
    ] {
        let error = run(&mut document, json!([wrong]), RU).unwrap_err();
        assert_eq!(error.code, code, "{wrong}");
    }
}

#[test]
fn custom_shows_list_slides_in_their_own_order() {
    let mut document = blank(DocumentKind::Slides);
    let list = json!([
        {"op": "add_custom_show", "name": "Для совета", "slides": ["#2", "#1", "#2"]},
        {"op": "set_show_options", "loop": true, "show": "show0"},
        {"op": "change_custom_show", "at": "show0", "name": "Совет"},
    ]);
    let changes = run(&mut document, list, RU).unwrap();
    assert_eq!(changes[0].0, "show0");
    assert_eq!(changes[2].2, "Совет: s257, s256, s257");
    let known = overview(&document, RU);
    assert_eq!(known.counts["show_options"]["show"], "show0");
    assert_eq!(known.outline.last().unwrap().kind, "custom_show");
    let found = &items(&document, Some("show0"), RU).unwrap()[0];
    assert_eq!(found.details["slides"], json!(["s257", "s256", "s257"]));
    for (wrong, code) in [
        (
            json!({"op": "add_custom_show", "name": "совет", "slides": ["#1"]}),
            ErrorCode::InvalidRequest,
        ),
        (
            json!({"op": "add_custom_show", "name": "Пустой", "slides": []}),
            ErrorCode::InvalidRequest,
        ),
        (
            json!({"op": "set_show_options", "show": "show7"}),
            ErrorCode::NotFound,
        ),
    ] {
        let error = run(&mut document, json!([wrong]), RU).unwrap_err();
        assert_eq!(error.code, code, "{wrong}");
    }
    let list = json!([{"op": "delete_custom_show", "at": "show0"}]);
    run(&mut document, list, RU).unwrap();
    assert_eq!(
        overview(&document, RU).counts["show_options"]["show"],
        "all"
    );
}

#[test]
fn sizes_and_rotation() {
    let mut document = blank(DocumentKind::Sheets);
    let sheet = overview(&document, RU).outline[0].text.clone();
    let at = format!("{sheet}!B:C");
    let list = json!([{"op": "set_size", "at": at, "width": 96}]);
    let changes = run(&mut document, list, RU).unwrap();
    assert_eq!(changes[0].0, at);
    assert!(changes[0].1.starts_with("ширина: "), "{changes:?}");
    assert_eq!(changes[0].2, "ширина: 96");
    let list = json!([{"op": "set_size", "at": "2:3", "height": 30}]);
    let changes = run(&mut document, list, Language::English).unwrap();
    assert_eq!(changes[0].2, "height: 30");
    let OpenDocument::Sheets(opened) = &document else {
        panic!("открыта не таблица");
    };
    let book = opened.session.model();
    let layout = book.layout(book.first_sheet().unwrap()).unwrap();
    let widths: Vec<_> = layout
        .widths
        .iter()
        .map(|(column, width)| (*column, *width))
        .collect();
    assert_eq!(widths, [(1, 96.0), (2, 96.0)]);
    let heights: Vec<_> = layout
        .heights
        .iter()
        .map(|(row, height)| (*row, *height))
        .collect();
    assert_eq!(heights, [(1, 30.0), (2, 30.0)]);
    for wrong in [
        json!({"op": "set_size", "at": "B:B"}),
        json!({"op": "set_size", "at": "B:B", "height": 30}),
        json!({"op": "set_size", "at": "B:B", "width": -1}),
        json!({"op": "set_size", "at": "2:2", "height": 5000}),
    ] {
        let error = run(&mut document, json!([wrong]), RU).unwrap_err();
        assert_eq!(error.code, ErrorCode::InvalidRequest, "{wrong}");
    }

    let mut deck = blank(DocumentKind::Slides);
    let shape = items(&deck, Some("#1"), RU).unwrap()[1].at.clone();
    let list = json!([{"op": "set_frame", "at": shape, "x": 36, "rotation": -45}]);
    let changes = run(&mut deck, list, RU).unwrap();
    assert!(changes[0].2.ends_with(", 315°"), "{changes:?}");
}

#[test]
fn markdown() {
    let source = "# План\r\n\r\n- [ ] первое\r\n- [x] второе\r\n\r\nтекст";
    let mut document = markdown_file(source);
    let outline = overview(&document, RU).outline;
    let found: Vec<_> = outline
        .iter()
        .map(|item| (&*item.at, &*item.text))
        .collect();
    assert_eq!(found, [("h1", "План"), ("t1", "первое"), ("t2", "второе")]);
    let list = json!([
        {"op": "set_text", "at": "h1", "text": "Отчёт"},
        {"op": "set_task", "at": "t1", "done": true},
        {"op": "replace_text", "at": "6", "find": "текст", "with": "готово"},
        {"op": "insert_after", "at": "6", "text": "конец"},
        {"op": "delete", "at": "4"},
    ]);
    run(&mut document, list, RU).unwrap();
    let bytes = document.write().unwrap();
    let expected = "# Отчёт\r\n\r\n- [x] первое\r\n\r\nготово\r\nконец";
    assert_eq!(String::from_utf8(bytes).unwrap(), expected);
    assert_eq!(texts(&document, Some("5:6"))[1].1, "конец");
}

#[test]
fn reopened_ocr_counts_as_text_on_an_otherwise_blank_page() {
    let mut doc = pdf_with_content("q Q");
    assert_eq!(overview(&doc, RU).outline[0].details["has_text"], false);
    run(&mut doc,json!([{"op":"add_text_layer","page":1,"rect":[10,200,100,20],"words":[{"text":"106","rect":[12,202,30,14],"confidence":90}]}]),RU).unwrap();
    let doc = OpenDocument::open(doc.write().unwrap(), &options(RU)).unwrap();
    assert_eq!(overview(&doc, RU).outline[0].details["has_text"], true);
}

#[test]
fn pdf_spelling_skips_redacted_text_and_ocr_without_changing_read() {
    fn mistakes(document: &OpenDocument, at: Option<&str>) -> Vec<String> {
        let own = ro_spelling::Own::default();
        let mut found = Vec::new();
        ro_commands::misspellings(document, at, RU, &own, &mut |issue| {
            found.push(issue.at);
            true
        })
        .unwrap();
        found
    }

    let mut document = pdf_with_content("BT /F 20 Tf 30 300 Td (recieve) Tj ET");
    let layer = edits(json!([{
        "op": "add_text_layer", "page": 1, "rect": [10, 200, 150, 20],
        "words": [
            {"text": "Малоко", "rect": [12, 202, 30.004, 14], "confidence": 95},
            {"text": "превет", "rect": [70, 202, 35, 14], "confidence": 95}
        ]
    }]));
    let add = plan(&document, &layer, LABEL, RU).unwrap();
    add.apply(&mut document).unwrap();
    assert_eq!(mistakes(&document, None), ["1/1", "1/w1", "1/w2"]);

    // Край первого слова OCR пересекает отметку всего на 0,004 пункта.
    let marks = edits(json!([
        {"op": "annotate", "shape": "redaction", "page": 1, "rect": [10, 60, 200, 80], "text": ""},
        {"op": "annotate", "shape": "redaction", "page": 1, "rect": [42, 200, 10, 20], "text": ""}
    ]));
    let mark = plan(&document, &marks, LABEL, RU).unwrap();
    mark.apply(&mut document).unwrap();
    assert_eq!(mistakes(&document, None), ["1/w2"]);
    assert!(mistakes(&document, Some("1/1")).is_empty());
    assert!(mistakes(&document, Some("1/w1")).is_empty());
    assert_eq!(texts(&document, Some("1/1"))[0].1, "recieve");
    assert_eq!(texts(&document, Some("1/w1"))[0].1, "Малоко");
}

#[test]
fn pdf_annotations_and_text_layer() {
    let mut document = pdf();
    let line = &items(&document, Some("1/1"), RU).unwrap()[0];
    assert_eq!(line.text, "Total: 50");
    let list = json!([
        {"op": "annotate", "page": 1, "shape": "note", "rect": [10, 10, 20, 20], "text": "Проверить"},
        {"op": "add_text_layer", "page": 1, "rect": [10, 200, 100, 20], "language": "rus",
         "words": [{"text": "Счёт", "rect": [12, 202, 30, 14], "confidence": 90}]},
    ]);
    let changes = run(&mut document, list, RU).unwrap();
    let mark = changes[0].0.clone();
    assert_eq!(texts(&document, Some(&mark))[0].1, "Проверить");
    let list = json!([{"op": "set_text", "at": mark, "text": "Готово"}]);
    let changes = run(&mut document, list, RU).unwrap();
    assert_eq!(changes, [change(&mark, "Проверить", "Готово")]);
    run(&mut document, json!([{"op": "delete", "at": mark}]), RU).unwrap();
    assert_eq!(overview(&document, RU).counts["annotations"], 0);

    // После закрытия и нового открытия тот же адрес доступен без Tesseract.
    let mut document = OpenDocument::open(document.write().unwrap(), &options(RU)).unwrap();
    assert_eq!(texts(&document, Some("1/w1"))[0].1, "Счёт");
    let list = json!([{"op": "set_text", "at": "1/w1", "text": "Счет"}]);
    let changes = run(&mut document, list, RU).unwrap();
    assert_eq!(changes, [change("1/w1", "Счёт", "Счет")]);
    for (at, text) in [("1/w1", "два слова"), ("1/w2", "нет"), ("1/w0", "нет")] {
        let list = json!([{"op": "set_text", "at": at, "text": text}]);
        assert!(run(&mut document, list, RU).is_err(), "{at}");
    }
    let scope = ["1/w1".to_owned()];
    let inside: Edit =
        serde_json::from_value(json!({"op": "set_text", "at": "1/w1", "text": "x"})).unwrap();
    let outside: Edit =
        serde_json::from_value(json!({"op": "set_text", "at": "1/1", "text": "x"})).unwrap();
    assert!(is_within(&document, &inside, &scope));
    assert!(!is_within(&document, &outside, &scope));
}

/// Строка показана с адресом первого слова, поэтому ошибку распознавания
/// можно исправить в том же запросе, до записи файла.
#[test]
fn recognized_lines_give_word_addresses() {
    let word = |text: &str, x: i32, line: i32, confidence: i32| {
        json!({"text": text, "rect": [x, 202 + line * 10, 30, 8],
            "confidence": confidence, "line": line})
    };
    let words = [
        word("Счёт", 12, 0, 90),
        word("№7", 44, 0, 41),
        word("Март", 12, 1, 95),
    ];
    let list = json!([
        {"op": "add_text_layer", "page": 1, "rect": [10, 200, 100, 20], "words": words},
        {"op": "set_text", "at": "1/w3", "text": "март"},
    ]);
    let mut document = pdf();
    let plan = plan(&document, &edits(list), LABEL, RU).unwrap();
    assert_eq!(plan.changes[0].rect, Some([12.0, 202.0, 62.0, 8.0]));
    assert_eq!(plan.changes[2].rect, None);
    let shown: Vec<(&str, &str)> = plan
        .changes
        .iter()
        .map(|change| (change.at.as_str(), change.after.as_str()))
        .collect();
    assert_eq!(
        shown,
        [("1/w1", "Счёт №7"), ("1/w3", "Март"), ("1/w3", "март")]
    );
    plan.apply(&mut document).unwrap();
    let doubts = warnings(&document, RU);
    assert_eq!(
        doubts,
        ["сверьте со сканом распознанные слова: 1 (1/w2 №7)"]
    );
    // После чтения слова остаются адресуемыми, как и до записи.
    let saved = OpenDocument::open(document.write().unwrap(), &options(RU)).unwrap();
    let saved: Vec<String> = texts(&saved, Some("1"))
        .into_iter()
        .map(|(_, text)| text)
        .collect();
    assert_eq!(saved, ["Total: 50", "Счёт", "№7", "март"]);
}

#[test]
fn failed_list_changes_nothing() {
    let mut document = markdown_file("раз два раз");
    let before = document.write().unwrap();
    let cases = [
        (
            json!({"op": "replace_text", "find": "раз", "with": "x"}),
            ErrorCode::InvalidRequest,
        ),
        (
            json!({"op": "replace_text", "find": "нет", "with": "x"}),
            ErrorCode::NotFound,
        ),
        (
            json!({"op": "set_text", "at": "9", "text": "x"}),
            ErrorCode::NotFound,
        ),
        (
            json!({"op": "fill", "from": "A1", "to": "A2"}),
            ErrorCode::Unsupported,
        ),
    ];
    for (wrong, code) in cases {
        let list = json!([{"op": "replace_text", "find": "два", "with": "2"}, wrong]);
        let error = run(&mut document, list, RU).unwrap_err();
        assert_eq!((error.code, error.edit), (code, Some(1)), "{error}");
        assert_ne!(error.localize(RU), error.to_string());
        assert_eq!(document.write().unwrap(), before);
    }
    let second = json!([{"op": "replace_text", "find": "раз", "with": "три", "occurrence": 2}]);
    run(&mut document, second, RU).unwrap();
    assert_eq!(document.write().unwrap(), "раз два три".as_bytes());
}

#[test]
fn plan_belongs_to_one_revision() {
    let mut document = markdown_file("один");
    let list = edits(json!([{"op": "set_text", "at": "1", "text": "два"}]));
    let old = plan(&document, &list, LABEL, RU).unwrap();
    let new = plan(&document, &list, LABEL, RU).unwrap();
    new.apply(&mut document).unwrap();
    assert_eq!(
        old.apply(&mut document).unwrap_err().code,
        ErrorCode::Conflict
    );
    let other = plan(&blank(DocumentKind::Markdown), &[], LABEL, RU).unwrap();
    assert!(other.apply(&mut document).is_err());
}

#[test]
fn search_ignores_case_and_keeps_context() {
    let text = "Начало. Общий ИТОГ за месяц.";
    let (at, context) = ro_commands::search_text(text, "итог").unwrap();
    assert!(text[at..].starts_with("ИТОГ"));
    assert!(context.contains("Общий ИТОГ за"));
    assert_eq!(ro_commands::search_text(text, "нет"), None);
    let long = format!("{}цель{}", "а".repeat(100), "б".repeat(100));
    let (_, context) = ro_commands::search_text(&long, "ЦЕЛЬ").unwrap();
    assert_eq!(context.chars().count(), 40 + 4 + 40 + 2);
}

#[test]
fn equations() {
    let mut document = OpenDocument::open(ro_fixtures::equations(), &options(RU)).unwrap();
    let found = items(&document, Some("p2:p5"), RU).unwrap().into_iter();
    let found: Vec<_> = found
        .map(|item| item.details["equations"].clone())
        .collect();
    assert_eq!(
        found,
        [
            json!([{"latex": r"\frac{a_1}{b+c}"}, {"text": "E=mc", "read_only": true}]),
            json!([{"latex": r"\begin{pmatrix}1 & 0 \\ 0 & 1\end{pmatrix}"}]),
            json!([{"latex": r"\sum_{i=1}^n{a_i}"}]),
            json!([{"latex": r"\begin{cases}x+y&=3 \\ x-y&=1\end{cases}"}]),
        ]
    );
    let edit = |at: &str, latex: &str| json!([{"op": "set_equation", "at": at, "latex": latex}]);
    let changes = run(&mut document, edit("p4", r"\prod_{k} a_k"), RU).unwrap();
    assert_eq!(
        changes,
        [change("p4", r"\sum_{i=1}^n{a_i}", r"\prod_k{a_k}")]
    );
    let mut code = |list: serde_json::Value| run(&mut document, list, RU).unwrap_err().code;
    // В абзаце две формулы, а номер не указан.
    assert_eq!(code(edit("p2", "x")), ErrorCode::InvalidRequest);
    assert_eq!(code(edit("p1", "x")), ErrorCode::NotFound);
    assert_eq!(code(edit("p3", r"\frac{")), ErrorCode::InvalidRequest);
    let second = json!([{"op": "set_equation", "at": "p2", "latex": "x", "number": 2}]);
    assert_eq!(code(second), ErrorCode::Unsupported);
    // Текст без формулы стёр бы её молча.
    let text = json!([{"op": "set_text", "at": "p3", "text": ""}]);
    assert_eq!(code(text), ErrorCode::Unsupported);
    let new = json!([{"op": "insert_equation", "at": "p1", "latex": "E=mc^2"}]);
    let changes = run(&mut document, new, RU).unwrap();
    assert_eq!(changes, [change("p1", "", "E=mc^2")]);
}

#[test]
fn pagination_format_roundtrip_and_scope() {
    let mut document = blank(DocumentKind::Writer);
    let at = texts(&document, None)[0].0.clone();
    let changes = run(&mut document,json!([{"op":"format","at":at,"keep_lines":true,"keep_next":true,"page_break_before":false,"widow_control":false}]),RU).unwrap();
    assert!(changes[0].2.contains("не разрывать абзац"));
    let OpenDocument::Writer(doc) =
        OpenDocument::open(document.write().unwrap(), &options(RU)).unwrap()
    else {
        panic!("ожидался DOCX")
    };
    let format = &doc.session.model().paragraphs()[0].format;
    assert_eq!(format.keep_lines, Some(true));
    assert_eq!(format.keep_with_next, Some(true));
    assert_eq!(format.page_break_before, Some(false));
    assert_eq!(format.widow_control, Some(false));
    let mut sheet = blank(DocumentKind::Sheets);
    assert!(
        run(
            &mut sheet,
            json!([{"op":"format","at":"A1","keep_lines":false}]),
            RU
        )
        .is_err()
    );
}

#[test]
fn writer_layout_values_and_bad_margins() {
    let mut doc = blank(DocumentKind::Writer);
    let at = texts(&doc, None)[0].0.clone();
    let edit = |key: &str, v: &str| json!({"op":"format","at":at,"layout":key,"layout_value":v});
    run(
        &mut doc,
        json!([
            edit("multiple", "1,5"),
            edit("tabs", "36 72,5 108"),
            edit("first", "12"),
            edit("footer", "Стр. {PAGE}"),
            edit("columns", "2")
        ]),
        RU,
    )
    .unwrap();
    let OpenDocument::Writer(copy) =
        OpenDocument::open(doc.write().unwrap(), &options(RU)).unwrap()
    else {
        panic!()
    };
    assert_eq!(copy.session.model().last_section.columns.count, 2);
    assert_eq!(
        copy.session.model().paragraphs()[0].format.tabs,
        [720, 1450, 2160].map(ro_writer::TabStop::left)
    );
    assert_eq!(
        copy.session.model().paragraphs()[0].format.line,
        Some(ro_writer::LineSpacing::Multiple(360))
    );
    for (key, v) in [
        ("margin_left", "1000"),
        ("tab", "-1"),
        ("tabs", ""),
        ("tabs", "72 36"),
        ("tabs", "36 36"),
        ("tabs", "36 NaN"),
        ("columns", "0"),
        ("before", "NaN"),
    ] {
        assert!(run(&mut doc, json!([edit(key, v)]), RU).is_err());
    }
}

#[test]
fn writer_sizes_by_paragraph() {
    let mut doc = OpenDocument::open(
        include_bytes!("../../../fixtures/synthetic/W01.docx").as_slice(),
        &options(RU),
    )
    .unwrap();
    let edit =
        |at: &str, key: &str, v: &str| json!({"op":"format","at":at,"layout":key,"layout_value":v});
    assert!(run(&mut doc, json!([edit("p4", "column_width", "299")]), RU).is_err());
    assert!(run(&mut doc, json!([edit("p3", "image_wrap", "around")]), RU).is_err());
    run(
        &mut doc,
        json!([
            edit("p3", "image_height", "60"),
            edit("p3", "image_wrap", "left"),
            edit("p4", "column_width", "180")
        ]),
        RU,
    )
    .unwrap();
    let OpenDocument::Writer(copy) =
        OpenDocument::open(doc.write().unwrap(), &options(RU)).unwrap()
    else {
        panic!()
    };
    let model = copy.session.model();
    assert_eq!(model.tables[0].widths, [3600, 2400]);
    assert_eq!(
        model.paragraphs()[2].content.objects()[0].image_wrap,
        Some(ro_writer::ImageWrap::Left)
    );
    assert_eq!(
        model.paragraphs()[2].content.objects()[0].size,
        Some((120., 60.))
    );
}

#[test]
fn writer_crops_and_turns_a_picture_by_paragraph() {
    let bytes = include_bytes!("../../../fixtures/synthetic/W01.docx").as_slice();
    let mut doc = OpenDocument::open(bytes, &options(RU)).unwrap();
    let edit = |key: &str, v: &str| json!({"op":"format","at":"p3","layout":key,"layout_value":v});
    for (key, value) in [
        ("image_crop", "10 0"),
        ("image_crop", "60 0 60 0"),
        ("image_crop", "NaN 0 0 0"),
        ("image_rotation", "45"),
        ("image_correction", "1"),
        ("image_correction", "1 2 3"),
        ("image_correction", "-100.001 0"),
        ("image_correction", "0 NaN"),
    ] {
        assert!(run(&mut doc, json!([edit(key, value)]), RU).is_err());
    }
    run(
        &mut doc,
        json!([
            edit("image_height", "60"),
            edit("image_rotation", "90"),
            edit("image_crop", "0 25 0 0"),
            edit("image_correction", "10,5 -15"),
        ]),
        RU,
    )
    .unwrap();
    let OpenDocument::Writer(copy) =
        OpenDocument::open(doc.write().unwrap(), &options(RU)).unwrap()
    else {
        panic!()
    };
    let object = &copy.session.model().paragraphs()[2].content.objects()[0];
    // Верх повёрнутого рисунка — левый край изображения.
    assert_eq!(object.look.crop, [25_000, 0, 0, 0]);
    assert_eq!(object.look.correction.percent(), [10.5, -15.]);
    assert_eq!(object.look.rotation, 5_400_000);
    assert_eq!(object.size, Some((90., 60.)));
}

#[test]
fn writer_table_lines_by_address() {
    let bytes = include_bytes!("../../../fixtures/synthetic/W01.docx").as_slice();
    let mut doc = OpenDocument::open(bytes, &options(RU)).unwrap();
    for at in ["p4", "t1/c1", "t2/r1", "t1/r0", "t1/r3:r2", "t1/r5"] {
        assert!(run(&mut doc, json!([{"op":"insert_rows","at":at}]), RU).is_err());
    }
    run(
        &mut doc,
        json!([
            {"op":"insert_rows","at":"t1/r4"},
            {"op":"insert_columns","at":"t1/c2"},
            {"op":"delete_rows","at":"t1/r2:r3"}
        ]),
        RU,
    )
    .unwrap();
    let OpenDocument::Writer(copy) =
        OpenDocument::open(doc.write().unwrap(), &options(RU)).unwrap()
    else {
        panic!()
    };
    let model = copy.session.model();
    let table = &model.tables[0];
    assert_eq!((table.rows, table.columns), (2, 3));
    assert_eq!(table.widths, [1500, 1500, 3000]);
    let text = |row, column| model.cell(0, row, column).next().unwrap().visible_text();
    assert_eq!(text(0, 0), "Показатель");
    assert_eq!(text(0, 2), "Значение");
    assert_eq!(text(1, 0), "");
}

#[test]
fn writer_nests_tables_and_repeats_header_rows() {
    let bytes = include_bytes!("../../../fixtures/synthetic/W01.docx").as_slice();
    let mut doc = OpenDocument::open(bytes, &options(RU)).unwrap();
    let tables = |doc: &OpenDocument| {
        let copy = OpenDocument::open(doc.write().unwrap(), &options(RU)).unwrap();
        let OpenDocument::Writer(copy) = copy else {
            panic!()
        };
        copy.session.model().tables.clone()
    };
    let nested = json!([{"op":"add_table","at":"p4","values":[["а", "б"]]}]);
    assert_eq!(run(&mut doc, nested, RU).unwrap().len(), 2);
    let known = tables(&doc);
    assert_eq!((known.len(), known[0].nested), (2, 1));
    let is_inside = matches!(known[1].place, ro_writer::Place::Cell { table: 0, .. });
    assert!(is_inside);
    // Внешнюю таблицу вместе с вложенной удалить нельзя, вложенную можно.
    assert!(run(&mut doc, json!([{"op":"delete","at":"t1"}]), RU).is_err());
    let change = json!([
        {"op":"delete","at":"t2"},
        {"op":"set_header_rows","at":"t1","rows":1}
    ]);
    run(&mut doc, change, RU).unwrap();
    let known = tables(&doc);
    assert_eq!((known.len(), known[0].heading_rows()), (1, 1));
    let change = json!([{"op":"set_header_rows","at":"t1","rows":99}]);
    assert!(run(&mut doc, change, RU).is_err());
}

#[test]
fn writer_adds_and_deletes_tables() {
    let bytes = include_bytes!("../../../fixtures/synthetic/W01.docx").as_slice();
    let mut doc = OpenDocument::open(bytes, &options(RU)).unwrap();
    for edit in [
        json!({"op":"add_table","at":"p2","values":[]}),
        json!({"op":"add_table","at":"p2","values":[["а"]],"rect":[1,1,9,9]}),
        json!({"op":"delete","at":"t2"}),
        json!({"op":"delete","at":"t0"}),
    ] {
        assert!(run(&mut doc, json!([edit]), RU).is_err());
    }
    run(
        &mut doc,
        json!([
            {"op":"delete","at":"t1"},
            {"op":"add_table","at":"p2","values":[["Товар","Сумма"],["Бумага",12.5],["Итого"]]}
        ]),
        RU,
    )
    .unwrap();
    let OpenDocument::Writer(copy) =
        OpenDocument::open(doc.write().unwrap(), &options(RU)).unwrap()
    else {
        panic!()
    };
    let model = copy.session.model();
    assert_eq!(model.tables.len(), 1);
    assert_eq!((model.tables[0].rows, model.tables[0].columns), (3, 2));
    let text = |row, column| {
        let cell = model.cell(0, row, column).next().unwrap();
        cell.visible_text()
    };
    assert_eq!(text(1, 1), "12,5");
    assert_eq!(text(2, 1), "");
}

#[test]
fn writer_table_borders_apply_to_one_table() {
    let bytes = include_bytes!("../../../fixtures/synthetic/W01.docx").as_slice();
    let mut doc = OpenDocument::open(bytes, &options(RU)).unwrap();
    let hide = |at| json!([{"op":"set_table_borders","at":at,"visible":false}]);
    for at in ["t0", "t2", "p2", "t1/r1c1"] {
        assert!(run(&mut doc, hide(at), RU).is_err());
    }
    let changes = run(&mut doc, hide("t1"), RU).unwrap();
    assert_eq!(
        changes,
        [("t1".into(), "Все границы".into(), "Нет границ".into())]
    );
    let seen = items(&doc, None, RU).unwrap();
    let cells = seen.iter().filter(|item| item.details.contains_key("cell"));
    assert_eq!(cells.clone().count(), 6);
    for cell in cells {
        assert_eq!(cell.details.get("table_borders"), Some(&json!(false)));
    }
    let change = json!([{"op":"set_table_borders","at":"t1","visible":true}]);
    let changes = run(&mut doc, change, Language::English).unwrap();
    assert_eq!(changes[0].2, "All borders");
    let hide_side =
        |side: &str| json!([{"op":"set_table_borders","at":"t1","visible":false,"side":side}]);
    assert!(run(&mut doc, hide_side("bad"), RU).is_err());
    assert!(
        serde_json::from_value::<Edit>(
            json!({"op":"set_table_borders","at":"t1","visible":false,"side":null})
        )
        .is_err()
    );
    let changes = run(&mut doc, hide_side("inside_h"), RU).unwrap();
    assert!(changes[0].2.contains("inside_v"));
    assert!(!changes[0].2.contains("inside_h"));
    for cell in items(&doc, None, RU)
        .unwrap()
        .iter()
        .filter(|item| item.details.contains_key("cell"))
    {
        assert_eq!(cell.details["table_border_sides"]["inside_h"], false);
        assert_eq!(cell.details["table_border_sides"]["right"], true);
        assert!(!cell.details.contains_key("table_borders"));
    }
}

#[test]
fn writer_merges_and_splits_cells() {
    let bytes = include_bytes!("../../../fixtures/synthetic/W01.docx").as_slice();
    let mut doc = OpenDocument::open(bytes, &options(RU)).unwrap();
    for edit in [
        json!({"op":"merge_cells","at":"t1/r1c1","to":"t1/r1c1"}),
        json!({"op":"merge_cells","at":"t1/r1c1","to":"t1/r1c3"}),
        json!({"op":"merge_cells","at":"t1/r1c1","to":"t2/r1c2"}),
        json!({"op":"merge_cells","at":"t1/r0c1","to":"t1/r1c2"}),
        json!({"op":"merge_cells","at":"t1/r1","to":"t1/r2"}),
        json!({"op":"split_cell","at":"t1/r1c1"}),
        json!({"op":"split_cell","at":"p4"}),
    ] {
        assert!(run(&mut doc, json!([edit]), RU).is_err());
    }
    let merge = json!([{"op":"merge_cells","at":"t1/r2c2","to":"t1/r1c1"}]);
    let changes = run(&mut doc, merge, RU).unwrap();
    assert_eq!(changes[0].0, "t1/r1c1");
    assert!(changes[0].1.starts_with("Показатель | Значение\n"));
    assert!(changes[0].2.starts_with("Показатель\nЗначение\n"));
    let OpenDocument::Writer(copy) =
        OpenDocument::open(doc.write().unwrap(), &options(RU)).unwrap()
    else {
        panic!()
    };
    let model = copy.session.model();
    assert_eq!(model.tables[0].spans[&(0, 0)], (2, 2));
    assert_eq!(model.cell(0, 0, 0).count(), 4);
    let mut copy = OpenDocument::Writer(copy);
    // Текст блока пережил удаление его первой строки и не числится удалённым.
    let shrink = json!([{"op":"delete_rows","at":"t1/r1"}]);
    let shrink = plan(&copy, &edits(shrink), LABEL, RU).unwrap();
    assert!(shrink.changes.iter().all(|change| change.before.is_empty()));
    let seen = items(&copy, None, RU).unwrap();
    let cell = seen.iter().find_map(|item| item.details.get("cell"));
    assert_eq!(
        cell,
        Some(&json!({"table":1,"row":1,"column":1,"rows":2,"columns":2}))
    );
    // Любой адрес внутри ячейки называет её целиком.
    let split = json!([{"op":"split_cell","at":"t1/r2c2"}]);
    let changes = run(&mut copy, split, RU).unwrap();
    assert_eq!(changes.len(), 3);
    assert_eq!(changes[2].2, "новая ячейка: строка 2, столбец 2");
    let fill = json!([{"op":"set_text","at":changes[2].0,"text":"42"}]);
    run(&mut copy, fill, RU).unwrap();
    let copy = OpenDocument::open(copy.write().unwrap(), &options(RU)).unwrap();
    let OpenDocument::Writer(copy) = copy else {
        panic!()
    };
    let model = copy.session.model();
    assert!(model.tables[0].spans.is_empty());
    assert_eq!(model.cell(0, 1, 1).next().unwrap().visible_text(), "42");
}

#[test]
fn sheets_rows_are_sorted() {
    let mut document = blank(DocumentKind::Sheets);
    let sheet = overview(&document, RU).outline[0].text.clone();
    let at = |place: &str| format!("{sheet}!{place}");
    let list = json!([
        {"op": "set_cells", "at": "A1:C5", "values": [
            ["Товар", "Цена", "Двойная"],
            ["чай", 10, "=B2*2"],
            ["сок", 30, "=B3*2"],
            ["кофе", 30, "=B4*2"],
            ["вода", null, "=B5*2"],
        ]},
        {"op": "set_cells", "at": "E1", "values": [["=C2"]]},
    ]);
    run(&mut document, list, RU).unwrap();
    let keys = json!([{"column": "b", "descending": true}, {"column": "A"}]);
    let list = json!([{"op": "sort", "at": at("A1:C5"), "keys": keys, "header": true}]);
    let changes = run(&mut document, list.clone(), RU).unwrap();
    // Формулы переехали со своими строками и следствиями не считаются,
    // формула вне диапазона читает прежний адрес.
    assert_eq!(
        changes,
        [
            change(
                &at("A2:C5"),
                "строки 2, 3, 4, 5",
                "прежние строки по порядку: 4, 3, 2, 5. Перемещено: 2"
            ),
            change(&at("E1"), "20", "60"),
        ]
    );
    let names: Vec<String> = texts(&document, Some(&at("A1:A5")))
        .into_iter()
        .map(|(_, text)| text)
        .collect();
    assert_eq!(names, ["Товар", "кофе", "сок", "чай", "вода"]);
    let formula = &items(&document, Some(&at("C4")), RU).unwrap()[0];
    assert_eq!(formula.details["formula"], "=B4*2");
    // Повтор ничего не меняет.
    let same = plan(&document, &edits(list), LABEL, RU).unwrap();
    assert!(same.changes.is_empty() && same.consequences.is_empty());

    let refused = |document: &OpenDocument, place: &str, column: &str| {
        let list = json!([
            {"op": "sort", "at": at(place), "keys": [{"column": column}], "header": false},
        ]);
        let error = plan(document, &edits(list), LABEL, RU).err().unwrap();
        assert_eq!(error.edit, Some(0));
        (error.code, error.localize(RU))
    };
    for (place, column, text) in [
        ("A2", "A", "нужен диапазон"),
        ("A2:B5", "C", "столбец C не входит"),
        ("A2:B5", "1", "буквы столбца"),
    ] {
        let (code, found) = refused(&document, place, column);
        assert_eq!(code, ErrorCode::InvalidRequest);
        assert!(found.contains(text), "{found}");
    }
    let list = json!([{"op": "set_cells", "at": at("B6"), "values": [["=СУММ(B2:B5)"]]}]);
    run(&mut document, list, RU).unwrap();
    let (code, found) = refused(&document, "A2:C6", "A");
    assert_eq!(code, ErrorCode::Unsupported);
    assert!(found.contains(&at("B6")), "{found}");
}

#[test]
fn sheets_filter_is_visible_to_both_transports_and_idempotent() {
    let mut document = blank(DocumentKind::Sheets);
    let list = json!([
        {"op":"set_cells","at":"A1","values":[["Товар","Цена"],["чай",7],["сок",5],["Чай",4]]},
        {"op":"filter","at":"A1:B4","column":"a","value":"чай"}
    ]);
    let changes = run(&mut document, list.clone(), RU).unwrap();
    assert_eq!(changes.last().unwrap().2, "A = чай, скрыто строк 1");
    let outline = overview(&document, RU).outline;
    assert_eq!(outline[0].details["filter"]["column"], "A");
    assert_eq!(outline[0].details["filter"]["hidden_rows"], 1);
    let price = items(&document, Some("B3"), RU).unwrap();
    assert_eq!(price[0].details["filtered"], true);
    let same = plan(&document, &edits(json!([list[1]])), LABEL, RU).unwrap();
    assert!(same.changes.is_empty());
    let clear = json!([{"op":"clear_filter","at":"A1:B4"}]);
    let changes = run(&mut document, clear.clone(), RU).unwrap();
    assert_eq!(changes.last().unwrap().2, "без фильтра");
    let same = plan(&document, &edits(clear), LABEL, RU).unwrap();
    assert!(same.changes.is_empty());
    for (column, value) in [("A", ""), ("C", "чай"), ("2", "7")] {
        let list = json!([{"op":"filter","at":"A1:B4","column":column,"value":value}]);
        let error = plan(&document, &edits(list), LABEL, RU).err().unwrap();
        assert_eq!(error.code, ErrorCode::InvalidRequest);
    }
}

#[test]
fn sheets_filter_conditions_are_described_as_they_were_given() {
    let mut document = blank(DocumentKind::Sheets);
    let cells = json!([
        {"op":"set_cells","at":"A1","values":[["Товар","Цена"],["чай",5],["сок",7],["чайник",9],["кофе",12]]}
    ]);
    run(&mut document, cells, RU).unwrap();
    let criteria = json!([
        {"column":"A","when":"begins","value":"чай","or":{"when":"equal","value":"кофе"}},
        {"column":"B","when":"between","value":"6","value2":"10"}
    ]);
    let request = json!([{"op":"filter_values","at":"A1:B5","criteria":criteria}]);
    run(&mut document, request.clone(), RU).unwrap();
    let outline = overview(&document, RU).outline;
    let details = &outline[0].details["filter"];
    assert_eq!(details["hidden_rows"], 3);
    assert_eq!(details["criteria"][0]["or"]["value"], "кофе");
    assert_eq!(details["criteria"][1]["and"]["when"], "less_or_equal");
    let again = plan(&document, &edits(request), LABEL, RU).unwrap();
    assert!(again.changes.is_empty());
    for wrong in [
        json!({"column":"A"}),
        json!({"column":"A","when":"between","value":"1"}),
        json!({"column":"A","when":"blank","value":"1"}),
        json!({"column":"A","when":"top","value":"3","and":{"when":"blank"}}),
        json!({"column":"A","when":"larger","value":"3"}),
        json!({"column":"A","values":["чай"],"value":"3"}),
        json!({"column":"A","group":"quarter","values":["2026-Q5"]}),
    ] {
        let list = json!([{"op":"filter_values","at":"A1:B5","criteria":[wrong]}]);
        assert!(plan(&document, &edits(list), LABEL, RU).is_err());
    }
}

#[test]
fn sheets_filter_values_checks_columns_and_is_order_independent() {
    let mut document = blank(DocumentKind::Sheets);
    let list = json!([
        {"op":"set_cells","at":"A1","values":[["Товар","Цена"],["чай",7],["сок",5],["Чай",4],["кофе",7]]},
        {"op":"filter_values","at":"A1:B5","criteria":[{"column":"b","values":["7","5"]},{"column":"A","values":["чай","сок"]}]}
    ]);
    run(&mut document, list, RU).unwrap();
    let outline = overview(&document, RU).outline;
    let details = &outline[0].details["filter"];
    assert_eq!(details["hidden_rows"], 2);
    assert_eq!(details["criteria"][0]["column"], "A");
    assert!(details.get("column").is_none());
    let request = |criteria: serde_json::Value| {
        edits(json!([{"op":"filter_values","at":"A1:B5","criteria":criteria}]))
    };
    let same =
        request(json!([{"column":"A","values":["сок","чай"]},{"column":"B","values":["5","7"]}]));
    assert!(
        plan(&document, &same, LABEL, RU)
            .unwrap()
            .changes
            .is_empty()
    );
    for bad in [
        json!([]),
        json!([{"column":"C","values":["x"]}]),
        json!([{"column":"A","values":[]}]),
        json!([{"column":"A","values":["x","X"]}]),
        json!([{"column":"A","values":["x"]},{"column":"a","values":["y"]}]),
    ] {
        let error = plan(&document, &request(bad), LABEL, RU).err().unwrap();
        assert_eq!(error.code, ErrorCode::InvalidRequest);
    }
}

#[test]
fn writer_border_color_and_width() {
    let bytes = include_bytes!("../../../fixtures/synthetic/W01.docx").as_slice();
    let mut doc = OpenDocument::open(bytes, &options(RU)).unwrap();
    let change = json!({"op":"set_table_borders","at":"t1","side":"inside_v","visible":true,"color":"#14AABB","width_pt":1.125});
    for (field, bad) in [
        ("color", json!("red")),
        ("width_pt", json!(0.1)),
        ("width_pt", json!(12.125)),
        ("width_pt", json!(1.12)),
        ("visible", json!(false)),
    ] {
        let mut edit = change.clone();
        edit[field] = bad;
        assert!(run(&mut doc, json!([edit]), RU).is_err());
    }
    assert!(
        run(
            &mut doc,
            json!([{"op":"set_table_borders","at":"t1","visible":true,"width_pt":1}]),
            RU
        )
        .is_err()
    );
    let changes = run(&mut doc, json!([change]), RU).unwrap();
    assert!(changes[0].1.contains("#808080"));
    assert!(changes[0].2.contains("inside_v #14AABB 1.125"));
    let seen = items(&doc, None, RU).unwrap();
    let cell = seen
        .iter()
        .find(|item| item.details.contains_key("cell"))
        .unwrap();
    assert_eq!(
        cell.details["table_border_styles"]["inside_v"],
        json!({"color":"#14AABB","width_pt":1.125})
    );
}

#[test]
fn sheets_filter_uses_formatted_formula_results_in_both_languages() {
    let mut document = blank(DocumentKind::Sheets);
    run(&mut document,json!([
        {"op":"set_cells","at":"A1","values":[["Доля","Процент"],[12.51,"=A2/100"],[12.52,"=A3/100"],[13,"=A4/100"]]},
        {"op":"format","at":"B2:B4","number_format":"0.0%"}
    ]),RU).unwrap();
    for lang in Language::ALL {
        let row = items(&document, Some("B2"), lang).unwrap();
        assert_eq!(row[0].details["filter_value"], "12.5%");
    }
    run(
        &mut document,
        json!([{"op":"filter","at":"A1:B4","column":"B","value":"12.5%"}]),
        RU,
    )
    .unwrap();
    let outline = overview(&document, RU).outline;
    assert_eq!(outline[0].details["filter"]["hidden_rows"], 1);
    let hidden = items(&document, Some("A4"), RU).unwrap();
    assert_eq!(hidden[0].details["filtered"], true);
}

#[test]
fn transfer_slides_reports_stable_addresses_and_rejects_bad_groups() {
    let mut document = blank(DocumentKind::Slides);
    let list = json!([
        {"op":"transfer_slides","slides":["#2","s256"],"gap":3,"copy":true},
        {"op":"transfer_slides","slides":["#4","s257"],"gap":1,"copy":false}
    ]);
    let changes = run(&mut document, list, RU).unwrap();
    assert_eq!(
        changes,
        [
            change("s258", "s256", "3"),
            change("s259", "s257", "4"),
            change("s257", "2", "1"),
            change("s259", "4", "2")
        ]
    );
    for bad in [
        json!({"slides":[],"gap":1}),
        json!({"slides":["#1","s257"],"gap":1}),
        json!({"slides":["#1"],"gap":6}),
        json!({"slides":["#5"],"gap":2}),
        json!({"slides":["s258"],"gap":1,"section":"section2"}),
    ] {
        let mut op = bad;
        op["op"] = json!("transfer_slides");
        op["copy"] = json!(false);
        assert!(run(&mut document, json!([op]), RU).is_err());
    }
}

#[test]
fn sheets_filter_dates_and_chained_time_formulas() {
    let mut document = blank(DocumentKind::Sheets);
    let list = json!([
        {"op":"set_cells","at":"A1","values":[["Дата","Часы","Доля","Время"],[45292,12,"=B2/24","=C2+1/4"],[45293,12,"=B3/24","=C3+1/4"],[45292,10,"=B4/24","=C4+1/4"]]},
        {"op":"format","at":"A2:A4","number_format":"dd.mm.yyyy"},
        {"op":"format","at":"D2:D4","number_format":"hh:mm"}
    ]);
    run(&mut document, list, RU).unwrap();
    for lang in Language::ALL {
        let dates = items(&document, Some("A2"), lang).unwrap();
        assert_eq!(dates[0].details["filter_value"], "2024-01-01");
        let time = items(&document, Some("D2"), lang).unwrap();
        assert_eq!(time[0].details["filter_value"], "18:00");
    }
    let request = json!([{"op":"filter_values","at":"A1:D4","criteria":[{"column":"A","values":["2024-01-01"]},{"column":"D","values":["18:00"]}]}]);
    run(&mut document, request.clone(), RU).unwrap();
    assert_eq!(
        overview(&document, RU).outline[0].details["filter"]["hidden_rows"],
        2
    );
    assert!(
        plan(&document, &edits(request), LABEL, RU)
            .unwrap()
            .changes
            .is_empty()
    );
}

#[test]
fn sheets_filter_multiple_months_and_year_with_column_criteria() {
    let mut doc = blank(DocumentKind::Sheets);
    let list = json!([
        {"op":"set_cells","at":"A1","values":[["Дата","Товар"],[45292,"чай"],[45323,"кофе"],[45352,"чай"],[45658,"чай"]]},
        {"op":"format","at":"A2:A5","number_format":"dd.mm.yyyy hh:mm"}
    ]);
    run(&mut doc, list, RU).unwrap();
    let request = |group: &str, values: Vec<&str>| json!([{"op":"filter_values","at":"A1:B5","criteria":[{"column":"A","group":group,"values":values},{"column":"B","values":["чай"]}]}]);
    let months = request("month", vec!["2024-01", "2024-02"]);
    run(&mut doc, months.clone(), RU).unwrap();
    let outline = overview(&doc, RU).outline;
    assert_eq!(
        outline[0].details["filter"]["criteria"][0]["group"],
        "month"
    );
    assert_eq!(outline[0].details["filter"]["hidden_rows"], 3);
    assert!(
        plan(&doc, &edits(months), LABEL, RU)
            .unwrap()
            .changes
            .is_empty()
    );
    run(&mut doc, request("year", vec!["2024"]), RU).unwrap();
    let outline = overview(&doc, RU).outline;
    assert_eq!(outline[0].details["filter"]["criteria"][0]["group"], "year");
    assert_eq!(outline[0].details["filter"]["hidden_rows"], 2);
    let mixed = request("mixed", vec!["2024-01-01", "2024-02", "2025"]);
    run(&mut doc, mixed.clone(), RU).unwrap();
    let outline = overview(&doc, RU).outline;
    assert_eq!(
        outline[0].details["filter"]["criteria"][0]["group"],
        "mixed"
    );
    assert_eq!(outline[0].details["filter"]["hidden_rows"], 2);
    assert!(
        plan(&doc, &edits(mixed), LABEL, RU)
            .unwrap()
            .changes
            .is_empty()
    );
    for day in [
        "2024-02-30",
        "2023-02-29",
        "2024-00-15",
        "2024-12-00",
        "2024-02-1",
        "2024-02-+1",
    ] {
        let err = plan(&doc, &edits(request("mixed", vec!["2025", day])), LABEL, RU)
            .err()
            .unwrap();
        assert_eq!(err.code, ErrorCode::InvalidRequest);
    }
    for (group, value) in [
        ("mixed", "2024"),
        ("month", "2024-00"),
        ("month", "2024-13"),
        ("month", "2024-1"),
        ("year", "2024-01"),
        ("year", "1899"),
        ("week", "2024"),
    ] {
        let err = plan(&doc, &edits(request(group, vec![value])), LABEL, RU)
            .err()
            .unwrap();
        assert_eq!(err.code, ErrorCode::InvalidRequest);
    }
}

#[test]
fn writer_changes_section_break_kind() {
    let bytes = include_bytes!("../../../fixtures/synthetic/W01.docx").as_slice();
    let mut doc = OpenDocument::open(bytes, &options(RU)).unwrap();
    let change =
        |at: &str, v: &str| json!([{"op":"format","at":at,"layout":"section","layout_value":v}]);
    assert!(run(&mut doc, change("p4", "continuous"), RU).is_err());
    assert!(run(&mut doc, change("p1", "bad"), RU).is_err());
    for (value, continuous) in [("continuous", true), ("true", false), ("odd_page", false)] {
        run(&mut doc, change("p1", value), RU).unwrap();
        assert_eq!(
            items(&doc, None, RU).unwrap()[0].details["section_continuous"],
            continuous
        );
    }
    run(&mut doc, change("p1", "false"), RU).unwrap();
    assert!(
        items(&doc, None, RU).unwrap()[0]
            .details
            .get("section_continuous")
            .is_none()
    );
}

#[test]
fn writer_tracks_changes_and_resolves_them_all() {
    let mut doc = blank(DocumentKind::Writer);
    run(
        &mut doc,
        json!([
            {"op":"set_text","at":"p1","text":"Итог: 37 рублей"},
            {"op":"track_changes","enabled":true,"author":"Агент"},
            {"op":"replace_text","at":"p1","find":"37","with":"50"}
        ]),
        RU,
    )
    .unwrap();
    let OpenDocument::Writer(opened) = &doc else {
        panic!()
    };
    let model = opened.session.model();
    assert_eq!(model.paragraphs()[0].current_text(), "Итог: 50 рублей");
    assert!(model.revisions().iter().all(|r| r.mark.author == "Агент"));
    let other = json!([{"op":"resolve_revision","author":"Другой","accept":true}]);
    assert!(run(&mut doc, other, RU).is_err());
    let all = json!([{"op":"resolve_revision","accept":false}]);
    run(&mut doc, all, RU).unwrap();
    let OpenDocument::Writer(opened) = &doc else {
        panic!()
    };
    let model = opened.session.model();
    assert!(!model.has_revisions());
    assert_eq!(model.paragraphs()[0].text(), "Итог: 37 рублей");
}

#[test]
fn writer_restriction_stops_edits_until_it_is_lifted() {
    let mut doc = blank(DocumentKind::Writer);
    let list = json!([
        {"op":"set_text","at":"p1","text":"Итог: 37 рублей"},
        {"op":"protect","mode":"tracked_changes","password":"ключ"},
        {"op":"replace_text","at":"p1","find":"37","with":"50"}
    ]);
    run(&mut doc, list, RU).unwrap();
    for refused in [
        json!([{"op":"format","at":"p1","bold":true}]),
        json!([{"op":"resolve_revision","accept":true}]),
        json!([{"op":"track_changes","enabled":false}]),
        json!([{"op":"unprotect","password":"Ключ"}]),
    ] {
        assert!(run(&mut doc, refused.clone(), RU).is_err(), "{refused}");
    }
    let list = json!([
        {"op":"unprotect","password":"ключ"},
        {"op":"resolve_revision","accept":true}
    ]);
    run(&mut doc, list, RU).unwrap();
    let OpenDocument::Writer(opened) = &doc else {
        panic!()
    };
    let model = opened.session.model();
    assert!(model.protection.is_none());
    assert_eq!(model.paragraphs()[0].text(), "Итог: 50 рублей");
}

#[test]
fn sheets_shapes_are_created_changed_and_saved() {
    let mut document = blank(DocumentKind::Sheets);
    let list = json!([
        {"op": "insert_shape", "at": "D2", "shape": "text", "text": "Черновик", "size": 14},
        {"op": "insert_shape", "at": "D8", "shape": "arrow", "arrows": "both"},
        {"op": "set_shape", "at": "Лист1/shape1", "fill": "accent2", "to": "E3", "width": 120, "height": 40},
        {"op": "set_shape_effects", "at": "Лист1/shape1", "shadow": true},
    ]);
    run(&mut document, list, RU).unwrap();
    let shape = &items(&document, Some("Лист1/shape1"), RU).unwrap()[0];
    assert_eq!((&*shape.kind, shape.text.as_str()), ("shape", "Черновик"));
    assert_eq!(shape.details["shape"], "text");
    assert_eq!(shape.details["cell"], "Лист1!E3");
    // У линии текста нет.
    let list = json!([{"op": "set_shape", "at": "Лист1/shape2", "text": "нет"}]);
    assert!(run(&mut document, list, RU).is_err());
    let saved = document.write().unwrap();
    let mut again = OpenDocument::open(saved, &options(RU)).unwrap();
    let list = json!([{"op": "delete", "at": "Лист1/shape2"}]);
    run(&mut again, list, RU).unwrap();
    let outline = overview(&again, RU).outline;
    assert_eq!(outline.iter().filter(|own| own.kind == "shape").count(), 1);
}

#[test]
fn sheets_charts_are_created_changed_and_saved() {
    let mut document = blank(DocumentKind::Sheets);
    let list = json!([
        {"op": "set_cells", "at": "A1:C3", "values": [
            ["", "План", "Факт"], ["Январь", 10, 12.5], ["Февраль", 20, 18],
        ]},
        {"op": "insert_chart", "at": "E2", "data": "A1", "title": "Продажи"},
        {"op": "set_chart", "at": "Лист1/chart1", "kind": "line", "series": [
            {"index": 2, "color": "#D96B12", "kind": "column", "second_axis": true},
        ]},
    ]);
    run(&mut document, list, RU).unwrap();
    let chart = &items(&document, Some("Лист1/chart1"), RU).unwrap()[0];
    assert_eq!(chart.text, "Продажи");
    assert_eq!(chart.details["kind"], "line");
    assert_eq!(chart.details["data"], "Лист1!A1:C3");
    assert_eq!(chart.details["series"], json!(["План", "Факт"]));
    // У прочитанной диаграммы меняется вид, а место и ряды остаются.
    let saved = document.write().unwrap();
    let mut again = OpenDocument::open(saved, &options(RU)).unwrap();
    let outline = overview(&again, RU).outline;
    let at = &outline.iter().find(|own| own.kind == "chart").unwrap().at;
    let list = json!([{"op": "set_chart", "at": at, "kind": "pie", "to": "E10"}]);
    run(&mut again, list, RU).unwrap();
    let chart = &items(&again, Some(at), RU).unwrap()[0];
    assert_eq!(chart.details["cell"], "Лист1!E10");
    run(&mut again, json!([{"op": "delete", "at": at}]), RU).unwrap();
    assert_eq!(overview(&again, RU).counts["charts"], 0);
}

#[test]
fn slide_charts_keep_their_workbook_in_step() {
    let mut document = blank(DocumentKind::Slides);
    let list = json!([{"op": "insert_chart", "at": "#1", "title": "Продажи", "data": [
        ["", "План", "Факт", "Прогноз"], ["Январь", 10, 12.5, 11], ["Февраль", 20, 18, 21],
    ]}]);
    let at = run(&mut document, list, RU).unwrap()[0].0.clone();
    let chart = |document: &OpenDocument| {
        let found = items(document, Some(&at), RU).unwrap();
        (
            found[0].details["chart"].clone(),
            found[0].details["series"].clone(),
        )
    };
    // Рядов больше, чем категорий, но названия всё равно сверху.
    assert_eq!(
        chart(&document).0["names"],
        json!(["План", "Факт", "Прогноз"])
    );
    let list = json!([
        {"op": "set_chart", "at": at, "kind": "line", "series": [{"index": 1, "color": "#D96B12"}]},
        {"op": "set_chart", "at": at, "data": [
            ["", "План"], ["Январь", 10], ["Февраль", 25], ["Март", 30],
        ]},
    ]);
    run(&mut document, list, RU).unwrap();
    let (look, series) = chart(&document);
    assert_eq!(look["kind"], "line");
    assert_eq!(look["title"], "Продажи");
    assert_eq!(look["categories"], json!(["Январь", "Февраль", "Март"]));
    assert_eq!(series[0]["values"], json!([10.0, 25.0, 30.0]));
    // Прочитанная из файла диаграмма правится дальше.
    let saved = document.write().unwrap();
    let mut again = OpenDocument::open(saved, &options(RU)).unwrap();
    let list = json!([{"op": "set_chart", "at": at, "series_in": "rows"}]);
    run(&mut again, list, RU).unwrap();
    assert_eq!(
        chart(&again).0["names"],
        json!(["Январь", "Февраль", "Март"])
    );
}

#[test]
fn writer_charts_are_created_changed_and_saved() {
    let mut document = blank(DocumentKind::Writer);
    let list = json!([
        {"op": "insert_after", "at": "p1", "text": "Продажи по месяцам"},
        {"op": "insert_chart", "at": "p1", "title": "Продажи", "width": 300, "height": 200, "data": [
            ["", "План", "Факт"], ["Январь", 10, 12.5], ["Февраль", 20, 18], ["Март", 30, 31],
        ]},
    ]);
    run(&mut document, list, RU).unwrap();
    let chart = |document: &OpenDocument| {
        let found = items(document, Some("p1"), RU).unwrap();
        found[0].details["chart"].clone()
    };
    assert_eq!(chart(&document)["names"], json!(["План", "Факт"]));
    assert_eq!(chart(&document)["size"], json!([300.0, 200.0]));
    // Вторая диаграмма в том же абзаце сделала бы адрес неоднозначным.
    let list = json!([{"op": "insert_chart", "at": "p1", "data": [["", "А"], ["Б", 1]]}]);
    assert!(run(&mut document, list, RU).is_err());
    let saved = document.write().unwrap();
    let mut again = OpenDocument::open(saved, &options(RU)).unwrap();
    let before = chart(&again);
    assert_eq!(before["categories"], json!(["Январь", "Февраль", "Март"]));
    let list = json!([
        {"op": "set_chart", "at": "p1", "kind": "line", "width": 320, "height": 180},
        {"op": "set_chart", "at": "p1", "data": [["", "План"], ["Январь", 11], ["Февраль", 22]]},
    ]);
    run(&mut again, list, RU).unwrap();
    let saved = again.write().unwrap();
    let last = chart(&OpenDocument::open(saved, &options(RU)).unwrap());
    assert_eq!(last["kind"], "line");
    assert_eq!(last["title"], "Продажи");
    assert_eq!(last["values"], json!([[11.0, 22.0]]));
    assert_eq!(last["size"], json!([320.0, 180.0]));
    again.undo();
    assert_eq!(chart(&again), before);
}

#[test]
fn writer_shapes_are_created_changed_and_saved() {
    let mut document = blank(DocumentKind::Writer);
    let list = json!([
        {"op": "insert_shape", "at": "p1", "shape": "text", "text": "Черновик", "fill": "#FFF4CC"},
        {"op": "insert_shape", "at": "p1", "shape": "arrow", "wrap": "front", "x": 200, "y": 10},
        {"op": "set_shape", "at": "p1/shape1", "text": "Готово", "width": 120, "height": 40},
        {"op": "set_shape_effects", "at": "p1/shape1", "shadow": true},
    ]);
    run(&mut document, list, RU).unwrap();
    let shapes = |document: &OpenDocument| {
        let found = items(document, Some("p1"), RU).unwrap();
        found[0].details["shapes"].clone()
    };
    let before = shapes(&document);
    assert_eq!(before[0]["text"], "Готово");
    assert_eq!(before[0]["size"], json!([120.0, 40.0]));
    assert_eq!(before[0]["wrap"], "inline");
    assert_eq!(before[1]["wrap"], "front");
    // Две фигуры: адрес абзаца неоднозначен. Ячейки в документе нет.
    for wrong in [
        json!([{"op": "set_shape", "at": "p1", "fill": "accent2"}]),
        json!([{"op": "set_shape", "at": "p1/shape1", "to": "B2"}]),
        json!([{"op": "set_shape", "at": "p1/shape1", "x": 10}]),
    ] {
        assert!(run(&mut document, wrong, RU).is_err());
    }
    let saved = document.write().unwrap();
    let mut again = OpenDocument::open(saved, &options(RU)).unwrap();
    assert_eq!(shapes(&again), before);
    let list = json!([{"op": "delete", "at": "p1/shape2"}]);
    run(&mut again, list, RU).unwrap();
    assert_eq!(shapes(&again).as_array().unwrap().len(), 1);
}

#[test]
fn diagrams_are_created_changed_and_saved() {
    for (kind, at, own) in [
        (DocumentKind::Writer, "p1", "p1/shape1"),
        (DocumentKind::Sheets, "B2", "Лист1/shape1"),
    ] {
        let mut document = blank(kind);
        let list = json!([
            {"op": "insert_shape", "at": at, "shape": "process", "text": "План\n\tСрок\nГотово", "fill": "accent2"},
        ]);
        run(&mut document, list, RU).unwrap();
        let saved = document.write().unwrap();
        let mut again = OpenDocument::open(saved, &options(RU)).unwrap();
        let list =
            json!([{"op": "set_shape", "at": own, "shape": "cycle", "text": "Раз\nДва\nТри"}]);
        let changes = run(&mut again, list, RU).unwrap();
        assert!(changes[0].1.contains("process") && changes[0].1.contains("\tСрок"));
        // У схемы нет поворота и своего кегля.
        let list = json!([{"op": "set_shape", "at": own, "rotation": 30}]);
        assert!(run(&mut again, list, RU).is_err());
        let saved = again.write().unwrap();
        let mut last = OpenDocument::open(saved, &options(RU)).unwrap();
        let list = json!([{"op": "delete", "at": own}]);
        let changes = run(&mut last, list, RU).unwrap();
        assert!(changes[0].1.contains("cycle") && changes[0].1.contains("Три"));
    }
}

#[test]
fn slide_diagrams_are_created_changed_and_saved() {
    let mut document = blank(DocumentKind::Slides);
    let list = json!([
        {"op": "add_shape", "at": "#1", "shape": "process", "rect": [40, 80, 600, 300], "text": "План\n\tСрок\nГотово"},
    ]);
    let at = run(&mut document, list, RU).unwrap()[0].0.clone();
    let saved = document.write().unwrap();
    let mut again = OpenDocument::open(saved, &options(RU)).unwrap();
    let list = json!([
        {"op": "set_text", "at": at, "text": "Раз\nДва\nТри"},
        {"op": "set_look", "at": at, "shape": "cycle", "fill": "accent2"},
        {"op": "set_frame", "at": at, "width": 400},
    ]);
    let changes = run(&mut again, list, RU).unwrap();
    assert!(changes[0].1.contains("process") && changes[0].1.contains("\tСрок"));
    assert!(changes[1].2.contains("cycle") && changes[1].2.contains("Три"));
    let list = json!([{"op": "set_look", "at": at, "line": "accent1"}]);
    assert!(run(&mut again, list, RU).is_err());
    let saved = again.write().unwrap();
    let mut last = OpenDocument::open(saved, &options(RU)).unwrap();
    let list = json!([{"op": "set_text", "at": at, "text": "Один"}]);
    let changes = run(&mut last, list, RU).unwrap();
    assert!(changes[0].1.contains("cycle") && changes[0].1.contains("Три"));
}

#[test]
fn align_writer_range_then_whole_table() {
    let bytes = include_bytes!("../../../fixtures/synthetic/W01.docx").as_slice();
    let mut doc = OpenDocument::open(bytes, &options(RU)).unwrap();
    let range = |end: &str| json!([{"op":"align_table_cells","at":"t1/r1c1","to":end,"horizontal":"end","vertical":"bottom"}]);
    assert!(run(&mut doc, range("t2/r1c1"), RU).is_err());
    run(&mut doc, range("t1/r2c1"), RU).unwrap();
    let check = |doc: &OpenDocument, row, column| {
        let OpenDocument::Writer(w) = doc else {
            panic!()
        };
        w.session.model().tables[0].cell_align(row, column)
    };
    assert_eq!(check(&doc, 1, 0), ro_writer::CellAlign::Bottom);
    assert_eq!(check(&doc, 1, 1), ro_writer::CellAlign::Top);
    run(
        &mut doc,
        json!([{"op":"align_table_cells","at":"t1","horizontal":"center","vertical":"center"}]),
        RU,
    )
    .unwrap();
    assert_eq!(check(&doc, 1, 1), ro_writer::CellAlign::Center);
}

#[test]
fn slides_crop_by_address_rejects_mixed_edits() {
    let mut doc = blank(DocumentKind::Slides);
    let OpenDocument::Slides(own) = &mut doc else {
        unreachable!()
    };
    let deck = own.session.model();
    let slide = deck.slides[0].id;
    let media = ro_slides::Media {
        extension: "png",
        bytes: include_bytes!("../../editors/slides/assets/audio.png")
            .to_vec()
            .into(),
    };
    let tx = deck
        .add_picture(slide, "Фото", deck.middle(1000000, 1000000), media, "")
        .unwrap();
    own.session.commit(tx).unwrap();
    let shape = own.session.selection().shape.unwrap();
    let at = format!("{slide}/{shape}");
    let crop =
        |value: &str| json!({"op":"format","at":at,"layout":"image_crop","layout_value":value});
    let mut mixed = crop("0 10 0 0");
    mixed["bold"] = json!(true);
    for edit in [mixed, crop("100 0 0 0"), crop("0 NaN 0 0"), crop("5 10 5")] {
        assert!(run(&mut doc, json!([edit]), RU).is_err());
    }
    let adjust = |value: &str| json!({"op":"format","at":at,"layout":"image_correction","layout_value":value});
    let mut mixed = adjust("1 0");
    mixed["bold"] = json!(true);
    for edit in [mixed, adjust("0 101"), adjust("1 2 3 4")] {
        assert!(run(&mut doc, json!([edit]), RU).is_err());
    }
    run(&mut doc, json!([crop("10 5,5 0 0"), adjust("-5 25")]), RU).unwrap();
    let mut copy = OpenDocument::open(doc.write().unwrap(), &options(RU)).unwrap();
    let OpenDocument::Slides(own) = &copy else {
        unreachable!()
    };
    let c = own.session.model().shape(slide, shape).unwrap().crop;
    assert_eq!([c.left, c.top, c.right, c.bottom], [10000, 5500, 0, 0]);
    assert_eq!(
        own.session
            .model()
            .shape(slide, shape)
            .unwrap()
            .tone
            .correction
            .percent(),
        [-5., 25.]
    );
    run(&mut copy, json!([crop("none"), adjust("none")]), RU).unwrap();
    let OpenDocument::Slides(own) = &copy else {
        unreachable!()
    };
    assert_eq!(
        own.session.model().shape(slide, shape).unwrap().crop,
        Default::default()
    );
}

#[test]
fn transformation_preview_and_xlsx_copy_share_the_typed_result() {
    for language in Language::ALL {
        let mut document = blank(DocumentKind::Sheets);
        let source = overview(&document, language).outline[0].text.clone();
        let data = json!([{"op":"set_cells","at":format!("{source}!B2"),"values":[
            ["Region","Year","Price"],["East",2024,5],["West",2024,8],
            ["East",2023,90],["East",2024,"=D3*2"]
        ]}]);
        run(&mut document, data, language).unwrap();
        let report = json!([{"op":"transform_range","at":format!("{source}!B2:D6"),
        "name":"Result","plan":{
            "filters":[{"column":2,"kind":"number","test":"equal","value":"2024"}],
            "group_by":[1],"totals":[{"column":3,"function":"sum"}],
            "order_by":3,"descending":true
        }}]);
        run(&mut document, report.clone(), language).unwrap();
        for (cell, value) in [
            ("A2", json!("East")),
            ("B2", json!(2.0)),
            ("C2", json!(15.0)),
            ("C3", json!(8.0)),
        ] {
            let at = format!("Result!{cell}");
            let cell = &items(&document, Some(&at), language).unwrap()[0];
            assert_eq!(cell.details["value"], value);
            assert!(!cell.details.contains_key("formula"));
        }
        // Повторный запрос с тем же именем не добавит ещё один лист.
        assert!(plan(&document, &edits(report), LABEL, language).is_err());
    }
}

#[test]
fn split_and_convert_survive_a_copy_and_refuse_inconsistent_input() {
    for language in Language::ALL {
        let mut document = blank(DocumentKind::Sheets);
        run(
            &mut document,
            json!([{"op":"set_cells","at":"A1","values":[["Data"],["A|2"],["B|5"]]}]),
            language,
        )
        .unwrap();
        let report = json!([{"op":"transform_range","at":"A1:A3","name":"Parts","plan":{
            "split":{"column":1,"parts":2,"delimiter":"|"},
            "convert":[{"column":2,"kind":"number"}]
        }}]);
        let mut bad = report.clone();
        bad[0]["plan"]["split"]["parts"] = json!(3);
        assert!(plan(&document, &edits(bad), LABEL, language).is_err());
        run(&mut document, report, language).unwrap();
        assert_eq!(
            items(&document, Some("Parts!B3"), language).unwrap()[0].details["value"],
            json!(5.0)
        );
    }
}

#[test]
fn writer_spacing_distinguishes_auto_zero_and_inherited_values() {
    let mut doc = blank(DocumentKind::Writer);
    let at = texts(&doc, None)[0].0.clone();
    let edit = |key: &str, v: &str| json!({"op":"format","at":at,"layout":key,"layout_value":v});
    run(
        &mut doc,
        json!([edit("before", "auto"), edit("after", "0")]),
        RU,
    )
    .unwrap();
    let OpenDocument::Writer(copy) =
        OpenDocument::open(doc.write().unwrap(), &options(RU)).unwrap()
    else {
        panic!()
    };
    let f = &copy.session.model().paragraphs()[0].format;
    assert_eq!((f.auto_before, f.space_after), (Some(true), Some(0)));
    run(
        &mut doc,
        json!([edit("before", "inherit"), edit("after", "auto")]),
        RU,
    )
    .unwrap();
    let OpenDocument::Writer(copy) =
        OpenDocument::open(doc.write().unwrap(), &options(RU)).unwrap()
    else {
        panic!()
    };
    let f = &copy.session.model().paragraphs()[0].format;
    assert_eq!(
        (f.auto_before, f.space_before, f.auto_after),
        (None, None, Some(true))
    );
    assert!(run(&mut doc, json!([edit("left", "auto")]), RU).is_err());
    assert!(run(&mut doc, json!([edit("after", "automatic")]), RU).is_err());
    assert!(
        run(
            &mut doc,
            json!([{"op":"edit_style","style":"Normal","before":1,"before_mode":"auto"}]),
            RU
        )
        .is_err()
    );
}

#[test]
fn writer_style_auto_spacing_survives_an_explicit_zero_and_reset() {
    let mut doc = blank(DocumentKind::Writer);
    let at = texts(&doc, None)[0].0.clone();
    let edit = |v: &str| json!({"op":"format","at":at,"layout":"before","layout_value":v});
    run(
        &mut doc,
        json!([{"op":"edit_style","style":"Normal","before_mode":"auto","after":5},edit("0")]),
        RU,
    )
    .unwrap();
    let read = |doc: &OpenDocument| {
        let OpenDocument::Writer(copy) =
            OpenDocument::open(doc.write().unwrap(), &options(RU)).unwrap()
        else {
            panic!()
        };
        let d = copy.session.model();
        let style = d.style("Normal").unwrap();
        assert_eq!(style.own.paragraph.auto_before, Some(true));
        d.paragraph_format(&d.paragraphs()[0])
    };
    let f = read(&doc);
    assert_eq!(
        (f.space_before, f.auto_before, f.space_after),
        (Some(0), Some(false), Some(100))
    );
    run(&mut doc, json!([edit("inherit")]), RU).unwrap();
    assert_eq!(read(&doc).auto_before, Some(true));
}

#[test]
fn gfm_batch_preserves_bom_and_rolls_back_invalid_row() {
    let input = "\u{feff}# Итог\r\n\r\n| А | Б |\r\n|---|---|\r\n| 3 | 4 |";
    let mut doc = markdown_file(input);
    let list = json!([
        {"op":"insert_gfm_row","at":"3","row":1},
        {"op":"set_gfm_cell","at":"3","row":2,"column":1,"text":"`да|нет`"},
        {"op":"insert_gfm_column","at":"3","column":1,"before":true},
        {"op":"delete_gfm_column","at":"3","column":1},
        {"op":"align_gfm_column","at":"3","column":2,"alignment":"right"},
        {"op":"delete_gfm_row","at":"3","row":3}
    ]);
    run(&mut doc, list, RU).unwrap();
    let expected = input
        .replace("|---|---|", "|---|---:|")
        .replace("| 3 | 4 |", "|  `да\\|нет` |   |");
    assert_eq!(doc.write().unwrap(), expected.as_bytes());
    let bad = json!([{"op":"delete_gfm_column","at":"3","column":1},{"op":"delete_gfm_row","at":"3","row":1}]);
    assert!(run(&mut doc, bad, RU).is_err());
    assert_eq!(doc.write().unwrap(), expected.as_bytes());
}

#[test]
fn gfm_create_then_edit() {
    let mut doc = markdown_file("Итог");
    run(&mut doc,json!([{"op":"insert_gfm_table","at":"1","rows":2,"columns":2},{"op":"set_gfm_cell","at":"3","row":2,"column":2,"text":"да"}]),RU).unwrap();
    assert!(
        String::from_utf8(doc.write().unwrap())
            .unwrap()
            .contains("да")
    );
}

#[test]
fn pdf_link_commands_validate_targets_and_round_trip() {
    let mut doc = pdf();
    for invalid in [
        json!({"op":"add_pdf_link", "page":1, "rect":[10,20,50,12]}),
        json!({"op":"add_pdf_link", "page":1, "rect":[10,20,50,12], "url":"https://example.org/", "to_page":1}),
        json!({"op":"add_pdf_link", "page":1, "rect":[10,20,50,12], "to_page":0}),
        json!({"op":"add_pdf_link", "page":1, "rect":[10,20,50,12], "url":"file:///tmp/x"}),
        json!({"op":"set_pdf_link", "at":"1/l100", "to_page":1}),
    ] {
        assert!(plan(&doc, &edits(json!([invalid])), LABEL, RU).is_err());
    }
    run(
        &mut doc,
        json!([
            {"op":"add_pdf_link", "page":1, "rect":[10,20,50,12], "url":"https://example.org/"},
            {"op":"set_pdf_link", "at":"1/l1", "rect":[15,30,70,20]},
        ]),
        RU,
    )
    .unwrap();
    let found = items(&doc, Some("1/l1"), RU).unwrap();
    let value = serde_json::to_value(&found[0]).unwrap();
    assert_eq!(value["url"], "https://example.org/");
    assert_eq!(value["rect"], json!([15.0, 30.0, 70.0, 20.0]));
    run(&mut doc, json!([{"op":"delete","at":"1/l1"}]), RU).unwrap();
    assert!(items(&doc, Some("1/l1"), RU).is_err());
}

#[test]
fn pdf_duplicate_pages_uses_current_order_and_rejects_bad_lists_atomically() {
    let mut doc = pdf();
    let before = items(&doc, None, RU).unwrap();
    for pages in [
        json!([]),
        json!([0]),
        json!([3]),
        json!([1, 1]),
        json!([2, 1]),
    ] {
        let request = edits(json!([
            {"op":"add_page"},
            {"op":"duplicate_pages","pages":pages},
        ]));
        assert!(plan(&doc, &request, LABEL, RU).is_err());
        assert_eq!(items(&doc, None, RU).unwrap(), before);
    }
    let changes = run(
        &mut doc,
        json!([
            {"op":"add_page"},
            {"op":"add_page"},
            {"op":"duplicate_pages","pages":[1,3]},
        ]),
        RU,
    )
    .unwrap();
    assert_eq!(changes[2], change("4", "", "Total: 50"));
    assert_eq!(changes[3], change("5", "", ""));
    assert_eq!(items(&doc, Some("4/1"), RU).unwrap()[0].text, "Total: 50");
}

#[test]
fn pdf_renumber_preview_reports_the_old_and_new_values() {
    let document = pdf();
    let request = edits(json!([
        {"op":"add_page"},
        {"op":"add_page_labels","at":"1:2","prefix":"A-","digits":3},
        {"op":"move_page","at":"2","to":1},
        {"op":"add_page_labels","at":"1:2","prefix":"A-","digits":3,"renumber":true}
    ]));
    let prepared = plan(&document, &request, LABEL, RU).unwrap();
    let changes = &prepared.changes;
    let [first, second] = &changes[changes.len() - 2..] else {
        panic!()
    };
    assert_eq!(first.before, "A-002");
    assert_eq!(first.after, "A-001");
    assert_eq!(second.before, "A-001");
    assert_eq!(second.after, "A-002");
    assert_ne!(first.at, second.at);
    let missing = edits(json!([{"op":"add_page_labels","at":"1","renumber":true}]));
    assert!(plan(&document, &missing, LABEL, RU).is_err());
    assert!(!document.is_dirty());
}

/// Поля групп называются на языке книги.
#[test]
fn pivot_dates_are_grouped_by_commands() {
    let mut document = blank(DocumentKind::Sheets);
    let data = json!([
        {"op":"set_cells","at":"A1","values":[["Date","Sum"],["2024-01-15",1],["2024-08-15",2],["2025-01-15",4]],"interpret":true},
        {"op":"create_pivot","at":"A1:B4","to":"E3","name":"P","rows":["Date"],"values":[{"field":"Sum"}]},
        {"op":"set_pivot","at":"P","field":"Date","group":["months","years"]},
        {"op":"set_pivot","at":"P","rows":["Годы (Date)"],"columns":["Месяцы (Date)"]},
    ]);
    run(&mut document, data, Language::English).unwrap();
    let value = |at: &str| {
        items(&document, Some(at), Language::English).unwrap()[0].details["value"].clone()
    };
    assert_eq!(value("E5"), json!("2024"));
    assert_eq!([value("F4"), value("G4")], [json!("янв"), json!("авг")]);
    assert_eq!([value("F7"), value("H7")], [json!(5.0), json!(7.0)]);
    let data = json!([
        {"op":"set_pivot","at":"P","field":"Tax","formula":"ROUND(Sum*0.5,0)","rows":["Годы (Date)"],"columns":[],"values":[{"field":"Tax","name":"T"}]},
    ]);
    run(&mut document, data, Language::English).unwrap();
    let value = |at: &str| {
        items(&document, Some(at), Language::English).unwrap()[0].details["value"].clone()
    };
    assert_eq!(
        [value("F3"), value("F4"), value("F6")],
        [json!("T"), json!(2.0), json!(4.0)]
    );
    let data = json!([
        {"op":"set_pivot","at":"P","values":[{"field":"Sum","show":"difference_from","base_field":"Годы (Date)","base_item":"2024","name":"D"}]},
    ]);
    run(&mut document, data, Language::English).unwrap();
    assert_eq!(
        items(&document, Some("F5"), Language::English).unwrap()[0].details["value"],
        json!(1.0)
    );
    let outline = overview(&document, Language::English).outline;
    let own = outline.iter().find(|own| own.kind == "pivot").unwrap();
    assert_eq!(own.details["values"][0]["base_item"], "2024");
    let bad =
        json!([{"op":"set_pivot","at":"P","values":[{"field":"Sum","show":"running_total"}]}]);
    assert!(plan(&document, &edits(bad), LABEL, Language::English).is_err());
    let bad = json!([{"op":"set_pivot","at":"P","field":"Sum","formula":"1"}]);
    assert!(plan(&document, &edits(bad), LABEL, Language::English).is_err());
    let data = json!([{"op":"set_pivot","at":"P","field":"Tax","formula":""}]);
    run(&mut document, data, Language::English).unwrap();
    for group in [json!(["weeks"]), json!("years")] {
        let bad = json!([{"op":"set_pivot","at":"P","field":"Date","group":group}]);
        let bad: Result<Vec<Edit>, _> = serde_json::from_value(bad);
        assert!(bad.is_err() || plan(&document, &bad.unwrap(), LABEL, Language::English).is_err());
    }
}

/// Итоги групп получают свои функции, а список без имён возвращает обычный.
#[test]
fn pivot_group_totals_take_functions_by_commands() {
    for language in Language::ALL {
        let mut document = blank(DocumentKind::Sheets);
        let data = json!([
            {"op":"set_cells","at":"A1","values":[["City","Year","Qty"],["Omsk",2025,10],["Omsk",2026,20],["Tver",2026,5]]},
            {"op":"create_pivot","at":"A1","to":"F3","name":"P","rows":["City","Year"],"values":[{"field":"Qty"}]},
            {"op":"set_pivot","at":"P","field":"City","subtotals":["average","sum"]},
        ]);
        run(&mut document, data, language).unwrap();
        let value = |document: &OpenDocument, at: &str| {
            items(document, Some(at), language).unwrap()[0].details["value"].clone()
        };
        assert_eq!(value(&document, "G7"), json!(30.0));
        assert_eq!(value(&document, "G8"), json!(15.0));
        let outline = overview(&document, language).outline;
        let own = outline.iter().find(|item| item.kind == "pivot").unwrap();
        assert_eq!(own.details["subtotals"], json!({"City":["sum","average"]}));
        let reset = json!([{"op":"set_pivot","at":"P","field":"City","subtotals":[]}]);
        run(&mut document, reset, language).unwrap();
        assert_eq!(value(&document, "G4"), json!(30.0));
    }
}

/// Значения сводной ставятся друг под другом при создании и правке.
#[test]
fn pivot_values_go_on_rows_by_commands() {
    for language in Language::ALL {
        let mut document = blank(DocumentKind::Sheets);
        let data = json!([
            {"op":"set_cells","at":"A1","values":[["City","Qty"],["Omsk",10],["Omsk",20],["Tver",5]]},
            {"op":"create_pivot","at":"A1","to":"F3","name":"P","rows":["City"],"values_on_rows":true,
             "values":[{"field":"Qty"},{"field":"Qty","total":"count","name":"N"}]},
        ]);
        run(&mut document, data, language).unwrap();
        let value = |document: &OpenDocument, at: &str| {
            items(document, Some(at), language).unwrap()[0].details["value"].clone()
        };
        assert_eq!(value(&document, "G5"), json!(30.0));
        assert_eq!(value(&document, "G6"), json!(2.0));
        let outline = overview(&document, language).outline;
        let own = outline.iter().find(|item| item.kind == "pivot").unwrap();
        assert_eq!(own.details["values_on_rows"], json!(true));
        let back = json!([{"op":"set_pivot","at":"P","values_on_rows":false}]);
        run(&mut document, back, language).unwrap();
        assert_eq!(value(&document, "H4"), json!(2.0));
    }
}

/// Отступ прижимает текст к левому краю, а справа отсчитывается от правого.
#[test]
fn cell_indent_is_set_by_commands() {
    use ro_sheets::HorizontalAlign;
    for language in Language::ALL {
        let mut document = blank(DocumentKind::Sheets);
        let data = json!([
            {"op":"set_cells","at":"A1","values":[["a"],[5]]},
            {"op":"format","at":"A1","indent":2},
            {"op":"format","at":"A2","align":"end","indent":1},
        ]);
        run(&mut document, data, language).unwrap();
        let OpenDocument::Sheets(opened) = &document else {
            panic!("нужна книга");
        };
        let book = opened.session.model();
        let sheet = book.first_sheet().unwrap();
        let look = |row| {
            let key = ro_calc::CellKey::new(sheet, ro_calc::Cell::new(row, 0));
            let format = book.format(key);
            (format.horizontal, format.shown_indent())
        };
        assert_eq!(look(0), (HorizontalAlign::Left, 2));
        assert_eq!(look(1), (HorizontalAlign::Right, 1));
    }
}

/// Условие отбора задаётся по подписи, итогу и дате, а none его снимает.
#[test]
fn pivot_groups_are_filtered_by_commands() {
    for language in Language::ALL {
        let mut document = blank(DocumentKind::Sheets);
        let data = json!([
            {"op":"set_cells","at":"A1","interpret":true,"values":[
                ["City","Date","Qty"],["Omsk","2026-01-05",10],["Omsk","2026-02-05",20],["Tver","2026-03-05",5]]},
            {"op":"create_pivot","at":"A1","to":"F3","name":"P","rows":["City"],"values":[{"field":"Qty","name":"Total"}]},
            {"op":"set_pivot","at":"P","field":"City","filter":{"by":"top","value":1}},
        ]);
        run(&mut document, data, language).unwrap();
        let value = |document: &OpenDocument, at: &str| {
            items(document, Some(at), language).unwrap()[0].details["value"].clone()
        };
        assert_eq!(value(&document, "G5"), json!(30.0));
        let outline = overview(&document, language).outline;
        let own = outline.iter().find(|item| item.kind == "pivot").unwrap();
        let wanted = json!({"City":{"by":"top","value":1.0,"unit":"items","measure":"Total"}});
        assert_eq!(own.details["filter"], wanted);
        let mut set = |edit: serde_json::Value| {
            let edit = json!([{"op":"set_pivot","at":"P","field":"City","filter":edit}]);
            run(&mut document, edit, language).unwrap();
            value(&document, "G5")
        };
        assert_eq!(
            set(json!({"by":"value","test":"less","value":"10"})),
            json!(5.0)
        );
        assert_eq!(
            set(json!({"by":"label","test":"begins","value":"o"})),
            json!(30.0)
        );
        assert_eq!(set(json!({"by":"none"})), json!(5.0));
        let dates = json!([
            {"op":"set_pivot","at":"P","rows":["Date"]},
            {"op":"set_pivot","at":"P","field":"Date",
             "filter":{"by":"label","test":"between","value":"2026-02-01","other":"2026-03-31"}},
        ]);
        run(&mut document, dates, language).unwrap();
        assert_eq!(value(&document, "G6"), json!(25.0));
        let period = json!([{"op":"set_pivot","at":"P","field":"Date","filter":{"by":"period","value":"month2"}}]);
        run(&mut document, period, language).unwrap();
        let outline = overview(&document, language).outline;
        let own = outline.iter().find(|item| item.kind == "pivot").unwrap();
        let wanted = json!({"by":"period","value":"month2"});
        assert_eq!(own.details["filter"]["Date"], wanted);
        let wrong = json!([{"op":"set_pivot","at":"P","field":"Date","filter":{"by":"period","value":"month13"}}]);
        assert!(run(&mut document, wrong, language).is_err());
        let wrong = json!([{"op":"set_pivot","at":"P","field":"Date","filter":{"by":"value","test":"begins","value":1}}]);
        assert!(run(&mut document, wrong, language).is_err());
    }
}

/// Числа поля складываются в диапазоны, нулевой шаг их снимает.
#[test]
fn pivot_numbers_are_put_into_ranges_by_commands() {
    for language in Language::ALL {
        let mut document = blank(DocumentKind::Sheets);
        let data = json!([
            {"op":"set_cells","at":"A1","values":[["Age","Qty"],[21,1],[25,2],[34,4]]},
            {"op":"create_pivot","at":"A1","to":"F3","name":"P","rows":["Age"],"values":[{"field":"Qty"}]},
            {"op":"set_pivot","at":"P","field":"Age","ranges":{"step":10,"start":20,"end":40}},
        ]);
        run(&mut document, data, language).unwrap();
        let value = |document: &OpenDocument, at: &str| {
            items(document, Some(at), language).unwrap()[0].details["value"].clone()
        };
        assert_eq!(value(&document, "F4"), json!("20-29"));
        assert_eq!(value(&document, "G4"), json!(3.0));
        assert_eq!(value(&document, "F5"), json!("30-40"));
        let none = json!([{"op":"set_pivot","at":"P","field":"Age","ranges":{"step":0}}]);
        run(&mut document, none, language).unwrap();
        assert_eq!(value(&document, "G5"), json!(2.0));
    }
}

/// Даты складываются по неделям с заданного дня.
#[test]
fn pivot_dates_are_put_into_weeks_by_commands() {
    for language in Language::ALL {
        let mut document = blank(DocumentKind::Sheets);
        let data = json!([
            {"op":"set_cells","at":"A1","values":[["Day","Qty"],["2026-01-07",1],["2026-01-11",2],["2026-01-12",4]],"interpret":true},
            {"op":"create_pivot","at":"A1","to":"F3","name":"P","rows":["Day"],"values":[{"field":"Qty"}]},
            {"op":"set_pivot","at":"P","field":"Day","ranges":{"step":7,"start":"2026-01-05"}},
        ]);
        run(&mut document, data, language).unwrap();
        let value =
            |at: &str| items(&document, Some(at), language).unwrap()[0].details["value"].clone();
        assert_eq!(value("G4"), json!(3.0));
        assert_eq!(value("G5"), json!(4.0));
        let outline = overview(&document, language).outline;
        let pivot = outline.iter().find(|own| own.kind == "pivot").unwrap();
        assert_eq!(
            pivot.details["ranges"],
            json!({"Day": {"step": 7.0, "start": "2026-01-05"}})
        );
        let wrong =
            json!([{"op":"set_pivot","at":"P","field":"Day","ranges":{"step":7,"start":"x"}}]);
        assert!(run(&mut document, wrong, language).is_err());
    }
}

/// Итоги уходят под группы, подписи повторяются и объединяются.
#[test]
fn pivot_labels_are_laid_out_by_commands() {
    for language in Language::ALL {
        let mut document = blank(DocumentKind::Sheets);
        let data = json!([
            {"op":"set_cells","at":"A1","values":[["City","Kind","Qty"],["Omsk","a",1],["Omsk","b",2],["Tver","a",4]]},
            {"op":"create_pivot","at":"A1","to":"F3","name":"P","rows":["City","Kind"],"values":[{"field":"Qty"}]},
            {"op":"set_pivot","at":"P","subtotals_below":true},
        ]);
        run(&mut document, data, language).unwrap();
        let value = |document: &OpenDocument, at: &str| {
            items(document, Some(at), language).unwrap()[0].details["value"].clone()
        };
        assert_eq!(value(&document, "G7"), json!(3.0));
        let data = json!([{"op":"set_pivot","at":"P","layout":"tabular","repeat_labels":true}]);
        run(&mut document, data, language).unwrap();
        assert_eq!(value(&document, "F5"), json!("Omsk"));
        let data = json!([{"op":"set_pivot","at":"P","merge_labels":true}]);
        run(&mut document, data, language).unwrap();
        let merged = items(&document, Some("F5"), language).unwrap();
        assert!(merged.is_empty(), "{merged:?}");
    }
}

/// Значения поля собираются в группу и разбираются.
#[test]
fn pivot_items_are_joined_by_commands() {
    for language in Language::ALL {
        let mut document = blank(DocumentKind::Sheets);
        let data = json!([
            {"op":"set_cells","at":"A1","values":[["City","Qty"],["Omsk",1],["Tver",2],["Tula",4]]},
            {"op":"create_pivot","at":"A1","to":"F3","name":"P","rows":["City"],"values":[{"field":"Qty"}]},
            {"op":"set_pivot","at":"P","field":"City","join":{"items":["tver","Tula"],"name":"West"}},
        ]);
        run(&mut document, data, language).unwrap();
        let value = |document: &OpenDocument, at: &str| {
            items(document, Some(at), language).unwrap()[0].details["value"].clone()
        };
        assert_eq!(value(&document, "F6"), json!("West"));
        assert_eq!(value(&document, "G6"), json!(6.0));
        let wrong =
            json!([{"op":"set_pivot","at":"P","field":"City","join":{"items":["Omsk","Kursk"]}}]);
        assert!(run(&mut document, wrong, language).is_err());
        let release = json!([{"op":"set_pivot","at":"P","field":"City2","release":[]}]);
        run(&mut document, release, language).unwrap();
        assert_eq!(value(&document, "F5"), json!("Tula"));
        assert_eq!(value(&document, "G5"), json!(4.0));
    }
}

/// Сводная по модели строится, меняется и обновляется без отдельного чтения
/// модели.
#[test]
fn a_model_pivot_table_is_built_by_commands() {
    for language in Language::ALL {
        let mut document = blank(DocumentKind::Sheets);
        let data = json!([
            {"op":"set_cells","at":"A1","values":[["City","Qty"],["Omsk",10],["Tver",5],["Omsk",7]]},
            {"op":"create_table","at":"A1:B4","name":"Sales","header":true},
            {"op":"set_model_table","name":"Sales","sheet":"Sales"},
            {"op":"set_measure","at":"Sales","name":"Mean","formula":"AVERAGE(Sales[Qty])"},
            {"op":"create_pivot","at":"ThisWorkbookDataModel","to":"E3","name":"P",
             "rows":["Sales[City]"],"values":[{"field":"[Mean]"}]},
        ]);
        run(&mut document, data, language).unwrap();
        let value = |document: &OpenDocument, at: &str| {
            items(document, Some(at), language).unwrap()[0].details["value"].clone()
        };
        assert_eq!(value(&document, "F4"), json!(8.5));
        let outline = overview(&document, language).outline;
        let pivot = outline.iter().find(|own| own.kind == "pivot").unwrap();
        assert_eq!(pivot.details["source"], "ThisWorkbookDataModel");
        assert_eq!(
            pivot.details["values"][0],
            json!({"name":"Mean","field":"[Mean]"})
        );

        let data = json!([
            {"op":"set_cells","at":"B3","values":[[1]]},
            {"op":"refresh_pivots","at":"P"},
            {"op":"set_pivot","at":"P","values":[{"field":"Sales[Qty]","total":"max","name":"Top"}]},
            {"op":"set_pivot","at":"P","field":"Sales[City]","hidden":["Omsk"]},
        ]);
        run(&mut document, data, language).unwrap();
        assert_eq!(value(&document, "E4"), json!("Tver"));
        assert_eq!(value(&document, "F4"), json!(1.0));
        assert_eq!(value(&document, "F5"), json!(1.0));
        // Порядок городов по числу: Тверь с единицей встаёт первой.
        let data = json!([
            {"op":"set_model_column","at":"Sales","name":"City","sort_by":"Qty"},
            {"op":"set_pivot","at":"P","field":"Sales[City]","hidden":[]},
        ]);
        run(&mut document, data, language).unwrap();
        assert_eq!(value(&document, "E4"), json!("Tver"));
        assert_eq!(value(&document, "E5"), json!("Omsk"));
        let data = json!([
            {"op":"set_model_column","at":"Sales","name":"City","sort_by":""},
            {"op":"refresh_pivots","at":"P"},
        ]);
        run(&mut document, data, language).unwrap();
        assert_eq!(value(&document, "E4"), json!("Omsk"));
        let bad = json!([{"op":"set_pivot","at":"P","rows":["[Mean]"]}]);
        assert!(plan(&document, &edits(bad), LABEL, language).is_err());
        let bad = json!([{"op":"set_pivot","at":"P","source":"Sales"}]);
        assert!(plan(&document, &edits(bad), LABEL, language).is_err());
    }
}

#[test]
fn queries_and_the_model_answer_in_both_languages() {
    for language in Language::ALL {
        let mut document = blank(DocumentKind::Sheets);
        let data = json!([
            {"op":"set_cells","at":"A1","values":[["Id","Qty"],[1,10],[2,5],[1,7]]},
            {"op":"create_table","at":"A1:B4","name":"Sales","header":true},
            {"op":"set_query","name":"Source","over":"Sales"},
            {"op":"set_query","name":"Totals","text":
                "Table.Group(Source, {\"Id\"}, {{\"Qty\", each List.Sum([Qty]), type number}})"},
            {"op":"load_query","at":"Totals","sheet":"Result"},
            {"op":"set_model_table","name":"Sales","sheet":"Sales"},
            {"op":"set_measure","at":"Sales","name":"All","formula":"SUM(Sales[Qty])"},
            {"op":"load_dax","name":"Dax","text":"ROW(\"x\", [All] * 2)"},
        ]);
        run(&mut document, data, language).unwrap();
        let value = |document: &OpenDocument, at: &str| {
            items(document, Some(at), language).unwrap()[0].details["value"].clone()
        };
        assert_eq!(value(&document, "Result!B2"), json!(17.0));
        assert_eq!(value(&document, "Dax!A2"), json!(44.0));
        let outline = overview(&document, language).outline;
        let kinds: Vec<&str> = outline.iter().map(|own| own.kind.as_ref()).collect();
        assert!(kinds.contains(&"query") && kinds.contains(&"measure"));

        for (bad, part) in [
            (json!([{"op":"set_query","name":"x","text":"let"}]), "1"),
            (json!([{"op":"set_query","name":"x"}]), "text"),
            (json!([{"op":"remove_query","at":"Source"}]), "Totals"),
            (json!([{"op":"set_model_table","name":"x"}]), "sheet"),
            (
                json!([{"op":"set_relation","from":"Sales","to":"Sales[Id]"}]),
                "Sales",
            ),
        ] {
            let error = plan(&document, &edits(bad), LABEL, language).err().unwrap();
            let message = ro_i18n::Localize::localize(&error, language);
            assert!(message.contains(part), "{message}");
        }
    }
}
