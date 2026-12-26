//! Ответы для чтения в терминале.

use ro_agent_access::Response;
use ro_agent_access::contract::{
    ApplyResult, CapabilitiesResult, Checked, Decision, InspectResult, ItemStatus, MergeResult,
    PreviewResult, ProposeResult, TabsResult, VerifyResult,
};
use ro_commands::{Change, Item};
use ro_i18n::{Language, Phrase, tr};
use serde_json::Value;

pub fn render(response: &Response, language: Language) -> String {
    match response {
        Response::Capabilities(result) => capabilities(result, language),
        Response::Inspect(result) => inspect(result, language),
        Response::Read(result) => {
            let field = |item: &serde_json::Map<String, serde_json::Value>, name: &str| {
                let value = item.get(name).and_then(|value| value.as_str());
                value.unwrap_or_default().to_owned()
            };
            let mut output = String::new();
            for item in &result.items {
                let formula = match field(item, "formula") {
                    formula if formula.is_empty() => String::new(),
                    formula => format!("\t{formula}"),
                };
                let (at, text) = (field(item, "at"), field(item, "text"));
                output.push_str(&format!("{at}\t{text}{formula}\n"));
            }
            output + &more(result.next_cursor.as_deref(), language)
        }
        Response::Search(result) => {
            let lines = result.matches.iter();
            let lines = lines.map(|found| format!("{}\t{}\n", found.at, found.context));
            lines.collect::<String>() + &more(result.next_cursor.as_deref(), language)
        }
        Response::Spelling(result) => {
            let lines = result.mistakes.iter().map(|found| {
                let hints = found.suggestions.join(", ");
                format!("{}\t{}\t{hints}\t{}\n", found.at, found.word, found.context)
            });
            lines.collect::<String>() + &more(result.next_cursor.as_deref(), language)
        }
        Response::Preview(result) => preview(result, language),
        Response::Apply(result) => apply(result, language),
        Response::Batch(result) => {
            let mut output = String::new();
            for item in &result.items {
                let status = status(item.status);
                let path = item.result.as_ref().map(|result| result.path.clone());
                let message = item.error.as_ref().map(|error| error.message.clone());
                let details = path.or(message).unwrap_or_default();
                output.push_str(&format!(
                    "{}\t{}\t{details}\n",
                    item.id,
                    status.get(language)
                ));
            }
            output
        }
        Response::Verify(result) => verify(result, language),
        Response::Export(result) => {
            let title = match result.repeated {
                true => language.pick("Уже записано", "Already written"),
                false => language.pick("Записано", "Written"),
            };
            let files = result.files.iter().map(|file| file.path.clone());
            list(title, files) + &warnings(&result.warnings, language)
        }
        Response::Merge(result) => merged(result, language),
        Response::Snapshot(result) => {
            let (page, size) = (result.page, result.size);
            if let Some(image) = &result.image {
                return tr!(
                    language,
                    "Изображение {image}, страница {page}, PNG, {size} байт. Данные в Base64 доступны с --json\n",
                    "Image {image}, page {page}, PNG, {size} bytes. Use --json to get the Base64 data\n"
                );
            }
            tr!(
                language,
                "Страница {page}, PNG, {size} байт. Изображение есть в ответе с --json, в файл его пишет export\n",
                "Page {page}, PNG, {size} bytes. The image is in the answer with --json, export writes it to a file\n"
            )
        }
        Response::Folder(result) => {
            let mut output = String::new();
            for file in &result.files {
                let message = file.error.as_ref().map(|error| error.message.clone());
                let details = message.unwrap_or_else(|| file.outputs.join(", "));
                let status = status(file.status).get(language);
                output.push_str(&format!("{}\t{status}\t{details}\n", file.path));
            }
            if result.truncated {
                output.push_str(language.pick("… есть ещё файлы\n", "… there are more files\n"));
            }
            output
        }
        Response::Compare(result) => {
            let (path, insertions, deletions) = (&result.path, result.insertions, result.deletions);
            tr!(
                language,
                "Записан {path}\nВставок: {insertions}, удалений: {deletions}\n",
                "Written {path}\nInsertions: {insertions}, deletions: {deletions}\n"
            ) + &warnings(&result.warnings, language)
        }
        Response::Tabs(result) => tabs(result, language),
        Response::Propose(result) => proposed(result, language),
    }
}

fn tabs(result: &TabsResult, language: Language) -> String {
    let mut output = String::new();
    for tab in &result.tabs {
        let state = match tab.unsaved {
            true => language.pick("есть несохранённые правки", "unsaved changes"),
            false => "",
        };
        let file = tab.file.as_deref().unwrap_or_default();
        output.push_str(&format!("{}\t{}\t{state}\t{file}\n", tab.path, tab.name));
    }
    if let Some(note) = &result.note {
        output.push_str(&format!("{note}\n"));
    }
    output
}

fn proposed(result: &ProposeResult, language: Language) -> String {
    let head = match result.decision {
        Decision::Waiting => language.pick(
            "Пользователь ещё не решил. Повторите ту же команду",
            "The user has not decided yet. Repeat the same command",
        ),
        Decision::Accepted => language.pick("Правки применены", "The edits are applied"),
        Decision::Rejected => {
            language.pick("Пользователь отказался", "The user rejected the edits")
        }
        Decision::Outdated => language.pick(
            "Документ изменился, прочитайте его заново",
            "The document has changed, read it again",
        ),
    };
    let consequences = language.pick("Следствия", "Consequences");
    format!("{head}\n")
        + &changes(&result.changes, language.pick("Изменения", "Changes"))
        + &changes(&result.consequences, consequences)
        + &checked(&result.checked, language)
        + &warnings(&result.warnings, language)
}

fn status(status: ItemStatus) -> Phrase {
    match status {
        ItemStatus::Done => Phrase::new("готово", "done"),
        ItemStatus::Failed => Phrase::new("ошибка", "failed"),
        ItemStatus::Skipped => Phrase::new("пропущено", "skipped"),
        ItemStatus::Cancelled => Phrase::new("отменено", "cancelled"),
    }
}

fn merged(result: &MergeResult, language: Language) -> String {
    let count = result.count;
    let title = match result.repeated {
        true => tr!(
            language,
            "Уже записано документов: {count}",
            "Documents already written: {count}"
        ),
        false => tr!(
            language,
            "Записано документов: {count}",
            "Documents written: {count}"
        ),
    };
    let more = result.files_truncated.then(|| "…".to_owned());
    let files = result.files.iter().map(|file| file.path.clone());
    let missing = language.pick("Нет столбцов для полей", "Fields without a column");
    list(&title, files.chain(more))
        + &list(missing, result.missing.iter().cloned())
        + &warnings(&result.warnings, language)
}

fn more(cursor: Option<&str>, language: Language) -> String {
    match cursor {
        Some(cursor) => tr!(
            language,
            "… есть продолжение: --cursor {cursor}\n",
            "… there is more: --cursor {cursor}\n"
        ),
        None => String::new(),
    }
}

fn list(title: &str, lines: impl Iterator<Item = String>) -> String {
    let lines: String = lines.map(|line| format!("  {line}\n")).collect();
    if lines.is_empty() {
        lines
    } else {
        format!("{title}:\n{lines}")
    }
}

fn warnings(warnings: &[String], language: Language) -> String {
    let title = language.pick("Предупреждения", "Warnings");
    list(title, warnings.iter().cloned())
}

fn changes(changes: &[Change], title: &str) -> String {
    list(
        title,
        changes.iter().map(|change| {
            let at = change.copy_at.as_ref().unwrap_or(&change.at);
            let line = format!("{at}: {} → {}", change.before, change.after);
            match change.doubts.is_empty() {
                true => line,
                false => format!("{line} ({})", change.doubts.join("; ")),
            }
        }),
    )
}

fn checked(checked: &[Checked], language: Language) -> String {
    list(
        language.pick("Проверка", "Checks"),
        checked.iter().map(|checked| {
            let mark = if checked.ok { "✓" } else { "✗" };
            let (at, expected) = (&checked.at, &checked.expected);
            match &checked.actual {
                Some(actual) => format!("{mark} {at} = {expected} ({actual})"),
                None => format!("{mark} {at} = {expected}"),
            }
        }),
    )
}

fn count_name(name: &str) -> Phrase {
    match name {
        "paragraphs" => Phrase::new("абзацы", "paragraphs"),
        "styles" => Phrase::new("стили", "styles"),
        "tables" => Phrase::new("таблицы", "tables"),
        "notes" => Phrase::new("сноски", "notes"),
        "revisions" => Phrase::new("правки", "tracked changes"),
        "comments" => Phrase::new("комментарии", "comments"),
        "sheets" => Phrase::new("листы", "sheets"),
        "cells" => Phrase::new("ячейки", "cells"),
        "formulas" => Phrase::new("формулы", "formulas"),
        "names" => Phrase::new("имена", "names"),
        "charts" => Phrase::new("диаграммы", "charts"),
        "slides" => Phrase::new("слайды", "slides"),
        "sections" => Phrase::new("секции", "sections"),
        "shapes" => Phrase::new("фигуры", "shapes"),
        "size" => Phrase::new("размер", "size"),
        "lines" => Phrase::new("строки", "lines"),
        "headings" => Phrase::new("заголовки", "headings"),
        "tasks" => Phrase::new("задачи", "tasks"),
        "pages" => Phrase::new("страницы", "pages"),
        "annotations" => Phrase::new("пометки", "annotations"),
        "words" => Phrase::new("слова", "words"),
        "characters" => Phrase::new("знаки", "characters"),
        "characters_no_spaces" => Phrase::new("знаки без пробелов", "characters without spaces"),
        "filled_paragraphs" => Phrase::new("абзацы с текстом", "paragraphs with text"),
        "hidden_slides" => Phrase::new("скрытые слайды", "hidden slides"),
        "slides_with_notes" => Phrase::new("слайды с заметками", "slides with notes"),
        "bookmarks" => Phrase::new("закладки", "bookmarks"),
        "fields" => Phrase::new("поля формы", "form fields"),
        _ => Phrase::new("", ""),
    }
}

/// Имя, время и вывод о подписи одной строкой.
fn signature(known: &serde_json::Map<String, Value>) -> String {
    let text = |name: &str| known.get(name).and_then(Value::as_str);
    let name = text("signer").or_else(|| text("field"));
    let parts = [name, text("signed_at"), text("verdict")];
    parts.into_iter().flatten().collect::<Vec<_>>().join(", ")
}

fn inspect(result: &InspectResult, language: Language) -> String {
    let counts: Vec<String> = result
        .counts
        .iter()
        .map(|(name, value)| format!("{}: {value}", count_name(name).get(language)))
        .collect();
    let (path, kind, size) = (&result.path, &result.kind, result.size);
    let revision = &result.revision;
    let head = tr!(
        language,
        "{path}\nВид: {kind}, байт: {size}\nРевизия: {revision}\n",
        "{path}\nKind: {kind}, bytes: {size}\nRevision: {revision}\n"
    );
    let outline = |item: &Item| format!("{}  {}", item.at, item.text);
    let plain = |(name, value): (&String, &Value)| match value {
        Value::String(text) => format!("{name}: {text}"),
        value => format!("{name}: {value}"),
    };
    head + &counts.join(", ")
        + "\n"
        + &list(
            language.pick("Свойства", "Properties"),
            result.properties.iter().map(plain),
        )
        + &list(
            language.pick("Скрытые данные", "Hidden data"),
            result.hidden.iter().map(plain),
        )
        + &list(
            language.pick("Подписи", "Signatures"),
            result.signatures.iter().flatten().map(signature),
        )
        + &list(
            language.pick("Структура", "Outline"),
            result.outline.iter().map(outline),
        )
        + &list(
            language.pick("Макросы", "Macros"),
            result.macros.iter().flatten().map(module),
        )
        + &project(result, language)
        + &warnings(&result.warnings, language)
}

/// Файлы проекта LaTeX и замечания к ним.
fn project(result: &InspectResult, language: Language) -> String {
    let Some(project) = &result.project else {
        return String::new();
    };
    let rows = |name: &str| project.get(name).and_then(Value::as_array).cloned();
    let files = rows("files").unwrap_or_default();
    let files = files.iter().filter_map(Value::as_str).map(str::to_owned);
    let problems = rows("problems").unwrap_or_default();
    let problems = problems.iter().map(|problem| {
        let text = |name: &str| {
            problem
                .get(name)
                .and_then(Value::as_str)
                .unwrap_or_default()
        };
        let line = problem.get("line").and_then(Value::as_u64).unwrap_or(0);
        format!("{}:{line}  {}", text("path"), text("message"))
    });
    list(language.pick("Проект", "Project"), files)
        + &list(language.pick("Замечания", "Problems"), problems)
}

/// Адрес модуля и его процедуры.
fn module(item: &Item) -> String {
    let names = item.details.get("procedures").and_then(Value::as_array);
    let names = names.into_iter().flatten().filter_map(Value::as_str);
    let names: Vec<&str> = names.collect();
    let text = match item.text.is_empty() {
        true => names.join(", "),
        false => item.text.clone(),
    };
    format!("{}  {text}", item.at)
}

fn preview(result: &PreviewResult, language: Language) -> String {
    changes(&result.changes, language.pick("Изменения", "Changes"))
        + &changes(
            &result.consequences,
            language.pick("Следствия", "Consequences"),
        )
        + &checked(&result.checked, language)
        + &warnings(&result.warnings, language)
}

fn apply(result: &ApplyResult, language: Language) -> String {
    let (path, revision) = (&result.path, &result.revision);
    let head = if result.repeated {
        tr!(
            language,
            "Копия уже записана этим запросом: {path}\n",
            "This request had already written the copy: {path}\n"
        )
    } else {
        tr!(language, "Записано: {path}\n", "Written: {path}\n")
    };
    head + &tr!(language, "Ревизия: {revision}\n", "Revision: {revision}\n")
        + &changes(&result.changes, language.pick("Изменения", "Changes"))
        + &changes(
            &result.consequences,
            language.pick("Следствия", "Consequences"),
        )
        + &checked(&result.checked, language)
        + &warnings(&result.warnings, language)
}

fn verify(result: &VerifyResult, language: Language) -> String {
    let path = &result.path;
    let mut output = if result.ok {
        tr!(language, "Проверено: {path}\n", "Verified: {path}\n")
    } else {
        tr!(
            language,
            "Ожидания не выполнены: {path}\n",
            "Expectations are not met: {path}\n"
        )
    };
    output += &checked(&result.checked, language);
    if let Some(differences) = &result.differences {
        let lines = differences.iter().map(|found| {
            let text = |text: &Option<String>| text.clone().unwrap_or_else(|| "—".into());
            format!(
                "{}: {} → {}",
                found.at,
                text(&found.before),
                text(&found.after)
            )
        });
        output += &list(language.pick("Отличия", "Differences"), lines);
    }
    if let Some(preserved) = &result.preserved {
        let count = preserved.unchanged_parts;
        output += &tr!(
            language,
            "Частей без изменений: {count}",
            "Unchanged parts: {count}"
        );
        if !preserved.changed_parts.is_empty() {
            let changed = preserved.changed_parts.join(", ");
            output += &tr!(language, ", изменены: {changed}", ", changed: {changed}");
        }
        output.push('\n');
    }
    output + &warnings(&result.warnings, language)
}

fn capabilities(result: &CapabilitiesResult, language: Language) -> String {
    let (product, version, schema) = (&result.product, &result.version, &result.schema);
    let mut output = tr!(
        language,
        "{product} {version}, контракт {schema}\n",
        "{product} {version}, contract {schema}\n"
    );
    for format in &result.formats {
        output += &format!(
            "\n{} (.{}): {}\n",
            format.kind, format.extension, format.address
        );
        for operation in &format.operations {
            output += &format!("  {}: {}\n", operation.op, operation.about);
            if let Some(example) = &operation.example {
                output += &format!("    {example}\n");
            }
        }
    }
    let features = &result.features;
    let (done, total) = (features.formula_functions, features.catalog_functions);
    output += &tr!(
        language,
        "\nФункции Excel: {done} из {total}\n",
        "\nExcel functions: {done} of {total}\n"
    );
    let ocr = match &features.ocr.version {
        Some(version) if features.ocr.available => {
            format!("{version} ({})", features.ocr.languages.join(", "))
        }
        Some(version) => tr!(
            language,
            "{version} (нет доступных языков)",
            "{version} (no languages available)"
        ),
        None => language.pick("недоступно", "unavailable").to_owned(),
    };
    output += &tr!(language, "Распознавание: {ocr}\n", "OCR: {ocr}\n");
    for function in result.functions.iter().flatten() {
        let state = match (&function.reason, function.supported) {
            (_, true) => language.pick("вычисляется", "evaluated").to_owned(),
            (Some(reason), false) => reason.clone(),
            (None, false) => language.pick("не вычисляется", "not evaluated").to_owned(),
        };
        output += &format!("{} / {}: {state}\n", function.name, function.russian);
    }
    output
}
