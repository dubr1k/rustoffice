//! Строка заметки в оформленный текст Writer.

use ro_documents::read_picture;
use ro_markdown::{Block, Inline};
use ro_writer::{Alignment, Fragment, InlineObject, Link, Note, TextFormat};

use super::draft::{Draft, Later};
use super::looks::MONO;
use crate::footnotes;
use crate::tags::{Tag, tag};

/// Цвет ссылки в Word.
const LINK: [u8; 3] = [0x05, 0x63, 0xC1];

/// Текст абзаца и то, что встанет в него позже.
#[derive(Default)]
pub(super) struct Piece {
    pub text: Fragment,
    /// Место в байтах до любых вставок.
    pub later: Vec<(usize, Later)>,
}

impl From<Fragment> for Piece {
    fn from(text: Fragment) -> Self {
        Self {
            text,
            later: Vec::new(),
        }
    }
}

impl Piece {
    pub fn bold(mut self) -> Self {
        self.text = self.text.restyle(|format| format.bold = Some(true));
        self
    }

    pub fn is_blank(&self) -> bool {
        self.later.is_empty() && self.text.text().trim().is_empty()
    }

    /// Убирает пробелы по краям: рядом стояла формула на своей строке.
    pub fn trim(&mut self) {
        let text = self.text.text();
        let start = text.len() - text.trim_start().len();
        let end = text.trim_end().len().max(start);
        if let Ok(kept) = self.text.slice(start..end) {
            self.text = kept;
            for (offset, _) in &mut self.later {
                *offset = (*offset).clamp(start, end) - start;
            }
        }
    }
}

impl Draft<'_> {
    pub(super) fn piece(&mut self, inlines: &[Inline]) -> Piece {
        let mut piece = Piece::default();
        let is_alone = inlines.len() == 1;
        for inline in inlines {
            if inline.is_image {
                self.picture(inline, &mut piece);
            } else if inline.style.note {
                self.mark(inline, &mut piece);
            } else {
                self.words(inline, is_alone, &mut piece);
            }
        }
        piece
    }

    fn words(&mut self, inline: &Inline, is_alone: bool, piece: &mut Piece) {
        let style = inline.style;
        if style.html {
            match tag(&inline.text) {
                Tag::Break => return piece.text.push_text("\n", TextFormat::default()),
                Tag::Comment => return,
                _ => {}
            }
        }
        let on = |is_on: bool| is_on.then_some(true);
        let is_mono = style.code || style.html || style.math && inline.equation.is_none();
        let mut format = TextFormat {
            bold: on(style.bold),
            italic: on(style.italic),
            strike: on(style.strike),
            font: is_mono.then(|| MONO.to_owned()),
            ..TextFormat::default()
        };
        if let Some(equation) = &inline.equation {
            let object = InlineObject {
                block: (style.display && is_alone).then_some(Alignment::Center),
                ..InlineObject::math(equation.clone())
            };
            return piece.text.push_object(object, format);
        }
        // Запись, которую не удалось понять, остаётся текстом.
        self.has_losses |= style.math;
        attach(&mut format, inline.target.as_deref());
        piece.text.push_text(&inline.text, format);
    }

    fn picture(&mut self, inline: &Inline, piece: &mut Piece) {
        let target = inline.target.as_deref().unwrap_or_default();
        let label: String = inline.text.chars().filter(|c| !c.is_control()).collect();
        let bytes = self.pictures.read(target);
        if let Some(picture) = bytes.and_then(|bytes| read_picture(bytes).ok()) {
            let at = piece.text.len();
            return piece.later.push((at, Later::Picture(picture, label)));
        }
        self.has_losses = true;
        let mut format = TextFormat::default();
        attach(&mut format, Some(target));
        let label = if label.trim().is_empty() {
            target
        } else {
            &label
        };
        piece.text.push_text(&format!("[{label}]"), format);
    }

    /// Повторный знак получает свою сноску с тем же текстом.
    fn mark(&mut self, inline: &Inline, piece: &mut Piece) {
        let label = footnotes::label(&inline.text);
        let mut notes = self.notes.iter_mut();
        let note = notes.find(|note| note.label == label);
        let text = note.and_then(|note| {
            let text = Note::clean(&words_of(note.block)).ok()?;
            note.marks += 1;
            Some(text)
        });
        match text {
            Some(text) => piece.later.push((piece.text.len(), Later::Note(text))),
            None => piece.text.push_text(&inline.text, TextFormat::default()),
        }
    }
}

fn attach(format: &mut TextFormat, target: Option<&str>) {
    let link = target.filter(|target| crate::is_address(target));
    if let Some(link) = link.and_then(|target| Link::new(target).ok()) {
        format.link = Some(link);
        format.color = Some(LINK);
        format.underline = Some(true);
    }
}

/// Текст сноски без оформления: абзацы отдельными строками.
fn words_of(block: &Block) -> String {
    let own = Some(block.text()).filter(|text| !text.trim().is_empty());
    let inner = block.children.iter().map(words_of);
    let lines: Vec<String> = own.into_iter().chain(inner).collect();
    lines.join("\n")
}
