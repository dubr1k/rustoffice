//! Ссылки на источники и список литературы: поля `CITATION` и
//! `BIBLIOGRAPHY`.

use ro_i18n::{Language, Phrase};

use super::block::{Block, Draft, Line};
use super::style::built_in;
use super::{Code, refresh};
use crate::sources::{Citation, cite, list};
use crate::{
    Document, EditError, Fragment, InlineObject, Operation, Selection, Source, SourceStyle,
    TextFormat, WriterTransaction,
};

const LOST: Phrase = Phrase::new("Указан недопустимый источник.", "Invalid source specified.");
const EMPTY: Phrase = Phrase::new(
    "В документе нет источников.",
    "There are no sources in the current document.",
);
const TITLE: Phrase = Phrase::new("Список литературы", "References");

/// Правка источников. Ссылки и список меняются вместе с ними.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SourceEdit {
    /// Заменяет источник с этим именем или добавляет новый.
    Put(Box<Source>),
    Remove(String),
    Style(SourceStyle),
    CitedOnly(bool),
}

/// Номер языка в коде поля.
fn locale(language: Language) -> u32 {
    language.pick("1049", "1033").parse().unwrap_or(1033)
}

/// Текст ссылки в скобках. `None` — стиль неизвестен.
pub(super) fn citation(document: &Document, code: &Code) -> Option<String> {
    let language = document.surroundings.language;
    let sources = &document.sources;
    let style = sources.style(language);
    // Ключ `\m` начинает следующий источник той же ссылки.
    let mut cited = vec![(code.words.first()?.as_str(), Citation::default())];
    let (mut before, mut after) = ("", "");
    for (key, value) in code.switches() {
        let value = value.unwrap_or_default();
        let (_, last) = cited.last_mut()?;
        match key {
            "m" => cited.push((value, Citation::default())),
            "p" => last.pages = value.to_owned(),
            "n" => last.hides_author = true,
            "y" => last.hides_year = true,
            "t" => last.hides_title = true,
            "f" => before = value,
            "s" => after = value,
            _ => {}
        }
    }
    let mut texts = Vec::new();
    for (tag, citation) in cited {
        let Some(source) = sources.find(tag) else {
            // Неизвестный стиль не меняется даже без источника.
            let is_known = style != SourceStyle::Other;
            return is_known.then(|| LOST.get(language).to_owned());
        };
        texts.push(cite(style, language, source, &citation)?);
    }
    Some(format!("({before}{}{after})", texts.join("; ")))
}

/// Строки списка. `None` — стиль или отбор неизвестны.
pub(super) fn lines(document: &Document, block: &Block) -> Option<Draft> {
    if block.code.has("f") || block.code.has("m") {
        return None;
    }
    let language = document.surroundings.language;
    let filtered;
    let sources = if document.sources.cited_only {
        let tags = document.cited_tags();
        filtered = crate::Sources {
            items: document
                .sources
                .items
                .iter()
                .filter(|s| tags.contains(&s.tag.to_lowercase()))
                .cloned()
                .collect(),
            style: document.sources.style,
            cited_only: true,
        };
        &filtered
    } else {
        &document.sources
    };
    let entries = list(sources, language)?;
    let mut steps = Vec::new();
    let style = built_in(document, "bibliography", &mut steps);
    let format = |bold, italic| TextFormat {
        bold,
        italic,
        ..TextFormat::default()
    };
    let mut lines: Vec<Line> = entries
        .into_iter()
        .map(|entry| {
            let mut content = Fragment::default();
            for (text, is_italic) in entry.parts {
                content.push_text(&text, format(None, is_italic.then_some(true)));
            }
            Line {
                style: style.clone(),
                tabs: Vec::new(),
                content,
            }
        })
        .collect();
    if lines.is_empty() {
        lines.push(Line {
            style,
            tabs: Vec::new(),
            content: Fragment::plain(
                if document.sources.cited_only {
                    language.pick(
                        "В документе нет ссылок на источники.",
                        "No sources cited yet.",
                    )
                } else {
                    EMPTY.get(language)
                },
                format(Some(true), None),
            ),
        });
    }
    Some((steps, lines))
}

impl Document {
    pub fn edit_sources(&self, edit: &SourceEdit) -> Result<WriterTransaction, EditError> {
        self.check_body()?;
        let mut sources = self.sources.clone();
        let label = match edit {
            SourceEdit::Put(source) => {
                sources.put((**source).clone())?;
                Phrase::new("Источник", "Source")
            }
            SourceEdit::Remove(tag) => {
                let known = self.sources.find(tag).ok_or(EditError::NoSource)?;
                if self.cited_tags().contains(&known.tag.to_lowercase()) {
                    return Err(EditError::Structure(Phrase::new(
                        "На источник есть ссылки в тексте, сначала удалите их",
                        "The text cites this source; remove the citations first",
                    )));
                }
                sources.items.retain(|own| own.tag != known.tag);
                Phrase::new("Удаление источника", "Remove source")
            }
            SourceEdit::CitedOnly(on) => {
                sources.cited_only = *on;
                Phrase::new("Отбор источников", "Filter bibliography")
            }
            SourceEdit::Style(style) => {
                sources.style = Some(*style);
                Phrase::new("Стиль ссылок", "Citation style")
            }
        };
        let mut steps = Vec::new();
        if sources != self.sources {
            steps.push(Operation::SetSources(Box::new(sources)));
        }
        let mut model = self.clone();
        refresh::apply(&mut model, &steps)?;
        steps.extend(refresh::recalculate(&mut model)?);
        Ok(WriterTransaction::new(label, steps))
    }

    /// Места, где исходный текст ссылки останется в файле.
    pub fn citation_warnings(&self, language: Language) -> Vec<String> {
        let mut places = Vec::new();
        let mut scan = |story: &[crate::Paragraph], place: &str, locked: bool| {
            for (p, paragraph) in story.iter().enumerate() {
                for (i, obj) in paragraph.content.objects().iter().enumerate() {
                    if !obj.protected_citations.is_empty()
                        || obj.field.as_ref().is_some_and(|field| {
                            (locked || obj.code().is_none())
                                && Code::parse(&field.code).name == "CITATION"
                        })
                    {
                        places.push(format!(
                            "{place}, {} {}, {} {}",
                            language.pick("абзац", "paragraph"),
                            p + 1,
                            language.pick("объект", "object"),
                            i + 1
                        ));
                    }
                }
            }
        };
        scan(self.paragraphs(), language.pick("Текст", "Body"), false);
        for (n, (_, section)) in self.sections().enumerate() {
            for (i, band) in section.bands.iter().enumerate() {
                if let Some(band) = band {
                    let place = format!(
                        "{} {}, {}",
                        language.pick("Раздел", "Section"),
                        n + 1,
                        crate::Band::title(i).get(language)
                    );
                    scan(&band.story.paragraphs, &place, band.is_protected);
                }
            }
        }
        for note in self
            .notes
            .iter()
            .filter(|n| !n.protected_citations.is_empty())
        {
            let kind = match note.kind {
                crate::NoteKind::Footnote => language.pick("Сноска", "Footnote"),
                crate::NoteKind::Endnote => language.pick("Концевая сноска", "Endnote"),
            };
            places.push(format!("{kind} ID {}", note.id));
        }
        places
    }

    fn cited_tags(&self) -> std::collections::BTreeSet<String> {
        let bands = self
            .sections()
            .flat_map(|(_, s)| s.bands.iter().flatten())
            .flat_map(|band| &band.story.paragraphs);
        let body = self
            .paragraphs()
            .iter()
            .chain(bands)
            .flat_map(|p| p.content.objects())
            .flat_map(|o| {
                o.field
                    .iter()
                    .map(|f| f.code.as_str())
                    .chain(o.protected_citations.iter().map(String::as_str))
            });
        let notes = self.numbered_notes().flat_map(|note| {
            note.citation
                .iter()
                .chain(&note.protected_citations)
                .map(String::as_str)
        });
        let mut tags = std::collections::BTreeSet::new();
        for raw in body.chain(notes) {
            let code = Code::parse(raw);
            if code.name == "CITATION" {
                tags.extend(
                    code.first()
                        .into_iter()
                        .chain(code.values("m"))
                        .map(str::to_lowercase),
                );
            }
        }
        tags
    }

    pub(crate) fn with_list_update(
        &self,
        mut edit: WriterTransaction,
    ) -> Result<WriterTransaction, EditError> {
        if self.sources.cited_only && self.has_fields() {
            let mut model = self.clone();
            refresh::apply(&mut model, &edit.operations)?;
            edit.operations.extend(refresh::recalculate(&mut model)?);
        }
        Ok(edit)
    }

    pub fn insert_citation_note(
        &self,
        selection: &Selection,
        kind: crate::NoteKind,
        tag: &str,
        pages: &str,
    ) -> Result<WriterTransaction, EditError> {
        let code = self.citation_code(tag, pages)?;
        let text = citation(self, &Code::parse(&code)).ok_or(EditError::UnknownField)?;
        let mut edit = self.insert_note(self.ordered(selection).1, kind, &text)?;
        let Some(Operation::InsertNote(content)) = edit.operations.first_mut() else {
            return Err(EditError::NoNote);
        };
        let (_, note) = content.note.as_mut().ok_or(EditError::NoNote)?;
        note.citation = Some(code);
        note.is_protected = true;
        self.with_list_update(edit)
    }

    /// Заменяет выделение ссылкой на источник, при желании со страницами.
    pub fn insert_citation(
        &self,
        selection: &Selection,
        tag: &str,
        pages: &str,
    ) -> Result<WriterTransaction, EditError> {
        let code = self.citation_code(tag, pages)?;
        let edit = self.put_field(selection, InlineObject::field(code, ""))?;
        self.with_list_update(edit)
    }

    fn citation_code(&self, tag: &str, pages: &str) -> Result<String, EditError> {
        self.check_body()?;
        let source = self.sources.find(tag).ok_or(EditError::NoSource)?;
        let is_word = |symbol: char| symbol.is_alphanumeric() || "_-".contains(symbol);
        let mut code = match source.tag.chars().all(is_word) {
            true => format!("CITATION {}", source.tag),
            false => format!("CITATION {}", Code::quoted(&source.tag)),
        };
        let pages = pages.trim();
        if pages.contains(char::is_control) || pages.chars().count() > 100 {
            return Err(EditError::UnknownField);
        }
        if !pages.is_empty() {
            code.push_str(&format!(" \\p {}", Code::quoted(pages)));
        }
        code.push_str(&format!(" \\l {}", locale(self.surroundings.language)));
        Ok(code)
    }

    /// Ставит список литературы перед абзацем с курсором.
    pub fn insert_bibliography(
        &self,
        selection: &Selection,
    ) -> Result<WriterTransaction, EditError> {
        let code = format!("BIBLIOGRAPHY \\l {}", locale(self.surroundings.language));
        self.insert_block(selection, &code, Some((TITLE, "heading 1")), 1)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Authors, ParagraphId, Position, SourceField, WriterSession};

    #[test]
    fn citations_and_the_list_follow_their_sources() {
        let mut document = Document::from_lines(["Как сказано ", "Конец"]);
        document.surroundings.language = Language::Russian;
        let mut session = WriterSession::new(document);
        let mut source = Source {
            tag: "Ива20".into(),
            authors: Authors::parse("Иванов И. И."),
            ..Source::default()
        };
        source.set(SourceField::Title, "Склад");
        source.set(SourceField::Year, "2020");
        let put = |source: &Source| SourceEdit::Put(Box::new(source.clone()));
        let edit = session.model().edit_sources(&put(&source)).unwrap();
        session.commit(edit).unwrap();
        let end = Position::new(ParagraphId(0), "Как сказано ".len());
        let place = Selection::caret(end);
        let edit = session.model().insert_citation(&place, "ива20", "7");
        session.commit(edit.unwrap()).unwrap();
        let place = Selection::caret(Position::new(ParagraphId(1), 0));
        let edit = session.model().insert_bibliography(&place).unwrap();
        session.commit(edit).unwrap();
        source.set(SourceField::Year, "2021");
        let edit = session.model().edit_sources(&put(&source)).unwrap();
        session.commit(edit).unwrap();
        let paragraphs = session.model().paragraphs().iter();
        let lines: Vec<String> = paragraphs.map(|own| own.content.shown()).collect();
        assert_eq!(lines[0], "Как сказано (Иванов, 2021, с. 7)");
        assert_eq!(lines[2], "Иванов И. И. Склад. — 2021.");
        let remove = SourceEdit::Remove("Ива20".into());
        assert!(session.model().edit_sources(&remove).is_err());
    }
}
