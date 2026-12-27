//! Свёртки в поле TextEdit. Скрытые строки сохраняют номера и число
//! символов. Убираем только высоту и изображение, не меняя текст выделения.
use crate::{Grammar, Span, Tone};
use egui::{
    Event, Galley, Id, Key, Modifiers, Pos2, Rect, Sense, Ui,
    text::{CCursor, CCursorRange},
    text_edit::TextEditState,
    vec2,
};
use ro_view_kit::{
    Kit, caret,
    code::{Folds, opposite, partner},
};
use std::{collections::BTreeMap, sync::Arc};

pub const WIDTH: f32 = 20.;

pub struct Index {
    blocks: BTreeMap<usize, usize>,
    brackets: Vec<(usize, u8)>,
    starts: Vec<usize>,
}

impl Index {
    pub fn new(text: &str, spans: &[Span], grammar: &Grammar) -> Self {
        let mut starts = vec![0];
        let mut brackets = vec![];
        let mut spans = spans
            .iter()
            .filter(|s| matches!(s.tone, Tone::Text | Tone::Comment | Tone::Wrong))
            .peekable();
        for (i, (byte, ch)) in text.char_indices().enumerate() {
            if ch == '\n' {
                starts.push(i + 1)
            }
            if !ch.is_ascii() || opposite(ch as u8).is_none() {
                continue;
            }
            while spans.peek().is_some_and(|s| s.range.end <= byte) {
                spans.next();
            }
            if !spans.peek().is_some_and(|s| s.range.contains(&byte)) {
                brackets.push((i, ch as u8));
            }
        }
        Self {
            blocks: (grammar.blocks)(text).into_iter().collect(),
            brackets,
            starts,
        }
    }

    pub fn line(&self, at: usize) -> usize {
        self.starts
            .partition_point(|&start| start <= at)
            .saturating_sub(1)
    }

    pub fn keys(&self, ui: &Ui, id: Id, folds: &mut Folds) {
        let Some(range) = TextEditState::load(ui.ctx(), id).and_then(|s| s.cursor.char_range())
        else {
            return;
        };
        let head = range.primary.index.0;
        let line = self.line(head);
        let shortcuts = Modifiers::COMMAND | Modifiers::ALT;
        if ui.input_mut(|input| input.consume_key(shortcuts, Key::CloseBracket)) {
            folds.clear();
        }
        if ui.input_mut(|input| input.consume_key(shortcuts, Key::OpenBracket))
            && range.is_empty()
            && folds.end(line).is_none()
            && let Some(&end) = self.blocks.get(&line)
        {
            folds.toggle(line, end);
        }
        if folds.hidden().is_empty() || !range.is_empty() {
            return;
        }
        let after =
            self.starts.get(line + 1).is_some_and(|&n| n == head + 1) && folds.end(line).is_some();
        let before = self.starts[line] == head && line > 0 && folds.owner(line - 1).is_some();
        if !after && !before {
            return;
        }
        ui.input_mut(|input| {
            input.events.retain(|event| {
                let Event::Key {
                    key,
                    modifiers,
                    pressed: true,
                    ..
                } = event
                else {
                    return true;
                };
                let forward = *key == Key::Delete || modifiers.ctrl && *key == Key::K;
                let backward = *key == Key::Backspace
                    || modifiers.ctrl && matches!(key, Key::H | Key::W | Key::U);
                if after && forward {
                    folds.reveal(line + 1, line + 1);
                    return false;
                }
                if before && backward {
                    folds.reveal(line - 1, line - 1);
                    return false;
                }
                true
            })
        });
    }

    fn pair(&self, head: usize) -> Option<[usize; 2]> {
        for at in [Some(head), head.checked_sub(1)].into_iter().flatten() {
            let Ok(i) = self.brackets.binary_search_by_key(&at, |&(n, _)| n) else {
                continue;
            };
            let first = self.brackets[i].1;
            let other = if matches!(first, b'(' | b'[' | b'{') {
                partner(first, self.brackets[i + 1..].iter().copied())
            } else {
                partner(first, self.brackets[..i].iter().rev().copied())
            };
            if let Some(other) = other {
                return Some([at, other]);
            }
        }
        None
    }

    pub fn highlight(&self, ui: &Ui, kit: &Kit, head: usize, galley: &Galley, at: Pos2) {
        if let Some(pair) = self.pair(head) {
            for i in pair {
                if let Some((_, rect)) = caret::symbol(galley, i)
                    && rect.height() > 0.
                {
                    kit.code
                        .bracket(ui.painter(), rect.translate(at.to_vec2()), &kit.colors);
                }
            }
        }
    }

    pub fn controls(
        &self,
        ui: &mut Ui,
        kit: &Kit,
        id: Id,
        galley: &Galley,
        offset: Pos2,
        folds: &mut Folds,
    ) {
        let clip = ui.clip_rect();
        let top = galley
            .rows
            .partition_point(|r| r.rect().bottom() + offset.y <= clip.top());
        let mut toggle = None;
        for (&line, &last) in self.blocks.range(top..) {
            let Some(row) = galley.rows.get(line) else {
                continue;
            };
            if row.size.y == 0. {
                continue;
            }
            let pos = offset + vec2(0., row.pos.y);
            if pos.y > clip.bottom() {
                break;
            }
            let rect = Rect::from_min_size(pos, vec2(WIDTH, row.size.y));
            let closed = folds.end(line).is_some();
            let response = ui.interact(rect, id.with(("fold", line)), Sense::click());
            let name = if closed {
                kit.language.pick("Развернуть блок", "Expand block")
            } else {
                kit.language.pick("Свернуть блок", "Fold block")
            };
            let hint = format!("{name} · {}", line + 1);
            response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &hint));
            if response.hovered() {
                ui.painter().rect_filled(rect, 3., kit.colors.hover);
            }
            kit.code.chevron(ui.painter(), rect, closed, &kit.colors);
            if response.on_hover_text(hint).clicked() {
                toggle = Some((line, last));
            }
        }
        if let Some((line, last)) = toggle {
            folds.toggle(line, last);
            if let Some(mut state) = TextEditState::load(ui.ctx(), id)
                && let Some(range) = state.cursor.char_range()
                && let Some(&next) = self.starts.get(line + 1)
            {
                let a = range.primary.index.0;
                let b = range.secondary.index.0;
                if self.line(a.max(b)) > line && self.line(a.min(b)) <= last {
                    let head = CCursor::new(next.saturating_sub(1));
                    state
                        .cursor
                        .set_char_range(Some(CCursorRange::two(head, head)));
                    state.store(ui.ctx(), id);
                }
            }
            ui.memory_mut(|m| m.request_focus(id));
            ui.ctx().request_repaint();
        }
    }
}

pub fn folded(mut galley: Arc<Galley>, folds: &Folds) -> Arc<Galley> {
    if folds.hidden().is_empty() {
        return galley;
    }
    let layout = Arc::make_mut(&mut galley);
    let mut skipped = 0.;
    let mut bounds = Rect::NOTHING;
    for (i, row) in layout.rows.iter_mut().enumerate() {
        row.pos.y -= skipped;
        if folds.owner(i).is_some() {
            let own = Arc::make_mut(&mut row.row);
            skipped += own.size.y;
            own.size.y = 0.;
            layout.num_indices -= own.visuals.mesh.indices.len();
            layout.num_vertices -= own.visuals.mesh.vertices.len();
            own.visuals = Default::default();
            // Текстовое поле может раскрасить часть выделения до раскрытия
            // блока. После удаления сетки у глифов нет ни одной вершины.
            for glyph in &mut own.glyphs {
                glyph.first_vertex = 0;
            }
        } else {
            bounds = bounds.union(row.visuals.mesh_bounds.translate(row.pos.to_vec2()));
        }
    }
    layout.rect.max.y -= skipped;
    layout.mesh_bounds = bounds;
    galley
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn folding_preserves_positions_and_galley_cache() {
        let ctx = egui::Context::default();
        let mut f = Folds::default();
        f.toggle(0, 2);
        let mut output = ctx.run_ui(Default::default(), |ui| {
            let text = "Sub Пример()\n    MsgBox \"да\"\nEnd Sub\nnext";
            let original = ui.painter().layout_no_wrap(
                text.into(),
                egui::FontId::monospace(14.),
                egui::Color32::WHITE,
            );
            let mut short = folded(original.clone(), &f);
            assert_eq!(short.text(), text);
            assert_eq!(short.rows[1].size.y, 0.);
            assert_eq!(short.rows[1].glyphs.len(), original.rows[1].glyphs.len());
            assert!(short.rows[1].visuals.mesh.indices.is_empty());
            assert!(original.rows[1].size.y > 0.);
            assert_eq!(short.rows[3].pos.y, original.rows[1].pos.y);
            assert_eq!(
                caret::hit(&short, vec2(0., short.rows[3].rect().center().y)),
                text.chars().count() - 4
            );
            let range = CCursorRange::two(CCursor::new(0), CCursor::new(20));
            egui::text_selection::visuals::paint_text_selection(
                &mut short,
                ui.visuals(),
                &range,
                None,
            );
        });
        output.textures_delta.clear();
    }
}
