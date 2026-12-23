//! Предметный указатель: строки поля `INDEX` из отметок `XE`.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use ro_i18n::Phrase;

use super::block::{Block, Draft, Line};
use super::mark::{MARK, levels};
use super::style::built_in;
use super::{Code, PageNumbers};
use crate::{
    Bookmark, Document, EditError, Fragment, Selection, TabKind, TabLeader, TabStop, TextFormat,
    WriterTransaction,
};

const EMPTY: Phrase = Phrase::new("Элементы указателя не найдены.", "No index entries found.");
const TITLE: Phrase = Phrase::new("Предметный указатель", "Index");

/// Номера страниц одной отметки и их вид.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
struct Pages {
    from: u32,
    to: u32,
    is_bold: bool,
    is_italic: bool,
}

#[derive(Default)]
struct Node {
    text: String,
    pages: BTreeSet<Pages>,
    /// Текст вместо номера: «См. склад».
    see: BTreeSet<String>,
    children: Branch,
}

type Branch = BTreeMap<(String, String), Node>;

/// Правки стилей и строки. `None` — код просит то, чего приложение не умеет.
pub(super) fn lines(
    document: &Document,
    all: &[Block],
    block: &Block,
    pages: Option<&PageNumbers>,
) -> Option<Draft> {
    let code = &block.code;
    let is_strange = ["b", "f", "p", "r", "s", "d"]
        .iter()
        .any(|key| code.has(key));
    if is_strange {
        return None;
    }
    let mut tree = Branch::new();
    let bookmarks = document.bookmarks().into_iter();
    let bookmarks: HashMap<String, Bookmark> = bookmarks
        .map(|own| (own.name.to_lowercase(), own))
        .collect();
    let paragraphs = document.paragraphs().iter().enumerate();
    for (_, paragraph) in
        paragraphs.filter(|(index, _)| all.iter().all(|own| !own.contains(*index)))
    {
        for (object, format) in paragraph.content.styled_objects() {
            let mark = object.code().map(Code::parse);
            let Some(mark) = mark.filter(|mark| mark.name == MARK) else {
                continue;
            };
            if crate::review::is_deleted(format) || mark.has("f") {
                continue;
            }
            let page = |id| pages.and_then(|pages| pages.pages.get(&id)).copied();
            let range = mark
                .value("r")
                .and_then(|name| bookmarks.get(&name.to_lowercase()));
            let (from, to) = match range {
                Some(own) => (page(own.from.paragraph), page(own.to.paragraph)),
                None => (page(paragraph.id), page(paragraph.id)),
            };
            let place = from.zip(to).map(|(from, to)| Pages {
                from,
                to: to.max(from),
                is_bold: mark.has("b"),
                is_italic: mark.has("i"),
            });
            let words = mark.words.first().map(|text| levels(text));
            plant(
                &mut tree,
                &words.unwrap_or_default(),
                place,
                mark.value("t"),
            );
        }
    }
    let mut steps = Vec::new();
    if tree.is_empty() {
        let format = TextFormat {
            bold: Some(true),
            ..TextFormat::default()
        };
        let line = Line {
            style: built_in(document, "index 1", &mut steps),
            tabs: Vec::new(),
            content: Fragment::plain(EMPTY.get(document.surroundings.language), format),
        };
        return Some((steps, vec![line]));
    }
    let mut output = Vec::new();
    let mut letter = None;
    let width = block.width(document);
    for ((key, _), node) in &tree {
        let first = key.chars().next().map(|own| own.to_uppercase().to_string());
        // `\h "A"` ставит букву, `\h " "` — пустую строку между группами.
        if let Some(sample) = code.value("h").filter(|_| first != letter) {
            let has_letter = sample.chars().any(char::is_alphabetic);
            let is_first = letter.is_none();
            letter.clone_from(&first);
            if has_letter || !is_first {
                let text = first.filter(|_| has_letter).unwrap_or_default();
                output.push(Line {
                    style: built_in(document, "index heading", &mut steps),
                    tabs: Vec::new(),
                    content: Fragment::plain(&text, TextFormat::default()),
                });
            }
        }
        grow(document, code, (node, 1), width, &mut steps, &mut output);
    }
    Some((steps, output))
}

/// Порядок слов: без учёта регистра, «ё» рядом с «е».
fn key(text: &str) -> (String, String) {
    (text.to_lowercase().replace('ё', "е"), text.to_owned())
}

fn plant(tree: &mut Branch, words: &[String], pages: Option<Pages>, see: Option<&str>) {
    let Some((first, rest)) = words.split_first() else {
        return;
    };
    let node = tree.entry(key(first)).or_default();
    node.text.clone_from(first);
    match (rest.is_empty(), see) {
        (false, _) => plant(&mut node.children, rest, pages, see),
        (true, Some(see)) => {
            node.see.insert(see.to_owned());
        }
        (true, None) => node.pages.extend(pages),
    }
}

fn grow(
    document: &Document,
    code: &Code,
    (node, level): (&Node, u8),
    width: u32,
    steps: &mut Vec<crate::Operation>,
    output: &mut Vec<Line>,
) {
    let plain = TextFormat::default();
    let mut content = Fragment::plain(&node.text, plain.clone());
    let separator = code.value("e").unwrap_or(", ");
    for (number, pages) in node.pages.iter().enumerate() {
        let before = match number {
            0 => separator,
            _ => code.value("l").unwrap_or(", "),
        };
        content.push_text(before, plain.clone());
        let text = match pages.from == pages.to {
            true => pages.from.to_string(),
            false => {
                let dash = code.value("g").unwrap_or("–");
                format!("{}{dash}{}", pages.from, pages.to)
            }
        };
        let format = TextFormat {
            bold: pages.is_bold.then_some(true),
            italic: pages.is_italic.then_some(true),
            ..plain.clone()
        };
        content.push_text(&text, format);
    }
    for see in &node.see {
        content.push_text(code.value("k").unwrap_or(". "), plain.clone());
        content.push_text(see, plain.clone());
    }
    let right = TabStop {
        at: i32::try_from(width)
            .unwrap_or(TabStop::MAX)
            .min(TabStop::MAX),
        kind: TabKind::Right,
        leader: TabLeader::Dots,
    };
    let is_tabbed = separator.contains('\t') && !node.pages.is_empty();
    output.push(Line {
        style: built_in(document, &format!("index {level}"), steps),
        tabs: is_tabbed.then_some(right).into_iter().collect(),
        content,
    });
    for child in node.children.values() {
        let next = (level + 1).min(9);
        grow(document, code, (child, next), width, steps, output);
    }
}

impl Document {
    /// Ставит указатель перед абзацем с курсором. Несколько колонок занимают
    /// свой раздел.
    pub fn insert_index(
        &self,
        selection: &Selection,
        columns: u8,
    ) -> Result<WriterTransaction, EditError> {
        let columns = columns.clamp(1, 4);
        let code = format!("INDEX \\h \"A\" \\c \"{columns}\" \\e \", \"");
        self.insert_block(selection, &code, Some((TITLE, "toc heading")), columns)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{IndexMark, PageCounter, ParagraphId, Position, WriterSession};

    fn count(document: &Document) -> Option<PageNumbers> {
        let paragraphs = document.paragraphs().iter().zip(1..);
        let pages = paragraphs.map(|(own, page)| (own.id, page)).collect();
        Some(PageNumbers { pages, total: 9 })
    }

    #[test]
    fn an_index_sorts_marks_and_groups_letters() {
        let text = ["Ёлка и сад", "Ель и сад", "Конец"];
        let mut document = Document::from_lines(text);
        document.surroundings.pages = Some(PageCounter(count));
        let mut session = WriterSession::new(document);
        let mark = |session: &mut WriterSession, paragraph: u32, text: &str, is_everywhere| {
            let place = Selection::caret(Position::new(ParagraphId(paragraph), 0));
            let mark = IndexMark {
                text: text.into(),
                is_everywhere,
            };
            let edit = session.model().mark_index(&place, &mark).unwrap();
            session.commit(edit).unwrap();
        };
        mark(&mut session, 0, "Ёлка", false);
        mark(&mut session, 1, "Ель:голубая", false);
        mark(&mut session, 0, "сад", true);
        let end = Selection::caret(Position::new(ParagraphId(2), 0));
        let edit = session.model().insert_index(&end, 1).unwrap();
        session.commit(edit).unwrap();
        let paragraphs = session.model().paragraphs().iter();
        let lines: Vec<String> = paragraphs.map(|own| own.content.shown()).collect();
        let known = [
            "Е",
            "Ёлка, 1",
            "Ель",
            "голубая, 2",
            "С",
            "сад, 1, 2",
            "",
            "Конец",
        ];
        assert_eq!(lines[3..], known);
        assert!(session.undo());
        assert_eq!(session.model().paragraphs().len(), 3);
    }
}
