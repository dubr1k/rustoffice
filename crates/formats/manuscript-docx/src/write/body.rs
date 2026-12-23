//! Текст части: абзацы, строки и то, что стоит внутри них.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use ro_codecs::xml::{escape_attribute, escape_text};
use ro_manuscript::field::is_safe;
use ro_manuscript::{
    Align, Block, Break, Manuscript, NO_LIST, NoteKind, Paragraph, Piece, Script, TextLook,
};
use ro_math_format::omml;

use super::parts::{Parts, Relation};
use super::{look, picture};

/// Где стоит текст. Сноски и примечания бывают только в основном тексте.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Region {
    Body,
    Band,
    Note(NoteKind),
    Comment,
}

/// Парные отметки: сколько концов впереди и какие начала уже открыты.
#[derive(Default)]
struct Pairs {
    ends: HashMap<String, usize>,
    open: BTreeMap<String, u32>,
    used: BTreeSet<String>,
}

pub(super) struct Writer<'a> {
    pub manuscript: &'a Manuscript,
    pub parts: &'a mut Parts,
    region: Region,
    output: String,
    related: Vec<Relation>,
    pairs: Pairs,
    /// Абзац сноски ждёт её номер.
    waits_mark: bool,
}

impl<'a> Writer<'a> {
    pub fn new(manuscript: &'a Manuscript, parts: &'a mut Parts, region: Region) -> Self {
        Self {
            manuscript,
            parts,
            region,
            output: String::new(),
            related: Vec::new(),
            pairs: Pairs::default(),
            waits_mark: false,
        }
    }

    pub fn finish(self) -> (String, Vec<Relation>) {
        (self.output, self.related)
    }

    pub fn raw(&mut self, text: &str) {
        self.output.push_str(text);
    }

    /// Следующий абзац начинается с номера сноски.
    pub fn note_mark(&mut self) {
        self.waits_mark = true;
    }

    /// Номер новой связи этой части.
    pub fn relation(&mut self, kind: &str, target: String, is_external: bool) -> usize {
        let new = (kind.to_owned(), target, is_external);
        if let Some(index) = self.related.iter().position(|known| *known == new) {
            return index + 1;
        }
        self.related.push(new);
        self.related.len()
    }

    /// Основной текст с разделами.
    pub fn document(&mut self) {
        let manuscript = self.manuscript;
        let blocks = &manuscript.blocks;
        count_ends(blocks, &mut self.pairs.ends);
        let (last, inner) = match manuscript.sections.split_last() {
            Some((last, inner)) => (last.clone(), inner),
            None => (Default::default(), &[][..]),
        };
        let mut start = 0;
        for section in inner {
            let end = section.end.clamp(start, blocks.len());
            let properties = self.section(section);
            // Свойства раздела хранит его последний абзац.
            match blocks[start..end].split_last() {
                Some((Block::Paragraph(paragraph), before)) => {
                    self.each(before);
                    self.paragraph(paragraph, &properties);
                }
                _ => {
                    self.each(&blocks[start..end]);
                    self.paragraph(&Paragraph::default(), &properties);
                }
            }
            start = end;
        }
        self.each(&blocks[start..]);
        if !matches!(blocks[start..].last(), Some(Block::Paragraph(_))) {
            self.paragraph(&Paragraph::default(), "");
        }
        let properties = self.section(&last);
        self.raw(&properties);
    }

    /// Содержимое сноски, примечания или колонтитула.
    pub fn blocks(&mut self, blocks: &[Block]) {
        count_ends(blocks, &mut self.pairs.ends);
        self.inside(blocks);
    }

    /// Блоки, последним среди которых обязан стоять абзац.
    pub fn inside(&mut self, blocks: &[Block]) {
        self.each(blocks);
        if !matches!(blocks.last(), Some(Block::Paragraph(_))) {
            self.paragraph(&Paragraph::default(), "");
        }
    }

    fn each(&mut self, blocks: &[Block]) {
        let mut was_table = false;
        for block in blocks {
            match block {
                Block::Paragraph(paragraph) => self.paragraph(paragraph, ""),
                Block::Table(table) => {
                    // Две таблицы подряд Word склеил бы в одну.
                    if was_table {
                        self.paragraph(&Paragraph::default(), "");
                    }
                    self.table(table);
                }
            }
            was_table = matches!(block, Block::Table(_));
        }
    }

    fn paragraph(&mut self, paragraph: &Paragraph, section: &str) {
        self.raw("<w:p>");
        let mut look = paragraph.look.clone();
        let known = self.manuscript.lists.len();
        look.list = look
            .list
            .filter(|(list, _)| *list < known || *list == NO_LIST);
        let mut properties = look::paragraph(paragraph.style.as_deref(), &look);
        properties += &look::properties(&paragraph.mark);
        properties += section;
        if !properties.is_empty() {
            self.raw(&format!("<w:pPr>{properties}</w:pPr>"));
        }
        if std::mem::take(&mut self.waits_mark)
            && let Region::Note(kind) = self.region
        {
            let name = match kind {
                NoteKind::Footnote => "footnoteRef",
                NoteKind::Endnote => "endnoteRef",
            };
            self.raw(&format!(
                "<w:r><w:rPr><w:vertAlign w:val=\"superscript\"/></w:rPr><w:{name}/></w:r>\
                 <w:r><w:t xml:space=\"preserve\"> </w:t></w:r>"
            ));
        }
        self.pieces(&paragraph.pieces, false);
        self.raw("</w:p>");
    }

    fn pieces(&mut self, pieces: &[Piece], in_link: bool) {
        for piece in pieces {
            self.piece(piece, in_link);
        }
    }

    fn piece(&mut self, piece: &Piece, in_link: bool) {
        match piece {
            Piece::Text(text, look) => self.text(text, look),
            Piece::Equation(equation, side) => {
                let side = side.map(|side| match side {
                    Align::Start => omml::Side::Start,
                    Align::End => omml::Side::End,
                    _ => omml::Side::Center,
                });
                self.raw(&omml::create(Some("m:"), "w:", equation, side));
            }
            Piece::Break(kind) => self.raw(match kind {
                Break::Line => "<w:r><w:br/></w:r>",
                Break::Page => "<w:r><w:br w:type=\"page\"/></w:r>",
                Break::Column => "<w:r><w:br w:type=\"column\"/></w:r>",
            }),
            Piece::Picture(picture) => {
                let target = self.parts.picture(picture);
                let relation = self.relation("image", target, false);
                let id = self.parts.drawing();
                let drawing = picture::drawing(picture, relation, id);
                self.raw(&format!("<w:r>{drawing}</w:r>"));
            }
            Piece::Field(code, result) if is_safe(code) => self.field(code, result, in_link),
            Piece::Field(_, result) => self.pieces(result, in_link),
            Piece::Link(_, inner) if in_link => self.pieces(inner, in_link),
            Piece::Link(target, inner) => self.link(target, inner),
            Piece::Note(index, look) => self.note(*index, look),
            Piece::BookmarkStart(name) => self.bookmark(name),
            Piece::BookmarkEnd(name) => {
                if let Some(left) = self.pairs.ends.get_mut(name) {
                    *left = left.saturating_sub(1);
                }
                if let Some(id) = self.pairs.open.remove(name) {
                    self.raw(&format!("<w:bookmarkEnd w:id=\"{id}\"/>"));
                }
            }
            Piece::CommentStart(index) => {
                if self.has_comment(*index) {
                    self.raw(&format!("<w:commentRangeStart w:id=\"{index}\"/>"));
                }
            }
            Piece::CommentEnd(index) => {
                if self.has_comment(*index) {
                    self.raw(&format!(
                        "<w:commentRangeEnd w:id=\"{index}\"/><w:r><w:commentReference w:id=\"{index}\"/></w:r>"
                    ));
                }
            }
        }
    }

    fn has_comment(&self, index: usize) -> bool {
        self.region == Region::Body && index < self.manuscript.comments.len()
    }

    fn text(&mut self, text: &str, look: &TextLook) {
        let end = look.revision.as_ref().map(|revision| {
            let id = self.parts.mark();
            let (start, end) = look::revision(revision, id);
            self.raw(&start);
            end
        });
        let tag = if look.is_deleted() { "delText" } else { "t" };
        self.raw(&format!("<w:r>{}", look::properties(look)));
        for (index, part) in text.split('\t').enumerate() {
            if index > 0 {
                self.raw("<w:tab/>");
            }
            if !part.is_empty() {
                let part = escape_text(part);
                self.raw(&format!("<w:{tag} xml:space=\"preserve\">{part}</w:{tag}>"));
            }
        }
        self.raw("</w:r>");
        self.raw(end.unwrap_or_default());
    }

    fn field(&mut self, code: &str, result: &[Piece], in_link: bool) {
        let code = escape_text(code);
        self.raw(&format!(
            "<w:r><w:fldChar w:fldCharType=\"begin\"/></w:r>\
             <w:r><w:instrText xml:space=\"preserve\">{code}</w:instrText></w:r>\
             <w:r><w:fldChar w:fldCharType=\"separate\"/></w:r>"
        ));
        self.pieces(result, in_link);
        self.raw("<w:r><w:fldChar w:fldCharType=\"end\"/></w:r>");
    }

    fn link(&mut self, target: &str, inner: &[Piece]) {
        let target = target.trim();
        match target.strip_prefix('#') {
            _ if target.is_empty() => return self.pieces(inner, false),
            Some(place) => self.raw(&format!(
                "<w:hyperlink w:anchor=\"{}\">",
                escape_attribute(place)
            )),
            None => {
                let relation = self.relation("hyperlink", target.to_owned(), true);
                self.raw(&format!("<w:hyperlink r:id=\"rId{relation}\">"));
            }
        }
        self.pieces(inner, true);
        self.raw("</w:hyperlink>");
    }

    fn note(&mut self, index: usize, look: &TextLook) {
        let Some(note) = self.manuscript.notes.get(index) else {
            return;
        };
        if self.region != Region::Body {
            return;
        }
        let name = match note.kind {
            NoteKind::Footnote => "footnoteReference",
            NoteKind::Endnote => "endnoteReference",
        };
        let look = TextLook {
            script: Some(Script::Above),
            ..look.clone()
        };
        self.raw(&format!(
            "<w:r>{}<w:{name} w:id=\"{}\"/></w:r>",
            look::properties(&look),
            index + 1
        ));
    }

    /// Начало закладки. Повтор имени и закладка без конца не переносятся.
    fn bookmark(&mut self, name: &str) {
        let has_end = self.pairs.ends.get(name).is_some_and(|left| *left > 0);
        if !has_end || !self.pairs.used.insert(name.to_owned()) {
            return;
        }
        let id = self.parts.mark();
        self.pairs.open.insert(name.to_owned(), id);
        self.raw(&format!(
            "<w:bookmarkStart w:id=\"{id}\" w:name=\"{}\"/>",
            escape_attribute(name)
        ));
    }
}

fn count_ends(blocks: &[Block], ends: &mut HashMap<String, usize>) {
    for block in blocks {
        match block {
            Block::Paragraph(paragraph) => count_pieces(&paragraph.pieces, ends),
            Block::Table(table) => {
                let cells = table.rows.iter().flat_map(|row| &row.cells);
                cells.for_each(|cell| count_ends(&cell.blocks, ends));
            }
        }
    }
}

fn count_pieces(pieces: &[Piece], ends: &mut HashMap<String, usize>) {
    for piece in pieces {
        match piece {
            Piece::BookmarkEnd(name) => *ends.entry(name.clone()).or_default() += 1,
            Piece::Field(_, inner) | Piece::Link(_, inner) => count_pieces(inner, ends),
            _ => {}
        }
    }
}
