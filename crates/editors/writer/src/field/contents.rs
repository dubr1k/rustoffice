//! Оглавление и список подписей: поле `TOC`.

use std::ops::RangeInclusive;

use ro_i18n::Phrase;

use super::anchor::Anchors;
use super::block::{Block, Draft, Line, blocks};
use super::style::built_in;
use super::{Code, refresh};
use crate::{
    Columns, Document, EditError, FieldPart, Fragment, InlineObject, Link, Operation, Paragraph,
    ParagraphId, Place, SectionStart, Selection, TabKind, TabLeader, TabStop, TextFormat,
    WriterTransaction,
};

/// Из чего собирается оглавление.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ContentsKind {
    /// Заголовки от первого уровня до названного.
    Headings(u8),
    /// Подписи с этим словом: «Рисунок», «Таблица».
    Captions(String),
}

const EMPTY: Phrase = Phrase::new(
    "Элементы оглавления не найдены.",
    "No table of contents entries found.",
);
const NO_CAPTIONS: Phrase = Phrase::new(
    "Элементы списка иллюстраций не найдены.",
    "No table of figures entries found.",
);
const TITLE: Phrase = Phrase::new("Оглавление", "Contents");
const LABEL: Phrase = Phrase::new("Оглавление", "Table of contents");

/// Длиннее слово в начале подписи не бывает.
const MAX_LABEL: usize = 60;

struct Entry {
    level: u8,
    /// Номер заголовка: «1.2».
    number: Option<String>,
    text: String,
    paragraph: ParagraphId,
}

/// Правки закладок и стилей, а за ними строки. `None` — код просит то, чего
/// приложение не умеет, и поле остаётся прежним.
pub(super) fn lines(
    document: &Document,
    all: &[Block],
    block: &Block,
) -> Result<Option<Draft>, EditError> {
    let code = &block.code;
    let label = code.value("c");
    let is_headings = ["o", "u", "t"].iter().any(|key| code.has(key));
    // Метки `TC` и части подписи без номера не поддерживаются.
    if (code.has("f") && !is_headings) || code.has("a") || (code.has("c") && label.is_none()) {
        return Ok(None);
    }
    let Some(within) = scope(document, code) else {
        return Ok(None);
    };
    let paragraphs = document.paragraphs().iter().enumerate();
    let outside = paragraphs.filter(|(index, _)| {
        within.contains(index) && all.iter().all(|block| !block.contains(*index))
    });
    let levels = Levels::new(document, code);
    let entries: Vec<Entry> = outside
        .filter_map(|(_, paragraph)| match label {
            Some(label) => caption(paragraph, label),
            None => levels.entry(document, paragraph),
        })
        .collect();
    let mut steps = Vec::new();
    if entries.is_empty() {
        let text = if label.is_some() { NO_CAPTIONS } else { EMPTY };
        let format = TextFormat {
            bold: Some(true),
            ..TextFormat::default()
        };
        let line = Line {
            style: style(document, label.is_some(), 1, &mut steps),
            tabs: Vec::new(),
            content: Fragment::plain(text.get(document.surroundings.language), format),
        };
        return Ok(Some((steps, vec![line])));
    }
    let labels = block.labels(document);
    let width = block
        .start(document)
        .map_or(0, |id| document.text_width(id));
    let mut anchors = Anchors::new(document, "_Toc");
    let mut lines = Vec::new();
    for entry in entries {
        let has_page = !hides_page(code, entry.level);
        let (name, marks) = match has_page || code.has("h") {
            true => anchors.paragraph(document, entry.paragraph)?,
            false => ("".into(), Vec::new()),
        };
        steps.extend(marks);
        let style = style(document, label.is_some(), entry.level, &mut steps);
        let separator = code.value("p").unwrap_or("\t");
        let look = known_look(document, &style, &steps);
        let mut tabs = Vec::new();
        if let Some(number) = &entry.number {
            // Место под номер растёт вместе с ним.
            let digits = i32::try_from(number.chars().count()).unwrap_or(0);
            let start = look.indent_start.unwrap_or(0);
            tabs.push(TabStop::left(start + (180 + digits * 130).max(440)));
        }
        let has_right = look.tabs.iter().any(|stop| stop.kind == TabKind::Right);
        if has_page && separator == "\t" && !has_right {
            tabs.push(TabStop {
                at: i32::try_from(width)
                    .unwrap_or(TabStop::MAX)
                    .min(TabStop::MAX),
                kind: TabKind::Right,
                leader: TabLeader::Dots,
            });
        }
        let format = TextFormat {
            link: code.has("h").then(|| Link {
                target: format!("#{name}"),
                origin: None,
            }),
            ..TextFormat::default()
        };
        let mut content = Fragment::default();
        if let Some(number) = &entry.number {
            content.push_text(&format!("{number}\t"), format.clone());
        }
        content.push_text(&entry.text, format.clone());
        if has_page {
            content.push_text(separator, format.clone());
            let page = format!("PAGEREF {name} \\h");
            let known = labels.get(&page).cloned().unwrap_or_default();
            content.push_object(InlineObject::field(page, known), format);
        }
        lines.push(Line {
            style,
            tabs,
            content,
        });
    }
    Ok(Some((steps, lines)))
}

/// Абзацы, из которых собирается поле: весь документ или закладка.
fn scope(document: &Document, code: &Code) -> Option<RangeInclusive<usize>> {
    if !code.has("b") {
        return Some(0..=document.paragraphs().len());
    }
    let own = document.bookmark(code.value("b")?)?;
    let from = document.index_of(own.from.paragraph).ok()?;
    Some(from..=document.index_of(own.to.paragraph).ok()?)
}

fn hides_page(code: &Code, level: u8) -> bool {
    let hidden = code.value("n").and_then(range);
    code.has("n") && hidden.is_none_or(|hidden| hidden.contains(&level))
}

/// Уровни в записи `1-3`.
fn range(text: &str) -> Option<RangeInclusive<u8>> {
    let (from, to) = text.split_once('-').unwrap_or((text, text));
    Some(from.trim().parse().ok()?..=to.trim().parse().ok()?)
}

fn style(document: &Document, is_figures: bool, level: u8, steps: &mut Vec<Operation>) -> String {
    match is_figures {
        true => built_in(document, "table of figures", steps),
        false => built_in(document, &format!("toc {level}"), steps),
    }
}

/// Абзацные свойства стиля, который мог только что появиться.
fn known_look(document: &Document, id: &str, steps: &[Operation]) -> crate::ParagraphFormat {
    if let Some(style) = document.style(id) {
        return style.paragraph.clone();
    }
    let mut planned = steps.iter().filter_map(|step| match step {
        Operation::PutStyle { style, .. } => style.as_deref(),
        _ => None,
    });
    let own = planned.find(|style| style.id == id);
    own.map(|style| style.own.paragraph.clone())
        .unwrap_or_default()
}

/// Какие абзацы попадают в оглавление.
struct Levels {
    headings: Option<RangeInclusive<u8>>,
    /// Стили из ключа `\t` по именам строчными буквами.
    styles: Vec<(String, u8)>,
}

impl Levels {
    fn new(document: &Document, code: &Code) -> Self {
        let own = code.value("t").unwrap_or_default();
        // Разделитель списка зависит от настроек системы, где создан файл.
        let sign = if own.contains(';') { ';' } else { ',' };
        let words: Vec<&str> = own.split(sign).map(str::trim).collect();
        let styles = words.as_chunks::<2>().0.iter().filter_map(|pair| {
            let [name, level] = pair;
            let level = level.parse().ok().filter(|own| (1..=9).contains(own))?;
            let name = name.to_lowercase();
            // В коде бывает и местное имя встроенного стиля.
            let known = document.styles.iter().find(|style| {
                let mut names = ro_i18n::Language::ALL.iter();
                style.name.to_lowercase() == name
                    || names.any(|own| style.display_name(*own).to_lowercase() == name)
            });
            Some((known?.id.clone(), level))
        });
        let is_whole = !code.has("o") && !code.has("t");
        let headings = match code.value("o") {
            Some(text) => range(text),
            None => (code.has("o") || code.has("u") || is_whole).then_some(1..=9),
        };
        Self {
            headings,
            styles: styles.collect(),
        }
    }

    fn entry(&self, document: &Document, paragraph: &Paragraph) -> Option<Entry> {
        let style = document.style_of(paragraph)?;
        let named = self.styles.iter().find(|(id, _)| *id == style.id);
        let is_title = style.name.eq_ignore_ascii_case("toc heading");
        let heading = style.heading.filter(|level| {
            let known = self.headings.as_ref();
            !is_title && known.is_some_and(|known| known.contains(level))
        });
        let level = named.map(|(_, level)| *level).or(heading)?;
        let text = paragraph.content.line();
        let text = text.trim();
        let number = paragraph.list.as_ref().map(|mark| mark.label.clone());
        (!text.is_empty()).then(|| Entry {
            level,
            number: number.filter(|number| !number.is_empty()),
            text: text.to_owned(),
            paragraph: paragraph.id,
        })
    }
}

/// Код поля для оглавления или списка подписей.
fn contents_code(kind: &ContentsKind) -> Result<String, EditError> {
    match kind {
        ContentsKind::Headings(level) => Ok(format!(
            "TOC \\o \"1-{}\" \\h \\z \\u",
            (*level).clamp(1, 9)
        )),
        ContentsKind::Captions(label) => {
            let label = label.trim();
            if label.is_empty() || label.chars().count() > MAX_LABEL {
                return Err(EditError::UnknownField);
            }
            let counter = super::caption::counter(label);
            Ok(format!("TOC \\h \\z \\c {}", Code::quoted(&counter)))
        }
    }
}

fn caption(paragraph: &Paragraph, label: &str) -> Option<Entry> {
    let (_, name) = super::caption::number_of(&paragraph.content)?;
    let is_own = name.to_lowercase() == super::caption::counter(label).to_lowercase();
    let text = is_own.then(|| paragraph.content.line())?;
    Some(Entry {
        level: 1,
        number: None,
        text: text.trim().to_owned(),
        paragraph: paragraph.id,
    })
}

impl Document {
    /// Ставит оглавление или список подписей перед абзацем с курсором.
    pub fn insert_contents(
        &self,
        selection: &Selection,
        kind: &ContentsKind,
    ) -> Result<WriterTransaction, EditError> {
        let title = matches!(kind, ContentsKind::Headings(_)).then_some((TITLE, "toc heading"));
        self.insert_block(selection, &contents_code(kind)?, title, 1)
    }

    /// То же без заголовка «Оглавление»: он уже есть в документе.
    pub fn insert_contents_lines(
        &self,
        selection: &Selection,
        kind: &ContentsKind,
    ) -> Result<WriterTransaction, EditError> {
        self.insert_block(selection, &contents_code(kind)?, None, 1)
    }

    /// Ставит поле из нескольких абзацев и сразу считает его.
    pub(super) fn insert_block(
        &self,
        selection: &Selection,
        code: &str,
        title: Option<(Phrase, &str)>,
        columns: u8,
    ) -> Result<WriterTransaction, EditError> {
        self.check_body()?;
        let (start, _) = self.ordered(selection);
        let index = self.index_of(start.paragraph)?;
        if self.paragraphs()[index].place != Place::Body {
            return Err(EditError::Structure(Phrase::new(
                "Оглавление и указатель не ставятся в таблицу",
                "A table of contents or an index does not go into a table",
            )));
        }
        let is_inside = |block: &Block| block.contains(index) && index > 0;
        if blocks(self).iter().any(is_inside) {
            return Err(EditError::Structure(Phrase::new(
                "Здесь уже стоит оглавление или указатель",
                "There is already a table of contents or an index here",
            )));
        }
        let mut steps = Vec::new();
        let mut paragraphs = Vec::new();
        if let Some((title, style)) = title {
            let text = title.get(self.surroundings.language);
            let mut paragraph = Paragraph::new(ParagraphId(self.next_id), text);
            paragraph.style = Some(built_in(self, style, &mut steps));
            paragraphs.push(paragraph);
        }
        let mut ends = Vec::new();
        for (part, code) in [(FieldPart::Open, code), (FieldPart::Close, "")] {
            // Колонки кончаются пустым абзацем с разрывом раздела.
            if part == FieldPart::Close && columns > 1 {
                let id = ParagraphId(self.next_id + paragraphs.len() as u32);
                paragraphs.push(Paragraph::new(id, ""));
                ends.push(id);
            }
            let id = ParagraphId(self.next_id + paragraphs.len() as u32);
            if part == FieldPart::Open && columns > 1 {
                ends.push(id);
            }
            let mut paragraph = Paragraph::new(id, "");
            let edge = InlineObject::field_edge(code, part);
            paragraph.content.push_object(edge, TextFormat::default());
            paragraphs.push(paragraph);
        }
        for (number, paragraph) in paragraphs.into_iter().enumerate() {
            steps.push(Operation::Insert {
                index: index + number,
                paragraph: Box::new(paragraph),
            });
        }
        let mut model = self.clone();
        refresh::apply(&mut model, &steps)?;
        for id in &ends {
            let own = model.paragraph(*id)?;
            let marks = model.break_section(own, Some(SectionStart::Continuous))?;
            refresh::apply(&mut model, &marks)?;
            steps.extend(marks);
        }
        if let Some(id) = ends.last() {
            let mut section = model.section(Some(*id)).clone();
            section.columns = Columns {
                count: columns,
                ..Columns::default()
            };
            let step = Operation::Section(Some(*id), Some(Box::new(section)));
            refresh::apply(&mut model, std::slice::from_ref(&step))?;
            steps.push(step);
        }
        steps.extend(refresh::recalculate(&mut model)?);
        Ok(WriterTransaction::new(
            title.map_or(LABEL, |(title, _)| title),
            steps,
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{PageCounter, PageNumbers, WriterSession};

    /// Каждый абзац на своей странице.
    fn count(document: &Document) -> Option<PageNumbers> {
        let paragraphs = document.paragraphs().iter().zip(1..);
        let pages = paragraphs.map(|(own, page)| (own.id, page)).collect();
        Some(PageNumbers { pages, total: 9 })
    }

    fn lines(session: &WriterSession) -> Vec<String> {
        let paragraphs = session.model().paragraphs().iter();
        paragraphs.map(|own| own.content.shown()).collect()
    }

    #[test]
    fn contents_follow_the_headings() {
        let mut document = Document::from_lines(["Начало", "Текст", "Конец"]);
        document.surroundings.pages = Some(PageCounter(count));
        for index in [0, 2] {
            document.paragraphs[index].style = Some("Heading1".into());
        }
        let mut session = WriterSession::new(document);
        let start = Selection::caret(crate::Position::new(ParagraphId(0), 0));
        let kind = ContentsKind::Headings(3);
        let edit = session.model().insert_contents(&start, &kind).unwrap();
        session.commit(edit).unwrap();
        let known = lines(&session);
        assert_eq!(known.len(), 7);
        assert!(known[1].starts_with("Начало\t") && known[2].ends_with("Конец\t7"));
        let again = session.model().refresh_fields().unwrap();
        assert!(again.operations.is_empty());
        let edit = session
            .model()
            .delete_selection(&Selection::within(ParagraphId(2), 0.."Конец".len()));
        session.commit(edit.unwrap()).unwrap();
        let edit = session.model().refresh_fields().unwrap();
        session.commit(edit).unwrap();
        assert_eq!(lines(&session).len(), 6);
        assert!(session.undo() && session.undo() && session.undo());
        assert_eq!(lines(&session), ["Начало", "Текст", "Конец"]);
    }
}
