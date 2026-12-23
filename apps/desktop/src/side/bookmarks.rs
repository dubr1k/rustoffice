//! Закладки PDF: переход, набор названия, порядок и вложенность.

use std::collections::HashSet;

use egui::{Response, RichText, ScrollArea, Sense, Stroke, StrokeKind, TextEdit, Ui, vec2};
use ro_pdf::{Bookmark, BookmarkId, BookmarkStep, Document, LinkTarget, PdfSession};
use ro_session::DocumentId;
use ro_shell::Action;
use ro_shell::actions::BookmarkAction;
use ro_view_kit::{Icon, Kit, paint_icon};

use crate::request::Request;

const INDENT: f32 = 14.0;

/// Название, которое сейчас набирают.
struct Naming {
    id: BookmarkId,
    text: String,
    /// Поле ещё не получило клавиатуру.
    is_new: bool,
}

#[derive(Default)]
pub struct Bookmarks {
    document: Option<DocumentId>,
    chosen: Option<BookmarkId>,
    /// Закладки, свёрнутые или раскрытые не так, как записано в файле.
    toggled: HashSet<BookmarkId>,
    naming: Option<Naming>,
}

impl Bookmarks {
    pub fn show(
        &mut self,
        ui: &mut Ui,
        kit: &Kit,
        session: &PdfSession,
        output: &mut Vec<Request>,
    ) {
        let (model, language) = (session.model(), kit.language);
        if self.document != Some(session.id()) {
            *self = Self {
                document: Some(session.id()),
                ..Self::default()
            };
        }
        let is_known = |id: &BookmarkId| model.bookmark(*id).is_some();
        self.chosen = self.chosen.filter(is_known);
        let editable = model.read_only.is_none() && !model.has_broken_bookmarks;
        if editable {
            self.tools(ui, kit, model, output);
        }
        if model.bookmarks.is_empty() {
            let text = language.pick("В файле нет закладок.", "The file has no bookmarks.");
            ui.add(egui::Label::new(RichText::new(text).weak()).wrap());
            return;
        }
        let height = (ui.text_style_height(&egui::TextStyle::Body) + 10.0)
            .ceil()
            .max(26.0);
        let shown = self.shown(&model.bookmarks);
        ui.spacing_mut().item_spacing.y = 0.0;
        let mut area = ScrollArea::vertical().auto_shrink([false, false]);
        // Новая закладка могла встать за краем списка.
        let fresh = self.naming.as_ref().filter(|naming| naming.is_new);
        let fresh = fresh.and_then(|naming| {
            let mut places = shown.iter();
            places.position(|index| model.bookmarks[*index].id == naming.id)
        });
        if let Some(row) = fresh {
            let top = (row as f32 + 0.5) * height - ui.available_height() / 2.0;
            area = area.vertical_scroll_offset(top.max(0.0));
        }
        area.show_rows(ui, height, shown.len(), |ui, rows| {
            for index in &shown[rows] {
                self.row(ui, kit, model, *index, height, editable, output);
            }
        });
        // Поле ушло за край списка вместе со строкой или закладку отменили.
        let is_named = |naming: &Naming| naming.is_new || model.bookmark(naming.id).is_some();
        self.naming = self.naming.take().filter(is_named);
    }

    /// Номера закладок, которые не спрятаны внутри свёрнутых.
    fn shown(&self, bookmarks: &[Bookmark]) -> Vec<usize> {
        let mut output = Vec::new();
        let mut folded: Option<usize> = None;
        for (index, bookmark) in bookmarks.iter().enumerate() {
            if folded.is_some_and(|level| bookmark.level > level) {
                continue;
            }
            folded = (!self.is_open(bookmark)).then_some(bookmark.level);
            output.push(index);
        }
        output
    }

    fn is_open(&self, bookmark: &Bookmark) -> bool {
        bookmark.is_open != self.toggled.contains(&bookmark.id)
    }

    fn tools(&mut self, ui: &mut Ui, kit: &Kit, model: &Document, output: &mut Vec<Request>) {
        let language = kit.language;
        ui.horizontal_wrapped(|ui| {
            let add = language.pick("Добавить", "Add");
            let hint = language.pick(
                "Закладка на видимую страницу или выделенную область",
                "A bookmark to the visible page or the selected region",
            );
            if ui.button(add).on_hover_text(hint).clicked() {
                self.add(model, output);
            }
            if let Some(id) = self.chosen {
                let name = language.pick("Действия", "Actions");
                ui.menu_button(name, |ui| self.menu(ui, kit, model, id, output));
            }
        });
        ui.add_space(4.0);
    }

    fn add(&mut self, model: &Document, output: &mut Vec<Request>) {
        let id = model.next_bookmark();
        output.push(Action::from(BookmarkAction::Add(self.chosen)).into());
        self.chosen = Some(id);
        // Название сразу можно заменить своим.
        self.naming = Some(Naming {
            id,
            text: String::new(),
            is_new: true,
        });
    }

    fn menu(
        &mut self,
        ui: &mut Ui,
        kit: &Kit,
        model: &Document,
        id: BookmarkId,
        output: &mut Vec<Request>,
    ) {
        let language = kit.language;
        if ui
            .button(language.pick("Переименовать", "Rename"))
            .clicked()
        {
            self.name(model, id);
            ui.close();
        }
        let aim = language.pick("Направить на это место", "Point to this place");
        if ui.button(aim).clicked() {
            output.push(Action::from(BookmarkAction::Aim(id)).into());
            ui.close();
        }
        ui.separator();
        for (step, name) in [
            (BookmarkStep::Up, language.pick("Выше", "Move up")),
            (BookmarkStep::Down, language.pick("Ниже", "Move down")),
            (
                BookmarkStep::Inside,
                language.pick("Вложить в предыдущую", "Move inside the previous one"),
            ),
            (
                BookmarkStep::Outside,
                language.pick("На уровень выше", "Move one level out"),
            ),
        ] {
            let button = egui::Button::new(name);
            if ui.add_enabled(model.can_step(id, step), button).clicked() {
                output.push(Action::from(BookmarkAction::Step(id, step)).into());
                ui.close();
            }
        }
        ui.separator();
        let remove = language.pick(
            "Удалить вместе с вложенными",
            "Delete with everything inside",
        );
        if ui.button(remove).clicked() {
            output.push(Action::from(BookmarkAction::Remove(id)).into());
            ui.close();
        }
    }

    fn name(&mut self, model: &Document, id: BookmarkId) {
        self.naming = model.bookmark(id).map(|bookmark| Naming {
            id,
            text: bookmark.title.clone(),
            is_new: true,
        });
    }

    #[expect(clippy::too_many_arguments, reason = "строка списка целиком")]
    fn row(
        &mut self,
        ui: &mut Ui,
        kit: &Kit,
        model: &Document,
        index: usize,
        height: f32,
        editable: bool,
        output: &mut Vec<Request>,
    ) {
        let bookmark = &model.bookmarks[index];
        let size = vec2(ui.available_width(), height);
        let level = bookmark.level as f32;
        // На узкой панели глубокие уровни оставляют место для начала названия.
        let left = (level * INDENT).min(size.x * 0.5);
        if self
            .naming
            .as_ref()
            .is_some_and(|naming| naming.id == bookmark.id)
        {
            self.field(ui, kit, bookmark, left, height, output);
            return;
        }
        let (rect, response) = ui.allocate_exact_size(size, Sense::click());
        let mut inner = rect;
        inner.min.x += left;
        let next = model.bookmarks.get(index + 1);
        let has_inner = next.is_some_and(|next| next.level > bookmark.level);
        let arrow = egui::Rect::from_min_size(inner.min, vec2(20.0, height));
        self.paint(ui, kit, bookmark, rect, &response);
        if has_inner {
            self.arrow(ui, kit, bookmark, arrow);
        }
        inner.min.x += 20.0;
        inner.max.x -= 8.0;
        let is_live = match &bookmark.target {
            Some(LinkTarget::Place(place)) => model.locate(place).is_some(),
            Some(LinkTarget::Web(_)) => true,
            Some(LinkTarget::Blocked) | None => false,
        };
        let color = if is_live {
            kit.colors.text
        } else {
            kit.colors.weak
        };
        let text = RichText::new(title(bookmark, kit)).color(color);
        let mut line = ui.new_child(
            egui::UiBuilder::new()
                .max_rect(inner)
                .layout(egui::Layout::left_to_right(egui::Align::Center)),
        );
        line.add(egui::Label::new(text).truncate().selectable(false));
        if response.clicked() || response.secondary_clicked() {
            self.chosen = Some(bookmark.id);
        }
        if response.clicked()
            && let Some(target) = &bookmark.target
        {
            output.push(Request::GoTo(target.clone()));
        }
        if !editable {
            return;
        }
        let is_renaming = ui.input(|input| input.key_pressed(egui::Key::F2));
        if response.double_clicked() || response.has_focus() && is_renaming {
            self.name(model, bookmark.id);
        }
        let id = bookmark.id;
        response.context_menu(|ui| self.menu(ui, kit, model, id, output));
    }

    fn paint(
        &self,
        ui: &Ui,
        kit: &Kit,
        bookmark: &Bookmark,
        rect: egui::Rect,
        response: &Response,
    ) {
        let is_on = self.chosen == Some(bookmark.id);
        response.widget_info(|| {
            let role = egui::accesskit::Role::TreeItem;
            egui::WidgetInfo::selected(role, true, is_on, title(bookmark, kit))
        });
        let colors = kit.colors;
        if is_on {
            ui.painter().rect_filled(rect, 5.0, colors.selection);
        } else if response.hovered() {
            ui.painter().rect_filled(rect, 5.0, colors.hover);
        }
        if response.has_focus() {
            let stroke = Stroke::new(1.5, colors.focus);
            ui.painter()
                .rect_stroke(rect, 5.0, stroke, StrokeKind::Inside);
        }
    }

    /// Стрелка, которая сворачивает вложенные закладки.
    fn arrow(&mut self, ui: &Ui, kit: &Kit, bookmark: &Bookmark, area: egui::Rect) {
        let is_open = self.is_open(bookmark);
        let id = ui.scope_id().with(("bookmark arrow", bookmark.id));
        let response = ui.interact(area, id, Sense::click());
        let name = match is_open {
            true => kit.language.pick("Свернуть", "Collapse"),
            false => kit.language.pick("Раскрыть", "Expand"),
        };
        response.widget_info(|| {
            let role = egui::accesskit::Role::Button;
            egui::WidgetInfo::labeled(role, true, name)
        });
        let icon = if is_open {
            Icon::ChevronDown
        } else {
            Icon::ChevronRight
        };
        let place = egui::Rect::from_center_size(area.center(), vec2(12.0, 12.0));
        let color = if response.has_focus() {
            kit.colors.focus
        } else {
            kit.colors.weak
        };
        paint_icon(ui.painter(), place, icon, color);
        if response.clicked() && !self.toggled.remove(&bookmark.id) {
            self.toggled.insert(bookmark.id);
        }
    }

    /// Поле названия. Текст входит в документ сразу, как в пометках.
    fn field(
        &mut self,
        ui: &mut Ui,
        kit: &Kit,
        bookmark: &Bookmark,
        left: f32,
        height: f32,
        output: &mut Vec<Request>,
    ) {
        let Some(naming) = &mut self.naming else {
            return;
        };
        let name = kit.language.pick("Название закладки", "Bookmark title");
        let id = ui.scope_id().with(("bookmark title", bookmark.id));
        let is_first = naming.is_new;
        if is_first {
            naming.text.clone_from(&bookmark.title);
        }
        let response = ui
            .allocate_ui(vec2(ui.available_width(), height), |ui| {
                ui.horizontal_centered(|ui| {
                    ui.add_space(left);
                    let field = ro_view_kit::singleline(&mut naming.text)
                        .id(id)
                        .hint_text(name)
                        .desired_width(f32::INFINITY);
                    ui.add(field).accessible_name(name)
                })
                .inner
            })
            .inner;
        if is_first {
            naming.is_new = false;
            response.request_focus();
            // Готовое название заменяется первым же нажатием.
            let mut state = TextEdit::load_state(ui.ctx(), id).unwrap_or_default();
            let end = egui::text::CCursor::new(egui::text::CharIndex(naming.text.chars().count()));
            let all = egui::text::CCursorRange::two(egui::text::CCursor::default(), end);
            state.cursor.set_char_range(Some(all));
            state.store(ui.ctx(), id);
        }
        if response.changed() && naming.text != bookmark.title {
            let action = BookmarkAction::Rename(bookmark.id, naming.text.clone());
            output.push(Request::Commit(action.into()));
        }
        if response.lost_focus() {
            self.naming = None;
        }
    }
}

fn title(bookmark: &Bookmark, kit: &Kit) -> String {
    match bookmark.title.trim() {
        "" => kit.language.pick("Без названия", "Untitled").to_owned(),
        title => title.to_owned(),
    }
}
