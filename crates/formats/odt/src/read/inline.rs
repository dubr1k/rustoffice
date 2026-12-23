//! Содержимое строки.

use ro_codecs::xml::NodeId;
use ro_manuscript::{
    Block, Break, Comment, MAX_DEPTH, Note, NoteKind, Paragraph, Piece, TextLook,
    drop_leading_space,
};

use super::changes::date;
use super::{Place, Reader, field, look};

/// Собираемый абзац.
pub(super) struct Strand {
    pub paragraph: Paragraph,
    /// Содержимое надписей: в строке ему нет места.
    pub after: Vec<Block>,
    /// Следующий пробел лишний: перед ним уже стоит пробел или начало абзаца.
    pub is_after_space: bool,
}

impl Default for Strand {
    fn default() -> Self {
        Self {
            paragraph: Paragraph::default(),
            after: Vec::new(),
            is_after_space: true,
        }
    }
}

impl Strand {
    /// Текст файла: подряд идущие пробелы и переводы строк — один пробел.
    fn characters(&mut self, text: &str, look: &TextLook) {
        let mut plain = String::new();
        for symbol in text.chars() {
            let is_space = matches!(symbol, ' ' | '\t' | '\r' | '\n');
            if !is_space {
                plain.push(symbol);
            } else if !self.is_after_space {
                plain.push(' ');
            }
            self.is_after_space = is_space;
        }
        self.paragraph.push(&plain, look);
    }

    fn exact(&mut self, text: &str, look: &TextLook) {
        self.paragraph.push(text, look);
        self.is_after_space = false;
    }

    /// Куски, которые добавит действие, отдельно от уже готовых.
    fn aside(&mut self, fill: impl FnOnce(&mut Self)) -> Vec<Piece> {
        let ready = std::mem::take(&mut self.paragraph.pieces);
        fill(self);
        std::mem::replace(&mut self.paragraph.pieces, ready)
    }
}

impl Reader<'_> {
    pub(super) fn inline(
        &mut self,
        place: Place<'_>,
        node: NodeId,
        look: &TextLook,
        strand: &mut Strand,
    ) {
        if place.depth > MAX_DEPTH * 2 {
            return;
        }
        for child in place.part.nodes(node) {
            if let Some(text) = place.part.characters(child) {
                let look = self.revised(look);
                strand.characters(&text, &look);
            } else {
                self.one(place, child, look, strand);
            }
        }
    }

    fn revised(&self, look: &TextLook) -> TextLook {
        TextLook {
            revision: self.revision.clone(),
            ..look.clone()
        }
    }

    fn one(&mut self, place: Place<'_>, node: NodeId, look: &TextLook, strand: &mut Strand) {
        let part = place.part;
        let deeper = Place {
            depth: place.depth + 1,
            ..place
        };
        let get = |name: &str| part.attribute(node, name);
        match part.name(node) {
            ("text", "span") => {
                let look = self.span(place, &get("text:style-name").unwrap_or_default(), look);
                self.inline(deeper, node, &look, strand);
            }
            ("text", "s") => {
                let count = part.number(node, "text:c").unwrap_or(1).clamp(0, 10_000);
                let look = self.revised(look);
                strand.exact(&" ".repeat(count as usize), &look);
            }
            ("text", "tab") => {
                let look = self.revised(look);
                strand.exact("\t", &look);
            }
            ("text", "line-break") => {
                strand.paragraph.pieces.push(Piece::Break(Break::Line));
                strand.is_after_space = true;
            }
            ("text", "a") => {
                let target = get("xlink:href").unwrap_or_default();
                let name = get("text:style-name").unwrap_or_default();
                let look = self.span(place, &name, look);
                let inner = strand.aside(|strand| self.inline(deeper, node, &look, strand));
                strand
                    .paragraph
                    .pieces
                    .push(Piece::Link(link(&target), inner));
            }
            ("text", "note") => self.note(deeper, node, look, strand),
            ("office", "annotation") => self.annotation(deeper, node, strand),
            ("office", "annotation-end") => {
                let index = get("office:name").and_then(|name| self.comments.get(&name).copied());
                let end = index.map(Piece::CommentEnd);
                strand.paragraph.pieces.extend(end);
            }
            ("text", "bookmark" | "reference-mark") => {
                if let Some(name) = get("text:name") {
                    let name = bookmark(&name);
                    let pieces = &mut strand.paragraph.pieces;
                    pieces.push(Piece::BookmarkStart(name.clone()));
                    pieces.push(Piece::BookmarkEnd(name));
                }
            }
            ("text", "bookmark-start" | "reference-mark-start") => {
                let start = get("text:name").map(|name| Piece::BookmarkStart(bookmark(&name)));
                strand.paragraph.pieces.extend(start);
            }
            ("text", "bookmark-end" | "reference-mark-end") => {
                let end = get("text:name").map(|name| Piece::BookmarkEnd(bookmark(&name)));
                strand.paragraph.pieces.extend(end);
            }
            ("text", "change-start") => {
                self.begin_change(&get("text:change-id").unwrap_or_default());
            }
            ("text", "change-end") => self.revision = None,
            ("text", "change") => {
                let id = get("text:change-id").unwrap_or_default();
                self.removed(deeper, &id, &mut strand.paragraph);
            }
            ("text", "ruby") => {
                if let Some(base) = part.child(node, "text:ruby-base") {
                    self.inline(deeper, base, look, strand);
                }
            }
            ("draw", _) => self.shape(deeper, node, strand),
            ("text", "soft-page-break" | "toc-mark" | "alphabetical-index-mark") => {}
            ("text", _) => match field::code(part, node) {
                Some(code) => {
                    strand.is_after_space = false;
                    let inner = strand.aside(|strand| self.inline(deeper, node, look, strand));
                    strand.paragraph.pieces.push(Piece::Field(code, inner));
                }
                None => self.inline(deeper, node, look, strand),
            },
            // Новые версии оборачивают текст в свои элементы.
            ("loext", "content-control") => self.inline(deeper, node, look, strand),
            _ => {}
        }
    }

    /// Оформление куска: своё поверх внешнего.
    fn span(&self, place: Place<'_>, name: &str, outer: &TextLook) -> TextLook {
        let sheet = &self.file.styles;
        let Some(style) = sheet.find(place.scope, "text", name) else {
            return outer.clone();
        };
        let own = match style.is_automatic {
            true => TextLook {
                style: style
                    .parent
                    .as_deref()
                    .and_then(|parent| self.style("text", parent)),
                ..look::text(sheet, style)
            },
            false => TextLook {
                style: self.style("text", name),
                ..TextLook::default()
            },
        };
        own.over(outer)
    }

    fn note(&mut self, place: Place<'_>, node: NodeId, look: &TextLook, strand: &mut Strand) {
        let part = place.part;
        let Some(body) = part.child(node, "text:note-body") else {
            return;
        };
        let class = part.attribute(node, "text:note-class");
        let kind = match class.as_deref() {
            Some("endnote") => NoteKind::Endnote,
            _ => NoteKind::Footnote,
        };
        let mut blocks = Vec::new();
        self.flow(place.inside(), body, &mut blocks);
        drop_leading_space(&mut blocks);
        self.output.notes.push(Note { kind, blocks });
        let index = self.output.notes.len() - 1;
        let look = self.revised(look);
        strand.paragraph.pieces.push(Piece::Note(index, look));
        strand.is_after_space = false;
    }

    fn annotation(&mut self, place: Place<'_>, node: NodeId, strand: &mut Strand) {
        let part = place.part;
        let text = |names: &[&str]| {
            let mut nodes = names.iter().filter_map(|name| part.child(node, name));
            let node = nodes.next();
            node.map_or_else(String::new, |node| part.text(node).trim().to_owned())
        };
        let mut blocks = Vec::new();
        self.flow(place.inside(), node, &mut blocks);
        self.output.comments.push(Comment {
            author: text(&["dc:creator"]),
            initials: text(&["meta:creator-initials", "loext:sender-initials"]),
            date: date(&text(&["dc:date"])),
            blocks,
        });
        let index = self.output.comments.len() - 1;
        strand.paragraph.pieces.push(Piece::CommentStart(index));
        let name = part.attribute(node, "office:name").unwrap_or_default();
        if self.ended.contains(&name) {
            self.comments.insert(name, index);
        } else {
            strand.paragraph.pieces.push(Piece::CommentEnd(index));
        }
    }
}

/// Имя закладки Word: буквы, цифры и черта, не длиннее 40 знаков.
pub(super) fn bookmark(name: &str) -> String {
    let clean = |symbol: char| match symbol.is_alphanumeric() {
        true => symbol,
        false => '_',
    };
    name.chars().map(clean).take(40).collect()
}

/// Ссылка на место в документе: к имени LibreOffice дописывает вид места.
fn link(target: &str) -> String {
    match target.strip_prefix('#') {
        Some(place) => {
            let name = place.split_once('|').map_or(place, |(name, _)| name);
            format!("#{}", bookmark(name))
        }
        None => target.to_owned(),
    }
}
