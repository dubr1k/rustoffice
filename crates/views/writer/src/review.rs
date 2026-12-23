//! Пометки исправлений рядом с текстом: знак конца абзаца и черта на полях.

use egui::{Align2, Color32, FontId, Painter, Pos2, Stroke, pos2, vec2};
use ro_view_kit::caret;
use ro_writer::{Paragraph, RevisionKind, RevisionMark};

use crate::layout::{Piece, Placed};
use crate::paint::Scene;
use crate::shape::{DELETED, INSERTED};

const BAR: Color32 = Color32::from_rgb(0x9A, 0x9D, 0xA1);

pub(crate) fn color(mark: &RevisionMark) -> Color32 {
    match mark.kind {
        RevisionKind::Inserted => INSERTED,
        RevisionKind::Deleted => DELETED,
    }
}

impl Scene<'_, '_> {
    /// `at` — начало вёрстки абзаца, `left` — левый край листа.
    pub fn revised(
        &self,
        painter: &Painter,
        placed: &Placed,
        piece: &Piece,
        paragraph: &Paragraph,
        (at, left): (Pos2, f32),
    ) {
        if paragraph.revisions().next().is_none() {
            return;
        }
        let rows = &placed.galley.rows;
        let last = rows.len().saturating_sub(1);
        let mut changed = vec![false; rows.len()];
        let (mut offset, mut symbol) = (0, 0);
        for run in paragraph.content.runs() {
            let count = paragraph.text()[offset..offset + run.len].chars().count();
            if run.format.revision.is_some() && count > 0 {
                let place = |index| caret::symbol(&placed.galley, index).map(|(row, _)| row);
                let first = place(symbol).unwrap_or(last);
                let end = place(symbol + count - 1).unwrap_or(last);
                changed[first..=end.max(first)].fill(true);
            }
            offset += run.len;
            symbol += count;
        }
        if let Some(mark) = &paragraph.mark
            && let Some(row) = rows.last()
        {
            changed[last] = true;
            if piece.rows.contains(&last) {
                let rect = row.rect().translate(at.to_vec2());
                let font = FontId::proportional((rect.height() * 0.6).max(6.0));
                let place = rect.right_center() + vec2(2.0, 0.0);
                painter.text(place, Align2::LEFT_CENTER, "¶", font, color(mark));
            }
        }
        let sheet = self.view.layout.pages[piece.page].sheet;
        let x = left + (sheet.left - 12.0 * self.scale).max(3.0);
        let line = Stroke::new(self.scale.max(1.0), BAR);
        for (index, row) in rows.iter().enumerate() {
            if changed[index] && piece.rows.contains(&index) {
                let rect = row.rect().translate(at.to_vec2());
                painter.line_segment([pos2(x, rect.top()), pos2(x, rect.bottom())], line);
            }
        }
    }
}
