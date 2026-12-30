//! Строка помощи живёт над листом и не закрывает выбираемые ячейки.
use super::{Edit, changed};
use crate::formula::{self, context, help};
use egui::{Key, Modifiers, RichText, Ui};
use ro_sheets::SheetsSession;
use ro_view_kit::Kit;

impl Edit {
    pub(crate) fn formula(&self) -> bool {
        self.text.starts_with('=')
    }
    pub(super) fn set_position(&mut self, start: usize, end: usize) {
        let span = context::byte(&self.text, start)..context::byte(&self.text, end);
        if self
            .pointed
            .as_ref()
            .is_some_and(|p| p.end != span.end || !span.is_empty())
        {
            self.pointed = None;
        }
        self.caret = span;
    }
    pub(super) fn reference_position(&self) -> Option<std::ops::Range<usize>> {
        if let Some(span) = &self.pointed {
            return Some(span.clone());
        }
        let before = &self.text[..self.caret.start];
        let after = self.text[self.caret.end..].trim_start();
        (formula::expects_reference(before)
            && (after.is_empty()
                || after.starts_with([
                    ')', ',', ';', '+', '-', '*', '/', '^', '&', '=', '<', '>', '%',
                ])))
        .then(|| self.caret.clone())
    }
    fn replace(&mut self, span: std::ops::Range<usize>, value: &str) {
        let at = span.start + value.len();
        let mut text = std::mem::take(&mut self.text);
        text.replace_range(span, value);
        changed(self, text);
        self.caret = at..at;
        self.cursor = Some(self.text[..at].chars().count());
        self.wants_focus = true;
    }
    pub(super) fn toggle_absolute(&mut self) {
        if let Some((span, value)) =
            context::cycle(&self.text, self.text[..self.caret.end].chars().count())
        {
            let start = span.start;
            let pointing = self.pointed.clone();
            self.replace(span, &value);
            if let Some(p) = pointing {
                self.pointed = Some(p.start.min(start)..self.caret.end);
            }
        }
    }
    pub(crate) fn guide(&mut self, ui: &mut Ui, kit: &Kit, session: &SheetsSession) {
        let l = kit.language;
        let head = &self.text[..self.caret.end];
        let call = context::call(head, l);
        let sep = l.pick(";", ",");
        let mut next = false;
        let mut absolute = false;
        ui.add_space(7.);
        if let Some((e, n)) = call {
            let args = help::arguments(e, l);
            let current = args
                .get(n)
                .or_else(|| args.last())
                .map(String::as_str)
                .unwrap_or("");
            let name = help::name(e, l);
            let title = match current.trim_matches(['[', ']']) {
                "" => format!("{name}()"),
                "..." => format!("{name}  ·  {} {}", l.pick("аргумент", "argument"), n + 1),
                label => format!("{name}  ·  {label}"),
            };
            ui.label(RichText::new(title).strong().color(kit.colors.accent))
                .on_hover_ui(|ui| {
                    ui.strong(help::signature(e, l));
                    ui.label(help::about(e, l));
                    if let Some(s) = help::example(e, l) {
                        ui.monospace(s);
                    }
                });
            if !args.is_empty()
                && !formula::expects_reference(head)
                && (n + 1 < args.len() || args.last().is_some_and(|v| v == "..."))
            {
                next = ui
                    .small_button(l.pick("; Следующий", ", Next"))
                    .on_hover_text(
                        l.pick("Перейти к следующему аргументу", "Start the next argument"),
                    )
                    .clicked();
            }
        } else {
            ui.strong(l.pick("Формула", "Formula"));
        }
        let refs = self.references(session.selection().sheet, session.model());
        if !refs.is_empty() {
            for (i, r) in refs.iter().enumerate().take(4) {
                if ui.available_width() < 145. {
                    break;
                }
                let color = kit.colors.kinds[i % kit.colors.kinds.len()];
                ui.colored_label(color, r.to_string());
            }
        }
        if context::cycle(&self.text, head.chars().count()).is_some() {
            absolute = ui
                .small_button("$  F4")
                .on_hover_text(l.pick("Закрепить строку или столбец", "Lock a row or column"))
                .clicked();
        }
        let hint = if self.accepts_reference() && self.pointed.is_none() {
            if call.is_some_and(|(e, _)| e.syntax.ends_with("()")) {
                l.pick("Enter — записать", "Enter to save")
            } else {
                l.pick(
                    "Щёлкните ячейку или протяните мышью по диапазону",
                    "Click a cell or drag across a range",
                )
            }
        } else if self.pointed.is_some() {
            l.pick(
                "Enter — записать  ·  Esc — отменить",
                "Enter to save  ·  Esc to cancel",
            )
        } else if let Some((e, _)) = call {
            help::about(e, l)
        } else {
            l.pick(
                "↑ ↓ — выбор функции  ·  Tab — вставить",
                "↑ ↓ to choose a function  ·  Tab to insert",
            )
        };
        if ui.available_width() > 34. {
            ui.add(egui::Label::new(RichText::new(hint).weak()).truncate())
                .on_hover_text(hint);
        }
        if next {
            let rest = &self.text[self.caret.end..];
            if let Some(after) = rest.trim_start().strip_prefix(sep) {
                let at = self.text.len() - after.trim_start().len();
                self.pointed = None;
                self.caret = at..at;
                self.cursor = Some(self.text[..at].chars().count());
                self.wants_focus = true;
            } else {
                self.replace(self.caret.clone(), sep);
            }
        }
        if absolute {
            self.toggle_absolute();
        }
    }
}

pub(super) fn keyboard(ui: &Ui, edit: &mut Edit) {
    if edit.formula() && ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::F4)) {
        edit.toggle_absolute();
    }
}
