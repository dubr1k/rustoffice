//! Управление свёртками в поле номеров. Выделение, поиск и операции
//! документа работают с исходными байтами, даже если часть строк скрыта.
use crate::editor::Editor;
use egui::{Align2, FontId, Key, Modifiers, Pos2, Rect, Sense, Ui, vec2};
use ro_markdown::{MarkdownSession, Selection};
use ro_view_kit::{Input, Kit, Motion};

pub(crate) const GUTTER: f32 = 20.;

impl Editor {
    pub fn toggle_block(&mut self, line: usize, session: &mut MarkdownSession) {
        let Some(last) = self.lines.block_end(line) else {
            return;
        };
        let selection = session.selection().range();
        if self.lines.folds.end(line).is_none()
            && self.lines.line_of(selection.end) > line
            && self.lines.line_of(selection.start) <= last
        {
            session.select(Selection::caret(self.lines.range(line).end));
        }
        self.lines.folds.toggle(line, last);
        self.lines.stack.hide(self.lines.folds.hidden());
        self.goal = None;
        self.preedit.clear();
        self.burst += 1;
    }

    pub fn fold_keys(&mut self, ui: &Ui, session: &mut MarkdownSession) {
        if !self.lines.is_code() {
            return;
        }
        let line = self.lines.line_of(session.selection().head);
        let keys = Modifiers::COMMAND | Modifiers::ALT;
        let close = ui.input_mut(|input| input.consume_key(keys, Key::OpenBracket));
        let open = ui.input_mut(|input| input.consume_key(keys, Key::CloseBracket));
        if close && self.lines.folds.end(line).is_none() {
            self.toggle_block(line, session);
        } else if open {
            self.lines.folds.clear();
            self.lines.stack.hide(&[]);
        }
    }

    /// Не удаляем символ на другой стороне свёртки вслепую.
    pub fn boundary(&mut self, input: &Input, session: &mut MarkdownSession) -> bool {
        if self.lines.folds.hidden().is_empty() || !session.selection().range().is_empty() {
            return false;
        }
        let head = session.selection().head;
        let line = self.lines.line_of(head);
        let range = self.lines.range(line);
        let previous = line.checked_sub(1).and_then(|i| self.lines.folds.owner(i));
        let next = self.lines.folds.end(line);
        let destination = match input {
            Input::Delete { .. } if head == range.end && next.is_some() => {
                self.toggle_block(line, session);
                return true;
            }
            Input::Backspace { .. } if head == range.start && previous.is_some() => {
                self.toggle_block(previous.unwrap(), session);
                return true;
            }
            Input::Move {
                motion: Motion::Right | Motion::WordRight,
                extend: false,
            } if head == range.end && next.is_some() => {
                let after = next.unwrap() + 1;
                if after < self.lines.len() {
                    self.lines.range(after).start
                } else {
                    head
                }
            }
            Input::Move {
                motion: Motion::Left | Motion::WordLeft,
                extend: false,
            } if head == range.start && previous.is_some() => {
                self.lines.range(previous.unwrap()).end
            }
            _ => return false,
        };
        session.select(Selection::caret(destination));
        self.goal = None;
        self.burst += 1;
        true
    }

    pub fn fold_handle(
        &self,
        ui: &mut Ui,
        kit: &Kit,
        line: usize,
        at: Pos2,
        height: f32,
        width: f32,
    ) -> bool {
        if !self.lines.can_fold(line) {
            return false;
        }
        let closed = self.lines.folds.end(line);
        let rect = Rect::from_min_size(at - vec2(GUTTER + 3., 0.), vec2(GUTTER, height));
        let response = ui.interact(rect, ui.scope_id().with(("fold", line)), Sense::click());
        let n = line + 1;
        let hint = if closed.is_some() {
            ro_i18n::tr!(
                kit.language,
                "Развернуть блок в строке {n}",
                "Expand block on line {n}"
            )
        } else {
            ro_i18n::tr!(
                kit.language,
                "Свернуть блок в строке {n}",
                "Fold block on line {n}"
            )
        };
        response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &hint));
        if response.hovered() || response.has_focus() {
            ui.painter().rect_filled(rect, 3., kit.colors.hover);
        }
        kit.code
            .chevron(ui.painter(), rect, closed.is_some(), &kit.colors);
        if let Some(last) = closed {
            let count = last - line;
            let ink = kit.code.accent(&kit.colors);
            ui.painter().text(
                at + vec2(width + 8., height * 0.5),
                Align2::LEFT_CENTER,
                format!("⋯ {count}"),
                FontId::monospace(height * 0.73),
                ink,
            );
        }
        response.on_hover_text(hint).clicked()
    }
}
