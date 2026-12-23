//! Абзацы и содержимое строк.

use ro_i18n::Phrase;
use ro_manuscript::{Block, Break, NoteKind, Paragraph, Piece, Script, TextLook, date, field};

use super::Writer;

const FIELDS: Phrase = Phrase::new(
    "Поля с запуском программ и чтением других файлов записаны текстом",
    "Fields that start programs or read other files were written as text",
);

impl Writer<'_> {
    /// Блоки подряд. Последний абзац закрывает вызывающий.
    pub(super) fn blocks(&mut self, blocks: &[Block], level: usize, end: &str) {
        let last = blocks.len().saturating_sub(1);
        for (index, block) in blocks.iter().enumerate() {
            match block {
                Block::Paragraph(paragraph) => {
                    let end = if index == last { end } else { "\\par" };
                    self.paragraph(paragraph, level, end);
                }
                Block::Table(table) => {
                    let is_next = matches!(blocks.get(index + 1), Some(Block::Table(_)));
                    self.table(table, level + 1);
                    // Между таблицами и после последней нужен абзац.
                    if is_next || index == last {
                        let end = if index == last { end } else { "\\par" };
                        self.paragraph(&Paragraph::default(), level, end);
                    }
                }
            }
        }
        if blocks.is_empty() {
            self.paragraph(&Paragraph::default(), level, end);
        }
    }

    fn paragraph(&mut self, paragraph: &Paragraph, level: usize, end: &str) {
        self.raw("\\pard\\plain");
        if level > 0 {
            self.raw("\\intbl");
            self.word("itap", level as i32);
        }
        let style = paragraph.style.as_deref();
        let style = style.and_then(|style| self.style_number(style));
        self.word("s", style.unwrap_or_default());
        let look = self.manuscript.paragraph_look(paragraph);
        self.paragraph_look(&look);
        self.pieces(paragraph, &paragraph.pieces, false);
        // Знак конца абзаца задаёт высоту пустой строки.
        self.raw("{");
        let mark = self.manuscript.text_look(paragraph, &paragraph.mark);
        self.text_look(&mark);
        self.raw(end);
        self.raw("}\n");
    }

    fn pieces(&mut self, paragraph: &Paragraph, pieces: &[Piece], in_link: bool) {
        for piece in pieces {
            self.piece(paragraph, piece, in_link);
        }
    }

    fn piece(&mut self, paragraph: &Paragraph, piece: &Piece, in_link: bool) {
        match piece {
            Piece::Text(text, look) => {
                self.raw("{");
                self.look(paragraph, look);
                // Пробел отделяет управляющее слово, а без него станет текстом.
                if !self.output.ends_with('{') {
                    self.raw(" ");
                }
                self.text(text);
                self.raw("}");
            }
            Piece::Equation(equation, _) => {
                let text = Piece::Text(equation.to_string(), TextLook::default());
                self.piece(paragraph, &text, in_link);
            }
            Piece::Break(Break::Line) => self.raw("\\line "),
            Piece::Break(Break::Page) => self.raw("\\page "),
            Piece::Break(Break::Column) => self.raw("\\column "),
            Piece::Picture(picture) => self.picture(picture),
            Piece::Field(code, inner) if field::is_safe(code) => {
                self.field(paragraph, code, inner, in_link);
            }
            Piece::Field(_, inner) => {
                self.notice(FIELDS);
                self.pieces(paragraph, inner, in_link);
            }
            Piece::Link(_, inner) if in_link => self.pieces(paragraph, inner, in_link),
            Piece::Link(target, inner) => {
                self.field(paragraph, &field::link_code(target), inner, true);
            }
            Piece::Note(index, look) => self.note(paragraph, *index, look),
            Piece::BookmarkStart(name) => self.mark("bkmkstart", name),
            Piece::BookmarkEnd(name) => self.mark("bkmkend", name),
            Piece::CommentStart(index) => self.mark("atrfstart", &index.to_string()),
            Piece::CommentEnd(index) => {
                self.mark("atrfend", &index.to_string());
                self.comment(*index);
            }
        }
    }

    fn look(&mut self, paragraph: &Paragraph, look: &TextLook) {
        if let Some(style) = look.style.as_deref()
            && let Some(number) = self.style_number(style)
        {
            self.word("cs", number);
        }
        let look = self.manuscript.text_look(paragraph, look);
        self.text_look(&look);
    }

    fn mark(&mut self, word: &str, text: &str) {
        self.raw(&format!("{{\\*\\{word} "));
        self.text(text);
        self.raw("}");
    }

    fn field(&mut self, paragraph: &Paragraph, code: &str, inner: &[Piece], in_link: bool) {
        self.raw("{\\field{\\*\\fldinst {");
        self.text(code);
        self.raw("}}{\\fldrslt {");
        self.pieces(paragraph, inner, in_link);
        self.raw("}}}");
    }

    fn note(&mut self, paragraph: &Paragraph, index: usize, look: &TextLook) {
        let manuscript = self.manuscript;
        let Some(note) = manuscript.notes.get(index) else {
            return;
        };
        let look = TextLook {
            script: Some(Script::Above),
            ..look.clone()
        };
        self.raw("{");
        self.look(paragraph, &look);
        self.raw("\\chftn{\\footnote");
        if note.kind == NoteKind::Endnote {
            self.raw("\\ftnalt");
        }
        self.raw("{\\super\\chftn}");
        self.blocks(&note.blocks, 0, "");
        self.raw("}}");
    }

    fn comment(&mut self, index: usize) {
        let manuscript = self.manuscript;
        let Some(comment) = manuscript.comments.get(index) else {
            return;
        };
        self.mark("atnid", &comment.initials);
        self.mark("atnauthor", &comment.author);
        let date = date::to_packed(&comment.date) as i32;
        self.raw(&format!(
            "\\chatn{{\\*\\annotation{{\\*\\atndate {date}}}{{\\*\\atnref {index}}}"
        ));
        self.blocks(&comment.blocks, 0, "");
        self.raw("}");
    }
}
