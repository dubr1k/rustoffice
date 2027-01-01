//! Чтение текста OpenDocument.

mod changes;
mod field;
mod flow;
mod inline;
mod lists;
mod look;
mod page;
mod picture;
mod styles;
mod table;
mod table_budget;
mod values;

use std::collections::{HashMap, HashSet};

use ro_codecs::xml::NodeId;
use ro_i18n::Phrase;
use ro_manuscript::{Manuscript, Revision, Section};
use ro_odf::{OdfError, OdfFile, Part, Scope};

use changes::Change;

struct Reader<'a> {
    file: &'a OdfFile,
    output: Manuscript,
    /// Стиль файла и его имя в документе.
    styles: HashMap<(&'static str, String), String>,
    notices: Vec<Phrase>,
    changes: HashMap<String, Change>,
    /// Исправление, внутри которого сейчас идёт текст.
    revision: Option<Revision>,
    /// Примечания, у которых отмечен конец.
    ended: HashSet<String>,
    comments: HashMap<String, usize>,
    /// Списки по имени в файле и последний список каждого стиля.
    lists: HashMap<String, usize>,
    last_lists: HashMap<String, usize>,
    /// Список нумерованных заголовков.
    outline: Option<usize>,
    section: Section,
    /// Образец страницы, который действует сейчас.
    master: String,
    /// Предыдущий абзац просил начать новую страницу после себя.
    breaks_after: bool,
    /// Общий остаток для развёрнутых строк, включая вложенные таблицы.
    table_budget: table_budget::Budget,
}

/// Откуда читается текст.
#[derive(Clone, Copy)]
struct Place<'a> {
    part: &'a Part,
    scope: Scope,
    /// Разделы бывают только в основном тексте верхнего уровня.
    is_top: bool,
    depth: usize,
}

impl<'a> Place<'a> {
    fn inside(self) -> Self {
        Self {
            is_top: false,
            depth: self.depth + 1,
            ..self
        }
    }
}

/// Читает документ и сообщает, что из него не перенесено.
pub fn read(file: &OdfFile) -> Result<(Manuscript, Vec<Phrase>), OdfError> {
    let part = &file.content;
    let body = part.child(part.root(), "office:body");
    let body = body.and_then(|body| part.child(body, "office:text"));
    let body = body.ok_or(OdfError::NotOdf)?;
    let mut reader = Reader {
        file,
        output: Manuscript {
            properties: file.properties(),
            ..Manuscript::default()
        },
        styles: HashMap::new(),
        notices: Vec::new(),
        changes: HashMap::new(),
        revision: None,
        ended: HashSet::new(),
        comments: HashMap::new(),
        lists: HashMap::new(),
        last_lists: HashMap::new(),
        outline: None,
        section: Section::default(),
        master: String::new(),
        breaks_after: false,
        table_budget: table_budget::Budget::default(),
    };
    reader.styles();
    reader.outline();
    reader.gather(body);
    if file.has_macros() {
        reader.notice(Phrase::new(
            "Макросы файла не перенесены",
            "Macros of the file were not carried over",
        ));
    }
    let place = Place {
        part,
        scope: Scope::Content,
        is_top: true,
        depth: 0,
    };
    reader.first_page(place, body);
    let mut blocks = Vec::new();
    reader.flow(place, body, &mut blocks);
    if reader.table_budget.exceeded() {
        return Err(OdfError::TooLarge);
    }
    reader.output.blocks = blocks;
    reader.output.sections.push(reader.section);
    Ok((reader.output, reader.notices))
}

impl Reader<'_> {
    fn notice(&mut self, notice: Phrase) {
        if !self.notices.contains(&notice) {
            self.notices.push(notice);
        }
    }

    /// Что понадобится до чтения текста: исправления и концы примечаний.
    fn gather(&mut self, body: NodeId) {
        let part = &self.file.content;
        for node in part.descendants(body) {
            if part.is(node, "office:annotation-end") {
                self.ended.extend(part.attribute(node, "office:name"));
            } else if part.is(node, "text:changed-region") {
                self.change(node);
            }
        }
    }
}
