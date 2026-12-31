//! Строка состояния: выделение, сохранность, фоновая работа и масштаб.

pub(crate) mod measure;
mod ocr;
mod page;
pub(crate) mod slides;
mod zoom;

use egui::{Align, Layout, RichText, Spinner, Ui};
use ro_i18n::{Language, tr};
use ro_shell::{Command, Panel, Tab, summary};
use ro_view_kit::{Icon, Kit, icon_button};

use crate::jobs::Jobs;
use crate::request::Request;
use crate::views::View;

/// Ступени масштаба. Кнопки и клавиши переходят к соседней.
pub const ZOOMS: [f32; 15] = [
    0.25, 0.33, 0.5, 0.67, 0.75, 0.9, 1.0, 1.1, 1.25, 1.5, 1.75, 2.0, 2.5, 3.0, 4.0,
];

pub fn zoom_step(current: f32, is_closer: bool) -> f32 {
    let near = |step: &&f32| (**step - current).abs() > 0.005;
    let next = match is_closer {
        true => ZOOMS.iter().filter(near).find(|step| **step > current),
        false => ZOOMS
            .iter()
            .rev()
            .filter(near)
            .find(|step| **step < current),
    };
    next.copied().unwrap_or(current)
}

/// Что внешний агент видит в этой вкладке.
#[derive(Clone, Copy, Default)]
pub struct Sharing {
    pub is_open: bool,
    pub has_offer: bool,
    /// Панель, где решают о предложении, уже на экране.
    pub is_panel_shown: bool,
}

/// Признаки того, что происходит с вкладкой.
#[derive(Clone, Default)]
pub struct Signs {
    pub sharing: Sharing,
    /// Действия записываются в макрос.
    pub is_recording: bool,
    /// Чем занята совместная работа.
    pub coediting: Option<crate::coediting::Sign>,
}

pub fn show(
    ui: &mut Ui,
    (kit, counters): (&Kit, &mut crate::word_count::Counters),
    tab: Option<&Tab>,
    view: Option<&View>,
    jobs: &Jobs,
    signs: Signs,
    output: &mut Vec<Request>,
) {
    let language = kit.language;
    ui.horizontal(|ui| {
        ui.set_height(28.);
        let width = ui.available_width();
        let small = width < 790.;
        let reserve = zoom::reserve(width, view);
        if let (Some(ro_documents::OpenDocument::Writer(opened)), Some(View::Writer(writer))) =
            (tab.map(|t| &t.document), view)
        {
            counters.show(
                ui,
                language,
                &opened.session,
                writer,
                width - reserve,
                output,
            );
        }
        egui::ScrollArea::horizontal()
            .id_salt("activity")
            .max_width((ui.available_width() - reserve).max(1.))
            .auto_shrink([false, true])
            .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
            .show(ui, |ui| {
                status_items(ui, kit, (tab, view), jobs, signs, output, small);
            });

        let Some(tab) = tab else { return };
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            zoom::show(ui, tab, view, language, width, output);
            if !small {
                ui.label(
                    crate::bar::source_language(tab)
                        .unwrap_or_else(|| tab.document.kind().name().get(language)),
                );
            }
        });
    });
}

fn status_items(
    ui: &mut Ui,
    kit: &Kit,
    (tab, view): (Option<&Tab>, Option<&View>),
    jobs: &Jobs,
    signs: Signs,
    output: &mut Vec<Request>,
    small: bool,
) {
    let language = kit.language;
    if let Some(tab) = tab {
        if !matches!(
            (&tab.document, view),
            (ro_documents::OpenDocument::Writer(_), Some(View::Writer(_)))
        ) {
            let summary = text(tab, view, language);
            if let ro_documents::OpenDocument::Pdf(opened) = &tab.document {
                page::show(ui, language, &opened.session, &summary, small, output);
            } else if small {
                ui.add_sized([115., 26.], egui::Label::new(&summary).truncate())
                    .on_hover_text(&summary);
            } else {
                ui.label(summary);
            }
        }
        let (state, color) = match (&tab.source, tab.document.is_dirty()) {
            (_, true) => (
                language.pick("Есть несохранённые правки", "Unsaved changes"),
                kit.colors.warning,
            ),
            (None, false) if tab.imported().is_some() => (
                language.pick(
                    "Прочитан из другого формата, не сохранён",
                    "Read from another format, not saved",
                ),
                kit.colors.weak,
            ),
            (None, false) => (
                language.pick("Не сохранён в файл", "Not saved to a file"),
                kit.colors.weak,
            ),
            (Some(_), false) => (language.pick("Сохранено", "Saved"), kit.colors.weak),
        };
        ui.separator();
        let short = if small && tab.document.is_dirty() {
            language.pick("Изменено", "Modified")
        } else {
            state
        };
        ui.colored_label(color, short).on_hover_text(state);
    }
    if let Some(ro_documents::OpenDocument::Writer(opened)) = tab.map(|tab| &tab.document)
        && opened.session.model().tracks_changes
    {
        ui.separator();
        let title = language.pick("Запись исправлений", "Track changes");
        let tip = language.pick("Остановить запись", "Stop tracking");
        if ui
            .selectable_label(true, title)
            .on_hover_text(tip)
            .clicked()
        {
            output.push(ro_shell::Action::ToggleTracking.into());
        }
    }
    if signs.is_recording {
        ui.separator();
        let title = language.pick("Идёт запись макроса", "Recording a macro");
        let tip = language.pick("Закончить запись", "Stop recording");
        let label = RichText::new(title).color(kit.colors.warning);
        let shown = ui.selectable_label(true, label).on_hover_text(tip);
        if shown.clicked() {
            output.push(Command::RecordMacro.into());
        }
    }
    if let Some(sign) = &signs.coediting {
        ui.separator();
        let label = match sign.is_urgent {
            true => RichText::new(&sign.text).color(kit.colors.warning),
            false => RichText::new(&sign.text),
        };
        let tip = language.pick("Открыть совместную работу", "Open co-editing");
        if ui.button(label).on_hover_text(tip).clicked() {
            output.push(Command::Coedit.into());
        }
    }
    signs.sharing.show(ui, kit, output);
    for (index, job) in jobs.running().iter().enumerate() {
        let Some(cancel) = &job.cancel else { continue };
        ui.separator();
        ui.add(Spinner::new().size(14.0));
        ui.label(job.title.get(language));
        let is_stopping = cancel.is_cancelled();
        let stop = language.pick("Остановить", "Stop");
        if icon_button(ui, Icon::Stop, stop, !is_stopping).clicked() {
            output.push(Request::Stop(index));
        }
    }
}

impl Sharing {
    fn show(self, ui: &mut Ui, kit: &Kit, output: &mut Vec<Request>) {
        if !self.is_open {
            return;
        }
        let language = kit.language;
        ui.separator();
        let text = match self.has_offer {
            true => {
                RichText::new(language.pick("Агент предлагает правки", "An agent suggests changes"))
                    .color(kit.colors.warning)
            }
            false => RichText::new(language.pick("Открыта агенту", "Open to agents")),
        };
        let tip = language.pick("Открыть панель помощника", "Open the assistant panel");
        if ui.button(text).on_hover_text(tip).clicked() && !self.is_panel_shown {
            output.push(Command::Toggle(Panel::Assistant).into());
        }
    }
}

fn text(tab: &Tab, view: Option<&View>, language: Language) -> String {
    if let (Some(View::Sheets(grid)), ro_documents::OpenDocument::Sheets(opened)) =
        (view, &tab.document)
    {
        return ro_shell::sheet_summary(
            &opened.session,
            grid.additional_ranges(&opened.session),
            language,
        );
    }
    // PDF листают без выделения: показывается видимая страница.
    let (Some(view), ro_documents::OpenDocument::Pdf(opened)) =
        (view.and_then(View::pdf), &tab.document)
    else {
        return summary(&tab.document, language);
    };
    let count = opened.session.model().pages.len();
    let page = view.current_page().min(count);
    let mut text = tr!(
        language,
        "Страница {page} из {count}",
        "Page {page} of {count}"
    );
    if let Some(left) = ro_pdf_view::unfilled(&opened.session, language) {
        text += " · ";
        text += &left;
    }
    text
}

#[cfg(test)]
mod tests {
    use super::zoom_step;

    #[test]
    fn zoom_moves_between_steps() {
        assert_eq!(zoom_step(1.0, true), 1.1);
        assert_eq!(zoom_step(1.0, false), 0.9);
        assert_eq!(zoom_step(1.02, false), 1.0);
        assert_eq!(zoom_step(4.0, true), 4.0);
        assert_eq!(zoom_step(0.25, false), 0.25);
    }
}
