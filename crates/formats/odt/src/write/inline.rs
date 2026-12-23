//! Содержимое строки.

use std::collections::HashSet;

use ro_codecs::raster;
use ro_codecs::xml::escape_text;
use ro_i18n::Phrase;
use ro_manuscript::{
    Break, NoteKind, Paragraph, Picture, Piece, Place, RevisionKind, TextLook, Wrap,
};
use ro_odf::attribute;
use ro_odf::units::length;

use super::Writer;
use super::changes::moment;
use super::flow::Turn;

/// Что уже записано в строке.
struct Line {
    is_after_space: bool,
    /// Закладки, у которых здесь начало: конец без начала не пишется.
    marks: HashSet<String>,
    in_link: bool,
}

impl Writer<'_> {
    pub(super) fn pieces(&mut self, pieces: &[Piece]) {
        let mut line = Line {
            is_after_space: true,
            marks: HashSet::new(),
            in_link: false,
        };
        self.run(pieces, &mut line);
    }

    fn run(&mut self, pieces: &[Piece], line: &mut Line) {
        for piece in pieces {
            self.piece(piece, line);
        }
    }

    fn piece(&mut self, piece: &Piece, line: &mut Line) {
        match piece {
            Piece::Text(text, look) => self.text(text, look, line),
            Piece::Equation(equation, _) => {
                self.text(&equation.to_string(), &TextLook::default(), line);
            }
            Piece::Break(Break::Line) => {
                self.raw("<text:line-break/>");
                line.is_after_space = true;
            }
            // Разрыв внутри ссылки или поля разделить абзац не может.
            Piece::Break(_) => {}
            Piece::Picture(picture) => {
                self.picture(picture);
                line.is_after_space = false;
            }
            Piece::Field(code, inner) => self.field(code, inner, line),
            Piece::Link(target, inner) if line.in_link || target.trim().is_empty() => {
                self.run(inner, line);
            }
            Piece::Link(target, inner) => {
                self.raw(&format!(
                    "<text:a xlink:type=\"simple\"{}>",
                    attribute("xlink:href", target.trim())
                ));
                line.in_link = true;
                self.run(inner, line);
                line.in_link = false;
                self.raw("</text:a>");
            }
            Piece::Note(index, look) => self.note(*index, look, line),
            Piece::BookmarkStart(name) => {
                self.raw(&format!(
                    "<text:bookmark-start{}/>",
                    attribute("text:name", name)
                ));
                line.marks.insert(name.clone());
            }
            Piece::BookmarkEnd(name) => {
                self.raw(&format!(
                    "<text:bookmark-end{}/>",
                    attribute("text:name", name)
                ));
            }
            Piece::CommentStart(index) => self.comment(*index),
            Piece::CommentEnd(index) => {
                if !self.in_band && *index < self.manuscript.comments.len() {
                    self.raw(&format!(
                        "<office:annotation-end office:name=\"c{}\"/>",
                        index + 1
                    ));
                }
            }
        }
    }

    fn text(&mut self, text: &str, look: &TextLook, line: &mut Line) {
        let is_deleted = look.is_deleted();
        if self.in_band && is_deleted {
            return;
        }
        let revision = look.revision.as_ref().filter(|_| !self.in_band);
        let is_after = if is_deleted {
            true
        } else {
            line.is_after_space
        };
        let mut inner = ro_odf::text(text, is_after);
        let own = TextLook {
            revision: None,
            ..look.clone()
        };
        if !own.is_empty() {
            let name = self.span(&own);
            inner = format!(
                "<text:span{}>{inner}</text:span>",
                attribute("text:style-name", &name)
            );
        }
        if !is_deleted {
            line.is_after_space = text.ends_with([' ', '\t', '\n']);
        }
        let Some(revision) = revision else {
            return self.raw(&inner);
        };
        let id = self.region(revision, &inner);
        match revision.kind {
            RevisionKind::Deleted => {
                self.raw(&format!("<text:change text:change-id=\"{id}\"/>"));
            }
            RevisionKind::Inserted => self.raw(&format!(
                "<text:change-start text:change-id=\"{id}\"/>{inner}<text:change-end text:change-id=\"{id}\"/>"
            )),
        }
    }

    /// Имя стиля символов: общего или автоматического поверх него.
    fn span(&mut self, look: &TextLook) -> String {
        let properties = self.text_properties(look);
        let parent = look.style.as_ref().map(|style| self.style_name(style));
        match (parent, properties.is_empty()) {
            (Some(parent), true) => parent,
            (parent, _) => {
                let parent = parent.map(|parent| attribute("style:parent-style-name", &parent));
                let body = format!(
                    " style:family=\"text\"{}>{properties}",
                    parent.unwrap_or_default()
                );
                self.automatic("T", "style:style", &body)
            }
        }
    }

    fn note(&mut self, index: usize, look: &TextLook, line: &mut Line) {
        let Some(note) = self.manuscript.notes.get(index) else {
            return;
        };
        if self.in_band || look.is_deleted() {
            return;
        }
        let class = match note.kind {
            NoteKind::Footnote => "footnote",
            NoteKind::Endnote => "endnote",
        };
        let before = self.manuscript.notes[..index].iter();
        let number = before.filter(|other| other.kind == note.kind).count() + 1;
        self.raw(&format!(
            "<text:note text:id=\"n{index}\" text:note-class=\"{class}\">\
             <text:note-citation>{number}</text:note-citation><text:note-body>"
        ));
        self.blocks(&note.blocks, Turn::default());
        self.raw("</text:note-body></text:note>");
        line.is_after_space = false;
    }

    fn comment(&mut self, index: usize) {
        let Some(comment) = self.manuscript.comments.get(index) else {
            return;
        };
        if self.in_band {
            return;
        }
        self.raw(&format!(
            "<office:annotation office:name=\"c{}\">",
            index + 1
        ));
        self.raw(&format!(
            "<dc:creator>{}</dc:creator>",
            escape_text(&comment.author)
        ));
        if !comment.date.is_empty() {
            self.raw(&format!("<dc:date>{}</dc:date>", moment(&comment.date)));
        }
        if !comment.initials.is_empty() {
            self.raw(&format!(
                "<meta:creator-initials>{}</meta:creator-initials>",
                escape_text(&comment.initials)
            ));
        }
        self.blocks(&comment.blocks, Turn::default());
        self.raw("</office:annotation>");
    }

    /// Поля, которые есть в обоих форматах. От остальных остаётся текст.
    fn field(&mut self, code: &str, inner: &[Piece], line: &mut Line) {
        let mut words = code.split_whitespace();
        let name = words.next().unwrap_or_default().to_ascii_uppercase();
        let target = words
            .next()
            .unwrap_or_default()
            .trim_matches('"')
            .to_owned();
        let (tag, more) = match name.as_str() {
            "PAGE" => ("page-number", " text:select-page=\"current\"".to_owned()),
            "NUMPAGES" => ("page-count", String::new()),
            "NUMWORDS" => ("word-count", String::new()),
            "NUMCHARS" => ("character-count", String::new()),
            "TITLE" => ("title", String::new()),
            "SUBJECT" => ("subject", String::new()),
            "KEYWORDS" => ("keywords", String::new()),
            "COMMENTS" => ("description", String::new()),
            "AUTHOR" => ("initial-creator", String::new()),
            "LASTSAVEDBY" => ("creator", String::new()),
            "FILENAME" => ("file-name", String::new()),
            "SEQ" if !target.is_empty() => {
                if !self.sequences.contains(&target) {
                    self.sequences.push(target.clone());
                }
                let formula = attribute("text:formula", &format!("ooow:{target}+1"));
                (
                    "sequence",
                    attribute("text:name", &target) + &formula + " style:num-format=\"1\"",
                )
            }
            "REF" | "PAGEREF" if !target.is_empty() => {
                let kind = if name == "REF" { "text" } else { "page" };
                (
                    "bookmark-ref",
                    attribute("text:ref-name", &target) + &attribute("text:reference-format", kind),
                )
            }
            _ => {
                self.notice(Phrase::new(
                    "Часть полей записана обычным текстом",
                    "Some fields were written as plain text",
                ));
                return self.run(inner, line);
            }
        };
        // Внутри поля бывает только текст, оформление стоит снаружи.
        let look = inner.iter().find_map(|piece| match piece {
            Piece::Text(_, look) => Some(TextLook {
                revision: None,
                ..look.clone()
            }),
            _ => None,
        });
        let shown = Paragraph {
            pieces: inner.to_vec(),
            ..Paragraph::default()
        };
        let shown = ro_odf::text(&shown.text(), line.is_after_space);
        let field = format!("<text:{tag}{more}>{shown}</text:{tag}>");
        match look.filter(|look| !look.is_empty()) {
            Some(look) => {
                let name = self.span(&look);
                self.raw(&format!(
                    "<text:span{}>{field}</text:span>",
                    attribute("text:style-name", &name)
                ));
            }
            None => self.raw(&field),
        }
        line.is_after_space = false;
    }

    fn picture(&mut self, picture: &Picture) {
        let address = self.bundle.picture(&picture.data, picture.extension);
        let mut look = String::new();
        let (anchor, place) = match picture.place {
            Place::Inline => {
                look += " style:vertical-pos=\"top\" style:vertical-rel=\"baseline\"";
                ("as-char", String::new())
            }
            Place::Floating { left, top, wrap } => {
                look += match wrap {
                    Wrap::Around => " style:wrap=\"parallel\"",
                    Wrap::Above => " style:wrap=\"none\"",
                    Wrap::Front => " style:wrap=\"run-through\" style:run-through=\"foreground\"",
                    Wrap::Behind => " style:wrap=\"run-through\" style:run-through=\"background\"",
                };
                look += " style:vertical-pos=\"from-top\" style:vertical-rel=\"paragraph\" \
                         style:horizontal-pos=\"from-left\" style:horizontal-rel=\"page-content\"";
                let place = attribute("svg:x", &length(left)) + &attribute("svg:y", &length(top));
                ("char", place)
            }
        };
        if picture.crop != [0; 4]
            && let Some((width, height)) = raster::pixels(&picture.data)
        {
            let side = |share: i32, pixels: u32| {
                // Точек на дюйм 96, в точке 15 двадцатых долей пункта.
                let whole = f64::from(pixels.min(100_000)) * 15.0;
                length((whole * f64::from(share) / 1000.0) as i32)
            };
            let [left, top, right, bottom] = picture.crop;
            look += &format!(
                " fo:clip=\"rect({}, {}, {}, {})\"",
                side(top, height),
                side(right, width),
                side(bottom, height),
                side(left, width)
            );
        }
        let body = format!(" style:family=\"graphic\"><style:graphic-properties{look}/>");
        let style = self.automatic("fr", "style:style", &body);
        let description = match picture.description.is_empty() {
            true => String::new(),
            false => format!("<svg:desc>{}</svg:desc>", escape_text(&picture.description)),
        };
        self.raw(&format!(
            "<draw:frame{}{}{place}{}{}><draw:image{} xlink:type=\"simple\" xlink:show=\"embed\" \
             xlink:actuate=\"onLoad\"/>{description}</draw:frame>",
            attribute("draw:style-name", &style),
            attribute("text:anchor-type", anchor),
            attribute("svg:width", &length(picture.width)),
            attribute("svg:height", &length(picture.height)),
            attribute("xlink:href", &address)
        ));
    }
}
