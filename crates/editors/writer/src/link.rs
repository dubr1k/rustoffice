//! Гиперссылки: адрес принадлежит символам, а не отдельному объекту.

use std::ops::Range;

use ro_i18n::Phrase;

use crate::{
    Document, EditError, Fragment, Link, Operation, ParagraphId, Position, Selection, StyleKind,
    TextFormat, WriterTransaction,
};

/// Цвет ссылки в документе, где нет символьного стиля «Гиперссылка».
const COLOR: [u8; 3] = [0x05, 0x63, 0xC1];

impl Link {
    pub const MAX_LENGTH: usize = 2048;

    /// Новая ссылка: веб-страница, почта или закладка документа.
    pub fn new(target: &str) -> Result<Self, EditError> {
        let target = target.trim();
        let lower = target.to_ascii_lowercase();
        let known = ["https://", "http://", "mailto:", "#"]
            .iter()
            .any(|scheme| lower.len() > scheme.len() && lower.starts_with(scheme));
        let plain = |symbol: char| {
            !symbol.is_control() && !symbol.is_whitespace() && !matches!(symbol, '"' | '<' | '>')
        };
        if known && target.len() <= Self::MAX_LENGTH && target.chars().all(plain) {
            Ok(Self {
                target: target.to_owned(),
                origin: None,
            })
        } else {
            Err(EditError::InvalidLink)
        }
    }
}

impl Document {
    /// Ссылка у курсора или в начале выделения и занятый ею текст.
    pub fn link_at(&self, selection: &Selection) -> Option<(ParagraphId, Range<usize>, Link)> {
        let (start, _) = self.ordered(selection);
        let paragraph = self.paragraph(start.paragraph).ok()?;
        let after = paragraph.content.format_after(start.offset).link;
        let link = match after {
            None if selection.is_caret() => paragraph.content.format_before(start.offset).link,
            found => found,
        }?;
        let spans = spans(&paragraph.content);
        let mut found: Option<Range<usize>> = None;
        for (range, format) in spans {
            let same = format.link.as_ref() == Some(&link);
            match &mut found {
                Some(known) if same && known.end == range.start => known.end = range.end,
                Some(known) if known.end >= start.offset && known.start <= start.offset => break,
                _ if same => found = Some(range),
                _ => {}
            }
        }
        Some((paragraph.id, found?, link))
    }

    /// Назначает выделению адрес. Без выделения меняется ссылка у курсора,
    /// а если её нет, адрес вставляется как текст. `None` убирает ссылку.
    pub fn set_link(
        &self,
        selection: &Selection,
        target: Option<&str>,
    ) -> Result<WriterTransaction, EditError> {
        let link = target.map(Link::new).transpose()?;
        let label = match &link {
            Some(_) => Phrase::new("Гиперссылка", "Hyperlink"),
            None => Phrase::new("Удаление гиперссылки", "Remove hyperlink"),
        };
        let mut place = *selection;
        if selection.is_caret() {
            match (self.link_at(selection), &link) {
                (Some((paragraph, range, _)), _) => place = Selection::within(paragraph, range),
                (None, Some(link)) => return self.insert_link(selection.head, link, label),
                (None, None) => return Err(EditError::NoLink),
            }
        }
        let (start, end) = self.ordered(&place);
        let mut operations = Vec::new();
        for paragraph in self.touched(&place)? {
            let from = if paragraph.id == start.paragraph {
                start.offset
            } else {
                0
            };
            let to = if paragraph.id == end.paragraph {
                end.offset
            } else {
                paragraph.len()
            };
            if from == to {
                continue;
            }
            let fragment = paragraph.content.slice(from..to)?;
            let had_link = fragment.runs().iter().any(|run| run.format.link.is_some());
            if link.is_none() && !had_link {
                continue;
            }
            operations.push(Operation::Replace {
                paragraph: paragraph.id,
                range: from..to,
                with: fragment.restyle(|format| match &link {
                    Some(link) => self.attach_link(format, link),
                    None => detach_link(format),
                }),
            });
        }
        if operations.is_empty() {
            return Err(EditError::NoLink);
        }
        Ok(WriterTransaction::new(label, operations))
    }

    fn insert_link(
        &self,
        at: Position,
        link: &Link,
        label: Phrase,
    ) -> Result<WriterTransaction, EditError> {
        let content = &self.paragraph(at.paragraph)?.content;
        let mut format = crate::commands::typing_format(self, content, at.offset);
        self.attach_link(&mut format, link);
        let with = Fragment::plain(&link.target, format);
        let caret = Position::new(at.paragraph, at.offset + with.len());
        let operation = Operation::Replace {
            paragraph: at.paragraph,
            range: at.offset..at.offset,
            with,
        };
        Ok(WriterTransaction::single(label, operation).select(Selection::caret(caret)))
    }

    /// Существующая ссылка сохраняет свой вид, новая получает обычный.
    pub fn attach_link(&self, format: &mut TextFormat, link: &Link) {
        if format.link.is_none() {
            let style = self.styles.iter().find(|style| {
                style.kind == StyleKind::Character && style.name.eq_ignore_ascii_case("hyperlink")
            });
            match style {
                Some(style) => format.style = Some(style.id.clone()),
                None => {
                    format.color = Some(COLOR);
                    format.underline = Some(true);
                }
            }
        }
        if format
            .link
            .as_ref()
            .is_none_or(|known| known.target != link.target)
        {
            format.link = Some(link.clone());
        }
    }
}

/// Убирает адрес вместе с видом, который он дал тексту.
pub(crate) fn detach_link(format: &mut TextFormat) {
    if format.link.take().is_some() {
        format.style = None;
        format.color = None;
        format.underline = None;
    }
}

fn spans(content: &Fragment) -> impl Iterator<Item = (Range<usize>, &TextFormat)> {
    let mut at = 0;
    content.runs().iter().map(move |run| {
        let start = at;
        at += run.len;
        (start..at, &run.format)
    })
}
