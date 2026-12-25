//! Гиперссылка активной ячейки.

use egui::{Label, RichText, Ui};
use ro_calc::CellKey;
use ro_i18n::Localize;
use ro_session::{DocumentId, Revision};
use ro_sheets::{LinkTarget, Selection, SheetsSession};
use ro_shell::actions::CellAction;
use ro_shell::{Action, Jump};
use ro_view_kit::{Icon, Kit, illustrated};

use crate::inspector::heading;
use crate::request::Request;

type Key = (DocumentId, Revision, Selection);

#[derive(Default)]
pub struct Panel {
    key: Option<Key>,
    known: (String, String),
    address: String,
    tip: String,
    /// Команда просит поставить курсор в поле.
    pub wants_focus: bool,
}

pub fn show(
    ui: &mut Ui,
    kit: &Kit,
    session: &SheetsSession,
    panel: &mut Panel,
    output: &mut Vec<Request>,
) {
    let language = kit.language;
    let (book, selection) = (session.model(), session.selection());
    let link = book.link_at(selection.key());
    let key = (session.id(), session.revision(), *selection);
    if panel.key != Some(key) {
        panel.known = link
            .map(|link| (link.target.to_string(), link.tip.clone()))
            .unwrap_or_default();
        (panel.address, panel.tip) = panel.known.clone();
        panel.key = Some(key);
    }
    heading(ui, language.pick("Ссылка", "Link"));
    let field = |ui: &mut Ui, text: &mut String, hint: &str, name: &str| {
        let field = ro_view_kit::singleline(text)
            .hint_text(hint)
            .desired_width(f32::INFINITY);
        let field = ui.add(field);
        field.widget_info(|| egui::WidgetInfo::labeled(egui::Role::TextInput, true, name));
        field
    };
    let hint = language.pick("https:// или #Лист1!A1", "https:// or #Sheet1!A1");
    let name = language.pick("Адрес ссылки", "Link address");
    let address = field(ui, &mut panel.address, hint, name);
    if std::mem::take(&mut panel.wants_focus) {
        address.request_focus();
        address.scroll_to_me(None);
    }
    let name = language.pick("Подсказка", "Tip");
    let tip = field(ui, &mut panel.tip, name, name);
    let is_changed = (panel.address.trim(), panel.tip.trim())
        != (panel.known.0.as_str(), panel.known.1.as_str());
    let checked = book.link_target(&panel.address, selection.sheet);
    if let Err(error) = &checked
        && is_changed
        && !panel.address.trim().is_empty()
    {
        let text = RichText::new(error.localize(language)).color(kit.colors.warning);
        ui.add(Label::new(text).wrap());
    }
    let is_ready = is_changed && checked.is_ok();
    let entered = (address.lost_focus() || tip.lost_focus())
        && ui.input(|input| input.key_pressed(egui::Key::Enter));
    ui.horizontal_wrapped(|ui| {
        let apply = illustrated(Icon::Link, language.pick("Применить", "Apply"));
        if ui.add_enabled(is_ready, apply).clicked() || (is_ready && entered) {
            let action = CellAction::Link {
                target: panel.address.trim().to_owned(),
                tip: panel.tip.trim().to_owned(),
            };
            output.push(Request::Commit(action.into()));
        }
        let remove = illustrated(Icon::Close, language.pick("Убрать ссылку", "Remove link"));
        if ui.add_enabled(link.is_some(), remove).clicked() {
            output.push(Request::Commit(Action::Link(None)));
        }
        let request = link.and_then(|link| match &link.target {
            LinkTarget::Address(address) => Some(Request::OpenLink(address.clone())),
            LinkTarget::Place(place) => {
                let (sheet, range) = book.link_cells(place, selection.sheet)?;
                let key = CellKey::new(sheet, range.start);
                Some(Request::Jump(Jump::Cell(key)))
            }
            LinkTarget::Foreign(_) => None,
        });
        if let Some(request) = request
            && ui
                .add(illustrated(
                    Icon::ArrowUpRight,
                    language.pick("Перейти", "Follow"),
                ))
                .clicked()
        {
            output.push(request);
        }
    });
}
