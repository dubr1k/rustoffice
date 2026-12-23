//! Другие книги, подключения и запросы для CLI и MCP. Книгу-источник открывает
//! тот, кто проверяет разрешённые папки.

use ro_calc::{BookLink, CellKey, LinkKind};
use ro_documents::OpenDocument;
use ro_i18n::Phrase;
use ro_sheets::{ConnectionKind, SourceBook, Workbook};
use serde_json::{Value as Json, json};

use super::message;
use super::sheets::resolve;
use crate::scratch::Scratch;
use crate::{Change, CommandError, Edit, Item};

/// Длиннее текст запроса в перечне не показывается.
const MAX_QUERY: usize = 4000;

const UNREAD: Phrase = Phrase::new(
    "книга-источник не прочитана",
    "the source workbook has not been read",
);

fn kind(kind: ConnectionKind) -> &'static str {
    match kind {
        ConnectionKind::Odbc => "odbc",
        ConnectionKind::OleDb => "oledb",
        ConnectionKind::Web => "web",
        ConnectionKind::Text => "text",
        ConnectionKind::Model => "data_model",
        ConnectionKind::Other => "other",
    }
}

fn link(at: usize, link: &BookLink) -> Item {
    let sheets: Vec<&str> = link.sheets.iter().map(|sheet| sheet.name()).collect();
    let values: usize = link.sheets.iter().map(|sheet| sheet.values().count()).sum();
    let is_program = link.kind == LinkKind::Program;
    Item::new(format!("book:{}", at + 1), "linked_book", link.name())
        .with("path", link.location())
        .maybe("program", is_program.then_some(true))
        .maybe("sheets", (!sheets.is_empty()).then(|| json!(sheets)))
        .with("saved_values", values)
}

/// Связи, подключения, запросы и модель данных в оглавлении книги.
pub(super) fn outline(book: &Workbook) -> Vec<Item> {
    let links = book.book.links().iter().enumerate();
    let mut output: Vec<Item> = links.map(|(at, own)| link(at, own)).collect();
    let text = |text: &str| (!text.is_empty()).then(|| text.to_owned());
    let sources = &book.sources;
    for (at, own) in sources.connections.iter().enumerate() {
        output.push(
            Item::new(format!("connection:{}", at + 1), "connection", &own.name)
                .with("type", kind(own.kind))
                .maybe("source", text(&own.source))
                .maybe("command", text(&own.command))
                .maybe("description", text(&own.description)),
        );
    }
    for (at, own) in sources.queries.iter().enumerate() {
        let shown: String = own.text.chars().take(MAX_QUERY).collect();
        let is_cut = shown.len() < own.text.len();
        output.push(
            Item::new(format!("query:{}", at + 1), "query", &own.name)
                .with("formula", shown)
                .maybe("steps", (!own.steps.is_empty()).then(|| json!(own.steps)))
                .maybe("truncated", is_cut.then_some(true)),
        );
    }
    if let Some(model) = &sources.model {
        let relations = model.relations.iter().map(|own| {
            json!({
                "from": format!("{}[{}]", own.from.0, own.from.1),
                "to": format!("{}[{}]", own.to.0, own.to.1),
            })
        });
        let relations: Vec<Json> = relations.collect();
        output.push(
            Item::new("data_model", "data_model", String::new())
                .with("tables", json!(model.tables))
                .maybe(
                    "relations",
                    (!relations.is_empty()).then(|| json!(relations)),
                ),
        );
    }
    output
}

impl Edit {
    /// Передаёт операции уже разрешённую и открытую книгу.
    pub fn attach_book(&mut self, path: &str, document: &OpenDocument) -> Result<(), CommandError> {
        // Связь Excel ведёт только в книгу, а значения подойдут из любой таблицы.
        let is_link = match self {
            Self::ImportCells { linked, .. } => *linked,
            _ => true,
        };
        if is_link && document.origin().is_some() {
            return Err(CommandError::invalid(&Phrase::new(
                "связь возможна только с книгой Excel, уберите linked",
                "only an Excel workbook can be linked, remove linked",
            )));
        }
        let (
            Self::ImportCells { source, .. } | Self::UpdateLink { source, .. },
            OpenDocument::Sheets(opened),
        ) = (self, document)
        else {
            return Err(CommandError::invalid(&Phrase::new(
                "данные вставляются только из книги Excel",
                "data is inserted from an Excel workbook only",
            )));
        };
        *source = Some(SourceBook::new(path, opened.session.model().clone()));
        Ok(())
    }
}

fn index(at: &str) -> Result<usize, CommandError> {
    let number = at.strip_prefix("book:");
    let number = number.and_then(|number| number.parse::<usize>().ok());
    let index = number.and_then(|number| number.checked_sub(1));
    index.ok_or_else(|| CommandError::unknown_address(at))
}

fn state(book: &Workbook, at: usize) -> String {
    let known = book.book.links().get(at);
    known.map_or(String::new(), |own| own.location())
}

pub(super) fn apply(
    scratch: &mut Scratch<Workbook>,
    edit: &Edit,
) -> Result<Vec<Change>, CommandError> {
    let unread = || CommandError::invalid(&UNREAD);
    match edit {
        Edit::ImportCells {
            at,
            from,
            linked,
            source,
            ..
        } => {
            let source = source.as_ref().ok_or_else(unread)?;
            let (sheet, range) = resolve(scratch.model(), at)?;
            let place = CellKey::new(sheet, range.start);
            let wanted = resolve(source.model(), from)?;
            let edit = scratch.model().import_cells(place, source, wanted, *linked);
            scratch.commit(edit.map_err(|error| message(&error))?)?;
            Ok(vec![Change {
                at: scratch.model().address(place),
                after: from.clone(),
                ..Change::default()
            }])
        }
        Edit::UpdateLink {
            at, relink, source, ..
        } => {
            let source = source.as_ref().ok_or_else(unread)?;
            let link = index(at)?;
            let before = state(scratch.model(), link);
            let edit = scratch.model().update_link(link, source, *relink);
            scratch.commit(edit.map_err(|error| message(&error))?)?;
            Ok(vec![Change {
                at: at.clone(),
                before,
                after: state(scratch.model(), link),
                ..Change::default()
            }])
        }
        Edit::BreakLink { at } => {
            let link = index(at)?;
            let before = state(scratch.model(), link);
            let edit = scratch.model().break_link(link);
            scratch.commit(edit.map_err(|error| message(&error))?)?;
            Ok(vec![Change {
                at: at.clone(),
                before,
                ..Change::default()
            }])
        }
        _ => Ok(Vec::new()),
    }
}
