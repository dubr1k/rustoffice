//! Виды презентации и панели текущего слайда в строке состояния.

use egui::{Popup, Ui};
use ro_documents::OpenDocument;
use ro_i18n::Language;
use ro_shell::{Command, Panel, Tab};
use ro_view_kit::{Icon, icon_button, illustrated, toggle_button};

use crate::{app::App, request::Request, views::View};

pub(super) fn show(
    ui: &mut Ui,
    tab: &Tab,
    view: Option<&View>,
    language: Language,
    output: &mut Vec<Request>,
) {
    let (OpenDocument::Slides(opened), Some(View::Slides(slides))) = (&tab.document, view) else {
        return;
    };
    let sorting = slides.is_sorting();
    let slide = opened.session.selection().slide;
    let master = slide.is_page();
    let current = opened.session.model().slide(slide).ok();
    let panels = !sorting && !master && current.is_some();
    let notes =
        tab.document.read_only().is_none() || current.is_some_and(|s| !s.notes.trim().is_empty());
    let mut choices = Vec::with_capacity(6);
    if panels {
        if notes {
            choices.push((
                Icon::Footer,
                language.pick("Заметки к слайду", "Slide notes"),
                Some(slides.shows_notes),
                Some(Request::ToggleSlideNotes),
            ));
        }
        choices.push((
            Icon::Note,
            language.pick("Примечания к слайду", "Slide comments"),
            Some(slides.shows_comments),
            Some(Request::ToggleSlideComments),
        ));
    }
    let normal = match (sorting, master) {
        (true, _) => Some(Command::SortSlides.into()),
        (_, true) => Some(Command::EditMaster.into()),
        _ => None,
    };
    choices.push((
        Icon::Outline,
        language.pick("Обычный режим", "Normal"),
        Some(normal.is_none()),
        normal,
    ));
    choices.push((
        Icon::Sorter,
        language.pick("Сортировщик слайдов", "Slide sorter"),
        Some(sorting),
        (!sorting).then(|| Command::SortSlides.into()),
    ));
    choices.push((
        Icon::Preview,
        language.pick("Режим чтения", "Reading view"),
        None,
        Some(Request::ReadSlides),
    ));
    choices.push((
        Icon::Slide,
        language.pick(
            "Слайд-шоу с текущего слайда",
            "Slide show from current slide",
        ),
        None,
        Some(Command::StartShowHere.into()),
    ));

    let width = choices.len() as f32 * (28. + ui.spacing().item_spacing.x);
    if ui.available_width() < width {
        let label = language.pick("Вид презентации", "Presentation view");
        let button = icon_button(ui, Icon::Slide, label, true);
        Popup::menu(&button).show(|ui| {
            for (icon, name, selected, request) in choices {
                if ui
                    .add(illustrated(icon, name).selected(selected.unwrap_or(false)))
                    .clicked()
                {
                    output.extend(request);
                    ui.close();
                }
            }
        });
        return;
    }
    // В строке состояния элементы добавляются справа налево.
    for (icon, name, selected, request) in choices.into_iter().rev() {
        let button = match selected {
            Some(on) => toggle_button(ui, icon, name, on),
            None => icon_button(ui, icon, name, true),
        };
        if button.clicked() {
            output.extend(request);
        }
    }
}

impl App {
    pub(crate) fn toggle_slide_notes(&mut self) {
        if let Some(id) = self.window.active_id()
            && let Some(View::Slides(slides)) = self.views.get_mut(&id)
        {
            slides.toggle_notes();
            self.wants_focus = true;
        }
    }

    pub(crate) fn toggle_slide_comments(&mut self) {
        if let Some(id) = self.window.active_id()
            && let Some(View::Slides(slides)) = self.views.get_mut(&id)
        {
            let visible = self.window.panels.shows(Panel::Inspector);
            if visible && slides.shows_comments {
                if slides.inspector_before_comments.take() != Some(true) {
                    self.window.panels.toggle(Panel::Inspector);
                }
                self.wants_focus = true;
            } else {
                slides.inspector_before_comments = Some(visible);
                self.window.panels.show_inspector();
            }
        }
    }
}
