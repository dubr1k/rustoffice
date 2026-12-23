//! Перекрёстная ссылка: место документа и то, что она показывает.

use egui::{Button, ComboBox, RichText, ScrollArea, Ui};
use ro_i18n::Language;
use ro_session::{DocumentId, Revision};
use ro_shell::{Action, Command};
use ro_view_kit::Kit;
use ro_writer::{
    FieldEdit, PlaceKind, ReferencePlace, ReferenceTarget, ReferenceView, WriterSession,
};

use crate::inspector::heading;
use crate::request::Request;

/// Столько мест видно сразу, остальные находит поиск.
const SHOWN: usize = 200;

#[derive(Default)]
pub struct Editor {
    /// Команда открыла панель в этом документе.
    open: Option<DocumentId>,
    is_wanted: bool,
    key: Option<(DocumentId, Revision)>,
    places: Vec<ReferencePlace>,
    search: String,
    target: Option<ReferenceTarget>,
    view: ReferenceView,
}

impl Editor {
    pub fn open(&mut self) {
        self.is_wanted = true;
    }

    pub fn show(
        &mut self,
        ui: &mut Ui,
        kit: &Kit,
        session: &WriterSession,
        output: &mut Vec<Request>,
    ) {
        let (language, document) = (kit.language, session.model());
        let was_wanted = std::mem::take(&mut self.is_wanted);
        if was_wanted {
            self.open = Some(session.id());
        }
        if self.open != Some(session.id()) || document.open_band().is_some() {
            return;
        }
        let key = (session.id(), session.revision());
        if self.key != Some(key) {
            self.places = document.reference_places();
            self.key = Some(key);
        }
        heading(ui, language.pick("Перекрёстная ссылка", "Cross-reference"));
        let search = ro_view_kit::singleline(&mut self.search)
            .hint_text(language.pick("Найти место", "Find a place"))
            .desired_width(f32::INFINITY);
        let search = ui.add(search);
        search.widget_info(|| {
            let name = language.pick("Поиск места для ссылки", "Search for a place to refer to");
            egui::WidgetInfo::labeled(egui::Role::TextInput, true, name)
        });
        if was_wanted {
            search.request_focus();
            search.scroll_to_me(None);
        }
        let kind = self.list(ui, kit);
        self.view(ui, language, kind);
        ui.horizontal(|ui| {
            let is_ready = kind.is_some_and(|kind| kind.allows(self.view));
            let insert = Button::new(language.pick("Вставить", "Insert"));
            let clicked = ui.add_enabled(is_ready, insert).clicked();
            if let Some(target) = self.target.clone().filter(|_| clicked) {
                let edit = FieldEdit::Reference(target, self.view);
                output.push(Command::Edit(Action::Fields(edit)).into());
            }
            if ui.button(language.pick("Закрыть", "Close")).clicked() {
                self.open = None;
            }
        });
    }

    /// Список мест. Возвращает вид выбранного.
    fn list(&mut self, ui: &mut Ui, kit: &Kit) -> Option<PlaceKind> {
        let language = kit.language;
        let wanted = self.search.trim().to_lowercase();
        let found = self
            .places
            .iter()
            .filter(|place| place.text.to_lowercase().contains(&wanted))
            .take(SHOWN);
        let mut is_empty = true;
        ScrollArea::vertical()
            .id_salt("reference places")
            .max_height(180.0)
            .show(ui, |ui| {
                for place in found {
                    is_empty = false;
                    let is_on = self.target.as_ref() == Some(&place.target);
                    let line = ui.selectable_label(is_on, &place.text);
                    if line.on_hover_text(name(place.kind, language)).clicked() {
                        self.target = Some(place.target.clone());
                    }
                }
            });
        if is_empty {
            let text = language.pick(
                "Нет заголовков, подписей, пунктов и закладок.",
                "No headings, captions, items or bookmarks.",
            );
            ui.label(RichText::new(text).color(kit.colors.weak));
        }
        let mut places = self.places.iter();
        let chosen = places.find(|place| Some(&place.target) == self.target.as_ref());
        chosen.map(|place| place.kind)
    }

    fn view(&mut self, ui: &mut Ui, language: Language, kind: Option<PlaceKind>) {
        let Some(kind) = kind else { return };
        if !kind.allows(self.view) {
            self.view = ReferenceView::Text;
        }
        ComboBox::from_id_salt("reference view")
            .selected_text(self.view.title().get(language))
            .show_ui(ui, |ui| {
                for view in ReferenceView::ALL {
                    if kind.allows(view) {
                        ui.selectable_value(&mut self.view, view, view.title().get(language));
                    }
                }
            });
    }
}

fn name(kind: PlaceKind, language: Language) -> &'static str {
    match kind {
        PlaceKind::Heading => language.pick("Заголовок", "Heading"),
        PlaceKind::Caption => language.pick("Подпись", "Caption"),
        PlaceKind::Item => language.pick("Пункт списка", "List item"),
        PlaceKind::Bookmark => language.pick("Закладка", "Bookmark"),
    }
}
