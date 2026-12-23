//! Прямое оформление без повторов.
//!
//! RTF перечисляет у каждого абзаца и куска текста все свойства, даже
//! пришедшие из стиля, а отсутствие свойства значит «выключено». Здесь остаётся
//! только то, чем текст отличается от своего стиля.

use std::collections::HashMap;

use ro_manuscript::{
    Align, Block, Edge, Leading, Manuscript, NO_LIST, Paragraph, ParagraphLook, Piece, Script,
    TextLook, Underline,
};

/// Общее описание без текста: по нему видно, что даёт стиль.
struct Base {
    manuscript: Manuscript,
}

pub(super) fn settle(manuscript: &mut Manuscript) {
    let full: HashMap<String, (TextLook, ParagraphLook)> = manuscript
        .styles
        .iter()
        .map(|style| {
            (
                style.id.clone(),
                (style.text.clone(), style.paragraph.clone()),
            )
        })
        .collect();
    let default = (manuscript.text.clone(), manuscript.paragraph.clone());
    for style in &mut manuscript.styles {
        let parent = style.parent.as_ref().and_then(|parent| full.get(parent));
        let (text, paragraph) = parent.unwrap_or(&default);
        style.text = own_text(&style.text, &text.over(&default.0), &default.0);
        style.paragraph = own_paragraph(&style.paragraph, &paragraph.over(&default.1), &default.1);
    }
    let base = Base {
        manuscript: Manuscript {
            text: manuscript.text.clone(),
            paragraph: manuscript.paragraph.clone(),
            styles: manuscript.styles.clone(),
            lists: manuscript.lists.clone(),
            ..Manuscript::default()
        },
    };
    base.blocks(&mut manuscript.blocks);
    for note in &mut manuscript.notes {
        base.blocks(&mut note.blocks);
    }
    for comment in &mut manuscript.comments {
        base.blocks(&mut comment.blocks);
    }
    for section in &mut manuscript.sections {
        for bands in [&mut section.headers, &mut section.footers] {
            for blocks in [&mut bands.every, &mut bands.first, &mut bands.even] {
                base.blocks(blocks.as_deref_mut().unwrap_or_default());
            }
        }
    }
}

impl Base {
    fn blocks(&self, blocks: &mut [Block]) {
        for block in blocks {
            match block {
                Block::Paragraph(paragraph) => self.paragraph(paragraph),
                Block::Table(table) => {
                    for cell in table.rows.iter_mut().flat_map(|row| &mut row.cells) {
                        self.blocks(&mut cell.blocks);
                    }
                }
            }
        }
    }

    fn paragraph(&self, paragraph: &mut Paragraph) {
        // Пустой абзац того же стиля и списка показывает, что уже задано.
        let same = Paragraph {
            style: paragraph.style.clone(),
            look: ParagraphLook {
                list: paragraph.look.list,
                ..ParagraphLook::default()
            },
            ..Paragraph::default()
        };
        let base = self.manuscript.paragraph_look(&same);
        let list = paragraph.look.list;
        paragraph.look = own_paragraph(&paragraph.look, &base, &self.manuscript.paragraph);
        let style = Paragraph {
            look: ParagraphLook::default(),
            ..same.clone()
        };
        let inherited = self.manuscript.paragraph_look(&style).list;
        paragraph.look.list = match list {
            None if inherited.is_some_and(|(list, _)| list != NO_LIST) => Some((NO_LIST, 0)),
            own => own.filter(|own| Some(*own) != inherited),
        };
        self.text(&same, &mut paragraph.mark);
        self.pieces(&same, &mut paragraph.pieces);
    }

    fn pieces(&self, paragraph: &Paragraph, pieces: &mut Vec<Piece>) {
        for piece in pieces.iter_mut() {
            match piece {
                Piece::Text(_, look) | Piece::Note(_, look) => self.text(paragraph, look),
                Piece::Field(_, inner) | Piece::Link(_, inner) => self.pieces(paragraph, inner),
                _ => {}
            }
        }
        // Соседи, которые отличались только записью, снова одно целое.
        pieces.dedup_by(|next, last| match (next, last) {
            (Piece::Text(text, look), Piece::Text(start, known)) if look == known => {
                start.push_str(text);
                true
            }
            _ => false,
        });
    }

    fn text(&self, paragraph: &Paragraph, look: &mut TextLook) {
        let style = TextLook {
            style: look.style.clone(),
            ..TextLook::default()
        };
        let base = self.manuscript.text_look(paragraph, &style);
        let own = own_text(look, &base, &self.manuscript.text);
        *look = TextLook {
            style: look.style.take(),
            revision: look.revision.take(),
            ..own
        };
    }
}

/// Значение, если оно отличается от основы. Отсутствие значит умолчание.
fn own<T: Clone + PartialEq>(direct: &Option<T>, base: &Option<T>, default: T) -> Option<T> {
    let direct = direct.clone().unwrap_or_else(|| default.clone());
    let base = base.clone().unwrap_or(default);
    (direct != base).then_some(direct)
}

fn own_text(direct: &TextLook, base: &TextLook, default: &TextLook) -> TextLook {
    let flag = |direct: &Option<bool>, base: &Option<bool>| own(direct, base, false);
    TextLook {
        style: None,
        font: own(
            &direct.font,
            &base.font,
            default.font.clone().unwrap_or_default(),
        )
        .filter(|font| !font.is_empty()),
        half_points: own(&direct.half_points, &base.half_points, 24),
        bold: flag(&direct.bold, &base.bold),
        italic: flag(&direct.italic, &base.italic),
        underline: own(&direct.underline, &base.underline, Underline::None),
        strike: flag(&direct.strike, &base.strike),
        double_strike: flag(&direct.double_strike, &base.double_strike),
        caps: flag(&direct.caps, &base.caps),
        small_caps: flag(&direct.small_caps, &base.small_caps),
        hidden: flag(&direct.hidden, &base.hidden),
        script: own(&direct.script, &base.script, Script::Normal),
        // Цвет «как обычно» поверх цветного стиля — чёрный.
        color: own(&direct.color, &base.color, [0; 3]),
        background: direct
            .background
            .filter(|_| direct.background != base.background),
        spacing: own(&direct.spacing, &base.spacing, 0),
        raise: own(&direct.raise, &base.raise, 0),
        language: direct
            .language
            .clone()
            .filter(|_| direct.language != base.language),
        revision: None,
    }
}

fn own_paragraph(
    direct: &ParagraphLook,
    base: &ParagraphLook,
    default: &ParagraphLook,
) -> ParagraphLook {
    let length = |direct: &Option<i32>, base: &Option<i32>| own(direct, base, 0);
    let flag = |direct: &Option<bool>, base: &Option<bool>| own(direct, base, false);
    ParagraphLook {
        align: own(&direct.align, &base.align, Align::Start),
        before: length(&direct.before, &base.before),
        after: length(&direct.after, &base.after),
        start: length(&direct.start, &base.start),
        end: length(&direct.end, &base.end),
        first: length(&direct.first, &base.first),
        leading: own(&direct.leading, &base.leading, Leading::Lines(240)),
        tabs: {
            let is_new = |tab: &&ro_manuscript::Tab| !base.tabs.contains(tab);
            direct.tabs.iter().filter(is_new).copied().collect()
        },
        page_break: flag(&direct.page_break, &base.page_break),
        keep_next: flag(&direct.keep_next, &base.keep_next),
        keep_lines: flag(&direct.keep_lines, &base.keep_lines),
        widow_control: own(
            &direct.widow_control,
            &base.widow_control,
            default.widow_control.unwrap_or_default(),
        ),
        contextual: flag(&direct.contextual, &base.contextual),
        edges: std::array::from_fn(|side| {
            let (direct, base) = (direct.edges[side], base.edges[side]);
            // Линия нулевой толщины отменяет линию стиля.
            (direct != base).then(|| direct.unwrap_or(Edge::default()))
        }),
        fill: direct.fill.filter(|_| direct.fill != base.fill),
        // Без своего уровня абзац остаётся заголовком, если им его сделал стиль.
        outline: direct.outline.filter(|own| Some(*own) != base.outline),
        list: direct.list,
    }
}
