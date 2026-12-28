//! Кнопки надписи, фигур и схем для листа и документа.

use egui::{Popup, Ui};
use ro_i18n::Language;
use ro_sheets::figures::DiagramKind;
use ro_shell::actions::{self, FigureAction};
use ro_shell::{Action, Command};
use ro_view_kit::{Icon, icon_button, illustrated, shape_gallery};

use super::Tools;
use crate::inspector::diagram::kind_icon;

/// Подменю видов схемы.
pub(super) fn diagrams(ui: &mut Ui, language: Language) -> Option<FigureAction> {
    let title = language.pick("Схема SmartArt", "SmartArt diagram");
    let shown = ui.menu_button(title, |ui| {
        let kinds = DiagramKind::ALL.into_iter();
        kinds.fold(None, |wanted, kind| {
            let button = illustrated(kind_icon(kind), kind.title().get(language));
            let is_picked = ui.add(button).clicked();
            is_picked.then_some(FigureAction::Diagram(kind)).or(wanted)
        })
    });
    shown.inner.flatten()
}

impl Tools<'_> {
    pub(super) fn figures(&mut self, ui: &mut Ui) {
        let language = self.language;
        let textbox = Command::Edit(Action::Figure(FigureAction::TextBox));
        if self.ribbon {
            self.tile(ui, Icon::Text, textbox, "Надпись", "Text Box");
        } else {
            self.button(ui, Icon::Text, textbox);
        }
        let title = language.pick("Вставить фигуру", "Insert a shape");
        let sample = Action::Figure(FigureAction::Shape("rect"));
        let enabled = actions::is_available(self.document, &sample);
        let button = if self.ribbon {
            super::ribbon::controls::tile(
                ui,
                Icon::Shapes,
                self.language.pick("Фигуры ▾", "Shapes ▾"),
                enabled,
            )
        } else {
            icon_button(ui, Icon::Shapes, title, enabled)
        };
        let mut wanted = None;
        Popup::menu(&button).show(|ui| {
            egui::ScrollArea::vertical()
                .max_height(360.0)
                .min_scrolled_height(360.0)
                .show(ui, |ui| {
                    let arrow = illustrated(Icon::Arrow, language.pick("Стрелка", "Arrow"));
                    if ui.add(arrow).clicked() {
                        wanted = Some(FigureAction::Arrow);
                    }
                    wanted = diagrams(ui, language).or(wanted.take());
                    if let Some(name) = shape_gallery(ui, language, None, true) {
                        wanted = Some(FigureAction::Shape(name));
                    }
                    if wanted.is_some() {
                        ui.close();
                    }
                });
        });
        if let Some(action) = wanted {
            self.output
                .push(Command::Edit(Action::Figure(action)).into());
        }
    }
}
