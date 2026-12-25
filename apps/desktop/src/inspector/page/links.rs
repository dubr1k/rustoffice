//! Список переходов и правка ссылок без запуска действий из PDF.

use egui::{DragValue, RichText, Ui};
use ro_i18n::{Language, tr};
use ro_pdf::{Document, Link, LinkAddress, LinkEdit, LinkTarget, Page, PdfSession, Rect};
use ro_session::{DocumentId, Revision};
use ro_shell::Action;
use ro_view_kit::{Icon, Kit, illustrated};

use super::heading;
use crate::inspector::grid;
use crate::request::Request;

#[derive(Default)]
pub(super) struct Links {
    shown: Option<(DocumentId, Revision, usize, Option<Rect>)>,
    draft: Option<Draft>,
}

impl Links {
    pub(super) fn show(
        &mut self,
        ui: &mut Ui,
        kit: &Kit,
        session: &PdfSession,
        output: &mut Vec<Request>,
    ) {
        let model = session.model();
        let selection = session.selection();
        let Some(page) = model.pages.get(selection.page) else {
            return;
        };
        let l = kit.language;
        let editable = model.read_only.is_none();
        let key = (
            session.id(),
            session.revision(),
            selection.page,
            selection.region,
        );
        if self.shown != Some(key) {
            self.shown = Some(key);
            self.draft = page
                .links
                .iter()
                .rposition(|link| Some(link.rect) == selection.region)
                .map(|index| Draft::existing(model, page, index));
        }
        if editable {
            if let Some(rect) = selection.region
                && self.draft.is_none()
                && ui
                    .add(illustrated(
                        Icon::Link,
                        l.pick("Добавить ссылку…", "Add link…"),
                    ))
                    .clicked()
            {
                self.draft = Some(Draft::new(rect));
            }
            if let Some(draft) = &mut self.draft
                && draft.show(ui, l, model.pages.len(), output)
            {
                self.draft = None;
            }
        }
        if page.links.is_empty() {
            return;
        }
        heading(ui, l.pick("Ссылки на странице", "Links on this page"));
        for (index, link) in page.links.iter().enumerate() {
            ui.push_id(("pdf link", index), |ui| {
                follow(ui, kit, model, page, link, output);
                if editable {
                    let number = index + 1;
                    let name = tr!(l, "Изменить ссылку {number}", "Edit link {number}");
                    if ui.small_button(name).clicked() {
                        self.draft = Some(Draft::existing(model, page, index));
                        self.shown = Some((key.0, key.1, key.2, Some(link.rect)));
                        output.push(Action::PickPdfLink(index).into());
                    }
                }
            });
        }
    }
}

fn follow(
    ui: &mut Ui,
    kit: &Kit,
    model: &Document,
    page: &Page,
    link: &Link,
    output: &mut Vec<Request>,
) {
    let l = kit.language;
    let Some(target) = &link.target else {
        ui.weak(l.pick("Нет адреса", "Missing destination"));
        return;
    };
    let name = match target {
        LinkTarget::Place(place) => {
            let Some((index, _)) = model.locate(place) else {
                ui.weak(l.pick("Страница удалена", "Page removed"));
                return;
            };
            let number = index + 1;
            tr!(l, "Страница {number}", "Page {number}")
        }
        LinkTarget::Web(address) => address.clone(),
        LinkTarget::Blocked => {
            ui.weak(l.pick("Действие заблокировано", "Blocked action"));
            return;
        }
    };
    let text = page
        .text
        .iter()
        .find(|part| !part.is_blank() && part.rect.intersects(&link.rect));
    let text = text
        .map(|part| part.text.trim())
        .filter(|text| !text.is_empty() && *text != name);
    let name = match text {
        Some(text) => format!("{text} → {name}"),
        None => name,
    };
    let text = RichText::new(&name).color(kit.colors.accent);
    let label = egui::Label::new(text).truncate();
    let response = ui.add(label.sense(egui::Sense::click()));
    response.widget_info(|| egui::WidgetInfo::labeled(egui::accesskit::Role::Link, true, &name));
    let response = response.on_hover_cursor(egui::CursorIcon::PointingHand);
    if response.has_focus() {
        let ring = egui::Stroke::new(1.5, kit.colors.focus);
        ui.painter()
            .rect_stroke(response.rect, 2.0, ring, egui::StrokeKind::Inside);
    }
    if response.clicked() {
        output.push(Request::GoTo(target.clone()));
    }
}

struct Draft {
    index: Option<usize>,
    original: Rect,
    rect: Rect,
    previous: Option<LinkAddress>,
    web: bool,
    url: String,
    page: usize,
}

impl Draft {
    fn new(rect: Rect) -> Self {
        Self {
            index: None,
            original: rect,
            rect,
            previous: None,
            web: true,
            url: String::new(),
            page: 1,
        }
    }

    fn existing(model: &Document, page: &Page, index: usize) -> Self {
        let link = &page.links[index];
        let mut draft = Self::new(link.rect);
        draft.index = Some(index);
        match &link.target {
            Some(LinkTarget::Place(place)) => {
                if let Some((page, _)) = model.locate(place) {
                    draft.web = false;
                    draft.page = page + 1;
                    draft.previous = Some(LinkAddress::Page(page));
                }
            }
            Some(LinkTarget::Web(url)) => {
                draft.url.clone_from(url);
                draft.previous = Some(LinkAddress::Web(url.clone()));
            }
            _ => {}
        }
        draft
    }

    fn show(&mut self, ui: &mut Ui, l: Language, count: usize, output: &mut Vec<Request>) -> bool {
        heading(ui, l.pick("Область ссылки", "Link region"));
        crate::buttons::strip(
            ui,
            &mut self.web,
            [
                (true, Icon::Link, l.pick("Сайт", "Website")),
                (false, Icon::Page, l.pick("Страница", "Page")),
            ],
        );
        let target = if self.web {
            let name = l.pick("Адрес сайта", "Web address");
            let input = ro_view_kit::singleline(&mut self.url)
                .hint_text("https://example.org/")
                .desired_width(f32::INFINITY)
                .char_limit(8192);
            ui.add(input).accessible_name(name);
            LinkAddress::Web(self.url.clone())
        } else {
            ui.horizontal_wrapped(|ui| {
                let name = ui.label(l.pick("Перейти на страницу", "Go to page"));
                ui.add(DragValue::new(&mut self.page).range(1..=count))
                    .labelled_by(name.id);
            });
            LinkAddress::Page(self.page.saturating_sub(1))
        };
        grid(ui, "link area", |ui| {
            for (name, value, min) in [
                (l.pick("Слева, пт", "Left, pt"), &mut self.rect.x, 0.),
                (l.pick("Сверху, пт", "Top, pt"), &mut self.rect.y, 0.),
                (l.pick("Ширина, пт", "Width, pt"), &mut self.rect.width, 2.),
                (
                    l.pick("Высота, пт", "Height, pt"),
                    &mut self.rect.height,
                    2.,
                ),
            ] {
                let label = ui.label(name);
                ui.add(
                    DragValue::new(value)
                        .speed(0.5)
                        .max_decimals(2)
                        .range(min..=14_400.)
                        .clamp_existing_to_range(false),
                )
                .labelled_by(label.id);
                ui.end_row();
            }
        });
        let rect = (self.rect != self.original).then_some(self.rect);
        let to = (self.previous.as_ref() != Some(&target)).then_some(target.clone());
        let enabled = (!self.web || !self.url.trim().is_empty())
            && (self.index.is_none() || rect.is_some() || to.is_some());
        let name = if self.index.is_none() {
            l.pick("Создать ссылку", "Create link")
        } else {
            l.pick("Применить к ссылке", "Apply to link")
        };
        let mut close = false;
        ui.horizontal_wrapped(|ui| {
            if ui
                .add_enabled(enabled, illustrated(Icon::Link, name))
                .clicked()
            {
                let edit = match self.index {
                    Some(index) => LinkEdit::Set { index, rect, to },
                    None => LinkEdit::Add {
                        rect: self.rect,
                        to: target,
                    },
                };
                output.push(Action::PdfLink(edit).into());
            }
            if ui.button(l.pick("Отмена", "Cancel")).clicked() {
                close = true;
            }
        });
        if let Some(index) = self.index
            && ui
                .add(illustrated(
                    Icon::Close,
                    l.pick("Удалить ссылку", "Delete link"),
                ))
                .clicked()
        {
            output.push(Action::PdfLink(LinkEdit::Remove(index)).into());
        }
        close
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ro_pdf::{PageSource, Selection};
    use ro_shell::Command;
    use ro_stage::{Stage, click};

    #[test]
    fn selected_region_becomes_a_page_link_without_navigation() {
        let rect = Rect::new(10., 20., 60., 15.);
        let mut session = PdfSession::new(Document {
            pages: vec![Page {
                source: PageSource::File(0),
                ..Page::blank(300., 400.)
            }],
            ..Document::default()
        });
        session.select(Selection {
            region: Some(rect),
            ..Selection::default()
        });
        let mut stage = Stage::new(320., 600.);
        let kit = Kit::new(Language::English);
        let mut panel = Links::default();
        let mut requests = Vec::new();
        let mut show = |ui: &mut Ui| panel.show(ui, &kit, &session, &mut requests);
        stage.frame(Vec::new(), &mut show);
        for title in ["Add link…", "Page", "Create link"] {
            let at = stage
                .find(title)
                .unwrap_or_else(|| panic!("{title}: {}", stage.text()))
                .center();
            stage.frame(click(at.x, at.y), &mut show);
            stage.frame(Vec::new(), &mut show);
        }
        let [Request::Command(Command::Edit(Action::PdfLink(edit)))] = &requests[..] else {
            panic!("ожидалось создание ссылки");
        };
        let tx = session.model().edit_link(0, edit.clone()).unwrap();
        session.commit(tx).unwrap();
        assert_eq!(session.model().pages[0].links[0].rect, rect);
        assert!(session.undo());
        assert!(session.model().pages[0].links.is_empty());
    }
}
