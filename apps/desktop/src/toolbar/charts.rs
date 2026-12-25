//! Кнопка вставки диаграммы со списком видов.

use egui::{Popup, Ui};
use ro_sheets::charts::ChartKind;
use ro_shell::actions::{self, ChartAction};
use ro_shell::{Action, Command};
use ro_view_kit::{Icon, icon_button, illustrated};

use super::Tools;
use crate::inspector::{chart::kind_icon, kind_title};

impl Tools<'_> {
    pub(super) fn charts(&mut self, ui: &mut Ui) {
        let language = self.language;
        let title = language.pick("Вставить диаграмму", "Insert a chart");
        let action = |kind| Action::Chart(ChartAction::Add(kind));
        let enabled = actions::is_available(self.document, &action(ChartKind::Column));
        let button = if self.ribbon {
            super::ribbon::controls::tile(
                ui,
                Icon::Chart,
                self.language.pick("Диаграмма ▾", "Chart ▾"),
                enabled,
            )
        } else {
            icon_button(ui, Icon::Chart, title, enabled)
        };
        Popup::menu(&button).show(|ui| {
            for kind in ChartKind::ALL {
                let button = illustrated(kind_icon(kind), kind_title(kind, language));
                if ui.add(button).clicked() {
                    self.output.push(Command::Edit(action(kind)).into());
                    ui.close();
                }
            }
        });
    }
}
