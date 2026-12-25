//! Выбор страниц после чтения файлов. Вставка начнётся только после подтверждения.

use std::sync::Arc;

use egui::{Button, Id, Key, Label, Modal, Modifiers, RichText, ScrollArea, Ui};
use ro_export::PageChoice;
use ro_i18n::{Language, Localize, tr};
use ro_pdf::Import;
use ro_shell::Target;

use crate::dialogs::Answer;

type Selected = Vec<(Arc<Import>, Vec<usize>)>;

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Source {
    name: String,
    source: Arc<Import>,
    all: bool,
    range: String,
}

impl Source {
    pub(crate) fn new(name: String, source: Import) -> Self {
        Self {
            name,
            source: Arc::new(source),
            all: true,
            range: String::new(),
        }
    }

    fn numbers(&self, l: Language) -> Result<Vec<usize>, String> {
        let count = self.source.pages.len();
        let indices = if self.all {
            (0..count).collect()
        } else {
            if self.range.len() > 4096 {
                return Err(l
                    .pick(
                        "Слишком длинный список страниц.",
                        "The page list is too long.",
                    )
                    .into());
            }
            // Один диапазон раскрываем как при экспорте. Разбираем их отдельно:
            // порядок 4,1-2 значим, а повторы нельзя молча объединить.
            let mut selected = Vec::new();
            for part in self.range.split([',', ';']) {
                if !part.chars().any(|c| c.is_ascii_digit()) {
                    return Err(l
                        .pick(
                            "Укажите номера, например 1–3, 5.",
                            "Enter pages, for example 1–3, 5.",
                        )
                        .into());
                }
                let pages = part
                    .parse::<PageChoice>()
                    .and_then(|choice| choice.of(count))
                    .map_err(|error| error.localize(l))?;
                if selected.len() + pages.len() > count {
                    return Err(ro_pdf::EditError::InvalidImport.localize(l));
                }
                selected.extend(pages);
            }
            selected
        };
        self.source
            .check_pages(&indices)
            .map_err(|error| error.localize(l))?;
        Ok(indices)
    }

    fn fields(&mut self, ui: &mut Ui, l: Language) {
        let count = self.source.pages.len();
        ui.add(Label::new(RichText::new(&self.name).strong()).wrap());
        let mut focus = false;
        ui.horizontal_wrapped(|ui| {
            let all = tr!(l, "Все страницы ({count})", "All pages ({count})");
            ui.selectable_value(&mut self.all, true, all);
            let range = l.pick("Указать номера", "Choose pages");
            focus = ui.selectable_value(&mut self.all, false, range).clicked();
        });
        if !self.all {
            let title = tr!(l, "Страницы из «{}»", "Pages from “{}”", self.name);
            let input = ro_view_kit::singleline(&mut self.range)
                .desired_width(f32::INFINITY)
                .hint_text("1-3, 5");
            let field = ui.add(input).accessible_name(title);
            if focus {
                field.request_focus();
            }
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Selection {
    pub(super) target: Target,
    pub(super) at: usize,
    destination: String,
    sources: Vec<Source>,
}

impl Selection {
    pub(super) fn new(
        target: Target,
        at: usize,
        destination: String,
        sources: Vec<Source>,
    ) -> Self {
        Self {
            target,
            at,
            destination,
            sources,
        }
    }

    pub(super) fn selected(&self, l: Language) -> Result<Selected, String> {
        self.sources
            .iter()
            .map(|source| {
                let numbers = source
                    .numbers(l)
                    .map_err(|reason| tr!(l, "«{}» — {reason}", "“{}” — {reason}", source.name))?;
                Ok((Arc::clone(&source.source), numbers))
            })
            .collect()
    }

    pub(crate) fn show(&mut self, ui: &mut Ui, l: Language) -> Option<Answer> {
        let mut answer = None;
        let frame = egui::Frame::popup(ui.style()).inner_margin(18.0);
        let modal = Modal::new(Id::unique(("insert pdf pages", self.target))).frame(frame);
        let shown = modal.show(ui.ctx(), |ui| {
            ui.set_width((ui.ctx().content_rect().width() - 64.0).clamp(200.0, 430.0));
            let title = l.pick("Вставка страниц PDF", "Insert PDF pages");
            ui.label(RichText::new(title).size(17.0).strong());
            let (name, at) = (&self.destination, self.at);
            let destination = tr!(
                l,
                "В «{name}» после страницы {at}",
                "Into “{name}” after page {at}"
            );
            ui.add(Label::new(destination).wrap());
            ui.weak(l.pick(
                "Укажите номера без повторов, например 1-3, 5. Порядок сохранится.",
                "List pages without repeats, for example 1-3, 5. The order is preserved.",
            ));
            let height = ui.ctx().content_rect().height() * 0.45;
            ScrollArea::vertical().max_height(height).show(ui, |ui| {
                for (index, source) in self.sources.iter_mut().enumerate() {
                    ui.separator();
                    ui.push_id(index, |ui| source.fields(ui, l));
                }
            });
            ui.separator();
            let valid = match self.selected(l) {
                Ok(selected) => {
                    let count: usize = selected.iter().map(|(_, pages)| pages.len()).sum();
                    ui.label(tr!(
                        l,
                        "Страниц для вставки — {count}",
                        "Pages to insert — {count}"
                    ));
                    count > 0
                }
                Err(reason) => {
                    ui.add(
                        Label::new(RichText::new(reason).color(ui.visuals().error_fg_color)).wrap(),
                    );
                    false
                }
            };
            ui.horizontal_wrapped(|ui| {
                let button = Button::new(l.pick("Вставить выбранные", "Insert selected pages"));
                if ui.add_enabled(valid, button).clicked() {
                    answer = Some(Answer::Open);
                }
                if ui.button(l.pick("Отмена", "Cancel")).clicked() {
                    answer = Some(Answer::Cancel);
                }
            });
        });
        let escape = ui.input_mut(|input| input.consume_key(Modifiers::NONE, Key::Escape));
        if escape || shown.should_close() {
            return Some(Answer::Cancel);
        }
        answer
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ro_pdf::Page;

    #[test]
    fn page_ranges_preserve_order_and_can_skip_form_pages() {
        let pages = vec![Page::blank(300., 400.); 5];
        let mut source = Source::new(
            "source.pdf".into(),
            Import {
                pages,
                bytes: Arc::from([]),
            },
        );
        let l = Language::English;
        assert_eq!(source.numbers(l).unwrap(), [0, 1, 2, 3, 4]);
        Arc::get_mut(&mut source.source).unwrap().pages[3].has_form_data = true;
        assert!(source.numbers(l).unwrap_err().contains("page 4"));
        source.all = false;
        for (text, expected) in [("1-3, 5", [0, 1, 2, 4]), ("5, 1–3", [4, 0, 1, 2])] {
            source.range = text.into();
            assert_eq!(source.numbers(l).unwrap(), expected);
        }
        for wrong in ["", "0", "6", "1-3,2", "3-1", "1,,3", "1-5", "-"] {
            source.range = wrong.into();
            assert!(source.numbers(l).is_err(), "{wrong}");
        }
    }
}
