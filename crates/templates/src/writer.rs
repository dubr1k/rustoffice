//! Документ из абзацев и таблиц.

use ro_commands::{Edit, items};
use ro_documents::{DocumentKind, OpenDocument, OpenOptions};
use ro_i18n::Localize;
use serde::Deserialize;
use serde_json::{Value, json};

use crate::build::{apply, blank, parse};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Page {
    blocks: Vec<Block>,
    /// Нижний колонтитул: `{PAGE}` и `{PAGES}`.
    #[serde(default)]
    footer: Option<String>,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum Block {
    /// Таблица после предыдущего абзаца. Первая строка — заголовки.
    Table {
        table: Vec<Vec<Value>>,
    },
    Paragraph(Paragraph),
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Paragraph {
    text: String,
    #[serde(default)]
    style: Option<String>,
    #[serde(default)]
    list: Option<String>,
    #[serde(default)]
    align: Option<String>,
    #[serde(default)]
    bold: bool,
}

pub(crate) fn build(content: &str, options: &OpenOptions) -> Result<OpenDocument, String> {
    let language = options.environment.language;
    let page: Page = parse(content)?;
    let mut document = blank(DocumentKind::Writer, options)?;
    let paragraphs = page.blocks.iter().filter_map(|block| match block {
        Block::Paragraph(paragraph) => Some(paragraph),
        Block::Table { .. } => None,
    });
    let paragraphs: Vec<&Paragraph> = paragraphs.collect();
    let texts: Vec<&str> = paragraphs.iter().map(|one| one.text.as_str()).collect();
    let mut edits = Vec::new();
    if let Some((first, rest)) = texts.split_first() {
        if !rest.is_empty() {
            edits.push(json!({"op": "insert_after", "at": "p1", "text": rest.join("\n")}));
        }
        if !first.is_empty() {
            edits.push(json!({"op": "set_text", "at": "p1", "text": first}));
        }
    }
    apply(&mut document, &typed(edits)?, options)?;
    // Адреса абзацев не меняются, когда между ними встают таблицы.
    let known = items(&document, None, language).map_err(|error| error.localize(language))?;
    let known: Vec<String> = known
        .into_iter()
        .filter(|item| item.kind == "paragraph")
        .map(|item| item.at)
        .collect();
    let mut edits = Vec::new();
    for (at, paragraph) in known.iter().zip(&paragraphs) {
        if let Some(style) = &paragraph.style {
            edits.push(json!({"op": "set_style", "at": at, "style": style}));
        }
        if paragraph.bold || paragraph.align.is_some() {
            let mut edit = json!({"op": "format", "at": at});
            if paragraph.bold {
                edit["bold"] = true.into();
            }
            if let Some(align) = &paragraph.align {
                edit["align"] = align.as_str().into();
            }
            edits.push(edit);
        }
    }
    edits.extend(lists(&known, &paragraphs));
    edits.extend(tables(&known, &page.blocks));
    if let Some(footer) = &page.footer {
        edits.push(json!({
            "op": "format", "at": "p1", "layout": "footer", "layout_value": footer,
        }));
    }
    apply(&mut document, &typed(edits)?, options)?;
    Ok(document)
}

fn typed(edits: Vec<Value>) -> Result<Vec<Edit>, String> {
    serde_json::from_value(edits.into()).map_err(|error| error.to_string())
}

/// Пункты одного вида подряд — один список.
fn lists(known: &[String], paragraphs: &[&Paragraph]) -> Vec<Value> {
    let mut edits = Vec::new();
    let mut start = 0;
    for run in paragraphs.chunk_by(|one, two| one.list == two.list) {
        let last = start + run.len() - 1;
        let ends = known.get(start).zip(known.get(last));
        if let Some((kind, (first, last))) = run.first().and_then(|one| one.list.as_ref()).zip(ends)
        {
            let at = format!("{first}:{last}");
            edits.push(json!({"op": "set_list", "at": at, "kind": kind}));
        }
        start += run.len();
    }
    edits
}

fn tables(known: &[String], blocks: &[Block]) -> Vec<Value> {
    let mut edits = Vec::new();
    let mut before = 0;
    let mut count = 0;
    for block in blocks {
        let Block::Table { table } = block else {
            before += 1;
            continue;
        };
        if let Some(at) = known.get(before.max(1) - 1) {
            count += 1;
            edits.push(json!({"op": "add_table", "at": at, "values": table}));
            edits.push(json!({"op": "set_header_rows", "at": format!("t{count}"), "rows": 1}));
        }
    }
    edits
}
