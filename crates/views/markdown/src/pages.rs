//! Документ одной лентой для экспорта и печати. На страницы её делят потом,
//! между строками.

use egui::{Pos2, Rect, Ui, UiBuilder, vec2};
use ro_markdown::{Block, BlockKind, MarkdownSession};
use ro_view_kit::Kit;

use crate::figure::{Figures, PictureFolder};
use crate::preview::Parsed;
use crate::tree::{Pressed, SIZE, Tree};

/// Размер основного текста на бумаге в пунктах.
const TEXT: f32 = 11.0;

/// Что известно о нарисованной ленте. Длины в пунктах.
#[derive(Debug, Clone, Default)]
pub struct MarkdownTape {
    pub height: f32,
    pub links: Vec<(Rect, String)>,
    /// Уровень с единицы, текст и верхний край заголовка.
    pub headings: Vec<(u8, String, f32)>,
    /// Отрезки, которые не стоит делить между страницами.
    pub keep: Vec<(f32, f32)>,
}

#[derive(Default)]
pub struct MarkdownPages {
    parsed: Parsed,
    figures: Figures,
}

impl MarkdownPages {
    /// Рисует весь документ в колонке шириной `width` с угла окна.
    pub fn draw(
        &mut self,
        ui: &mut Ui,
        kit: &mut Kit,
        session: &MarkdownSession,
        width: f32,
        folder: Option<PictureFolder<'_>>,
    ) -> MarkdownTape {
        kit.fonts.update(ui.ctx());
        self.figures.begin(ui.ctx(), folder);
        self.parsed.update(ui.ctx(), session, width);
        let zoom = TEXT / SIZE;
        let mut tree = Tree {
            kit,
            figures: &mut self.figures,
            zoom,
            editable: true,
            pressed: Pressed::default(),
            links: Vec::new(),
        };
        let mut tape = MarkdownTape::default();
        let mut tops = Vec::with_capacity(self.parsed.blocks.len() + 1);
        for (index, block) in self.parsed.blocks.iter().enumerate() {
            tops.push(tape.height);
            let place =
                Rect::from_min_size(Pos2::new(0.0, tape.height), vec2(width, f32::INFINITY));
            let mut child = ui.new_child(UiBuilder::new().max_rect(place).id_salt(index));
            child.spacing_mut().interact_size.y = 0.0;
            tree.block(&mut child, block);
            if let BlockKind::Heading(level) = block.kind {
                let heading = (level, block.text(), tape.height);
                tape.headings.push(heading);
            }
            tape.height += child.min_rect().height() + 10.0 * zoom;
        }
        tape.links = tree.links;
        tape.keep = keep(&self.parsed.blocks, &tops, TEXT);
        tape
    }
}

/// Заголовок не остаётся внизу страницы без начала следующего блока.
fn keep(blocks: &[Block], tops: &[f32], text: f32) -> Vec<(f32, f32)> {
    let mut output = Vec::new();
    let mut start = None;
    for (block, top) in blocks.iter().zip(tops) {
        if matches!(block.kind, BlockKind::Heading(_)) {
            // Подряд идущие заголовки держатся вместе.
            start.get_or_insert(*top);
        } else if let Some(from) = start.take() {
            output.push((from, top + 2.5 * text));
        }
    }
    output
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn headings_stay_with_the_text() {
        let blocks = ro_markdown::preview("текст\n\n# Один\n\n## Два\n\nещё\n\n# Конец");
        let tops = [0.0, 20.0, 50.0, 80.0, 100.0];
        assert_eq!(keep(&blocks, &tops, 10.0), [(20.0, 105.0)]);
    }
}
