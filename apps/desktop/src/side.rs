//! Левая панель: структура документа.

use std::sync::Arc;
use std::time::{Duration, Instant};

use egui::{Align, Layout, RichText, ScrollArea, Sense, Ui, UiBuilder, vec2};
use ro_documents::OpenDocument;
use ro_i18n::{Language, Phrase};
use ro_latex_files::Tree;
use ro_shell::actions::SlideAction;
use ro_shell::{Action, OutlineItem, Tab, Target, outline};
use ro_view_kit::{Icon, Kit, paint_icon};

use crate::jobs::{Jobs, Report};
use crate::request::Request;
use crate::views::View;

mod bookmarks;
mod cards;
mod heading;
mod pages;
mod project;
mod samples;

pub(crate) fn narrow(width: f32) -> bool {
    width <= 860.
}

pub(crate) fn visible(panels: ro_shell::Panels, width: f32) -> bool {
    use ro_shell::Panel;
    panels.shows(Panel::Outline)
        && (!narrow(width)
            || !(panels.versions
                || panels.shows(Panel::Inspector)
                || panels.shows(Panel::Assistant)))
}

/// Дольше этого структура собирается в фоне.
const FAST: Duration = Duration::from_millis(4);
/// Сколько ждать паузы в наборе, прежде чем собирать структуру в фоне.
const PAUSE: Duration = Duration::from_millis(400);

/// Структура собирается заново только после изменений.
#[derive(Default)]
pub struct Side {
    /// Для чего собран список.
    key: Option<Key>,
    items: Items,
    current: Option<usize>,
    /// Высота строки и первая видимая строка с дробной частью.
    scroll: Option<(f32, f32)>,
    /// Сколько занял прошлый сбор.
    cost: Duration,
    /// Когда документ изменился в последний раз.
    changed: Option<(Key, Instant)>,
    is_asked: bool,
    thumbnails: bool,
    /// Однократная установка ширины через меню «Aa».
    pub width_step: Option<i16>,
    pub last_width: Option<u16>,
    pages: pages::Pages,
    bookmarks: bookmarks::Bookmarks,
    /// В PDF вместо страниц показаны закладки.
    has_bookmarks: bool,
    /// Проект LaTeX активной вкладки.
    pub paper: Option<Arc<Tree>>,
    /// Вместо структуры проекта показан один файл.
    is_single: bool,
}

/// Документ, его ревизия, выделенный пункт и язык.
pub type Key = (Target, String, Language);

/// Подписи групп строк нужны только миниатюрам. Пока фоновый сбор
/// не завершён, они не должны попадать в обычное оглавление.
#[derive(Default)]
pub struct Items {
    rows: Vec<OutlineItem>,
    sections: bool,
}

impl Items {
    fn for_mode(&self, thumbnails: bool) -> &[OutlineItem] {
        if self.sections && !thumbnails {
            &[]
        } else {
            &self.rows
        }
    }
}

impl Side {
    pub fn show(
        &mut self,
        ui: &mut Ui,
        kit: &mut Kit,
        tab: &mut Tab,
        view: Option<&mut View>,
        jobs: &mut Jobs,
        output: &mut Vec<Request>,
    ) {
        let language = kit.language;
        let trail = view.as_deref().and_then(View::pdf);
        let can_return = trail.is_some_and(ro_pdf_view::PdfView::can_return);
        let mut view = view;
        if self.thumbnails
            && let Some(view @ View::Writer(_)) = view.as_deref_mut()
        {
            cards::writer(ui, kit, tab, view, output);
            return;
        }
        if self.thumbnails
            && let (Some(View::Slides(view)), OpenDocument::Slides(opened)) =
                (view.as_deref_mut(), &tab.document)
        {
            let file = std::sync::Arc::clone(&opened.file);
            let resource = |name: &str| file.resource(name);
            // Свойства прежней фигуры ещё не нарисованы и не отдали набранное,
            // поэтому слайд сменится в конце кадра.
            let editable = tab.document.read_only().is_none();
            let document = &tab.document;
            let mut asked = Vec::new();
            let mut menu = |ui: &mut Ui| crate::menu::slide(ui, language, document, &mut asked);
            let session = &opened.session;
            let shown = view.strip(ui, kit, session, &resource, editable, &mut menu);
            output.extend(shown.picked.map(Request::ShowSlide));
            if let Some((slide, to)) = shown.moved {
                let action = Action::from(SlideAction::Move(slide, to));
                output.push(action.into());
            }
            if let Some(group) = shown.transfer {
                let action = Action::from(SlideAction::Transfer {
                    slides: group.slides,
                    slot: group.slot,
                    section: group.section,
                    is_copy: group.is_copy,
                });
                output.push(action.into());
            }
            output.append(&mut asked);
            return;
        }
        if let OpenDocument::Pdf(opened) = &tab.document {
            ui.horizontal_wrapped(|ui| {
                let choices = [
                    (false, language.pick("Страницы", "Pages")),
                    (true, language.pick("Закладки", "Bookmarks")),
                ];
                for (value, name) in choices {
                    if ui
                        .add(
                            egui::Button::new(name)
                                .frame_when_inactive(false)
                                .selected(self.has_bookmarks == value),
                        )
                        .clicked()
                    {
                        self.has_bookmarks = value;
                    }
                }
                let back = language.pick("Назад", "Back");
                let hint = language.pick(
                    "Вернуться туда, откуда перешли",
                    "Return to where you jumped from",
                );
                if can_return
                    && ui
                        .add(egui::Button::new(back).frame_when_inactive(false))
                        .on_hover_text(hint)
                        .clicked()
                {
                    output.push(Request::GoBack);
                }
            });
            if self.has_bookmarks {
                self.bookmarks.show(ui, kit, &opened.session, output);
                return;
            }
            let mut asked = Vec::new();
            let document = &tab.document;
            let mut menu = |ui: &mut Ui| crate::menu::page(ui, language, document, &mut asked);
            let preview = view.and_then(View::pdf_mut).filter(|_| self.thumbnails);
            self.pages
                .show(ui, kit, &opened.session, preview, &mut menu, output);
            output.append(&mut asked);
            return;
        }
        if let Some(tree) = self.paper.take()
            && tree.project.files.len() > 1
        {
            let mut is_whole = !self.is_single;
            let shows = project::choice(ui, language, &mut is_whole);
            self.is_single = !is_whole;
            if shows {
                project::show(ui, language, &tree, output);
                return;
            }
        }
        self.update(ui.ctx(), tab, language, jobs);
        let items = self.items.for_mode(self.thumbnails);
        if self.thumbnails && samples::show(ui, kit, tab, items, output) {
            return;
        }
        if items.is_empty() {
            let text = match &tab.document {
                OpenDocument::Markdown(own)
                    if matches!(own.session.model().syntax(), ro_markdown::Syntax::Code(_)) =>
                {
                    language.pick("Объявлений не найдено.", "No declarations found.")
                }
                OpenDocument::Writer(_) | OpenDocument::Markdown(_) | OpenDocument::Latex(_) => {
                    language.pick(
                        "Здесь появятся заголовки документа.",
                        "Document headings will appear here.",
                    )
                }
                _ => language.pick("Пусто.", "Nothing here."),
            };
            ui.label(RichText::new(text).weak());
            return;
        }
        let current = items.iter().position(|item| item.is_current);
        let height = (ui.text_style_height(&egui::TextStyle::Body) + 10.0)
            .ceil()
            .max(26.0);
        let mut area = ScrollArea::vertical().auto_shrink([false, false]);
        if let Some(index) = current.filter(|_| current != self.current) {
            let top = (index as f32 + 0.5) * height - ui.available_height() / 2.0;
            area = area.vertical_scroll_offset(top.max(0.0));
        } else if let Some((_, first)) = self.scroll.filter(|(old, _)| *old != height) {
            // При смене кегля сохраняем место чтения даже вдали от курсора.
            area = area.vertical_scroll_offset(first * height);
        }
        self.current = current;
        ui.spacing_mut().item_spacing.y = 0.0;
        let list = area.show_rows(ui, height, items.len(), |ui, rows| {
            for item in &items[rows] {
                row(ui, kit, item, height, output);
            }
        });
        self.scroll = Some((height, list.state.clamped_offset().y / height));
    }

    fn update(&mut self, ctx: &egui::Context, tab: &Tab, language: Language, jobs: &mut Jobs) {
        // Текущий пункт зависит от выделения, поэтому оно входит в ключ.
        let thumbs = self.thumbnails;
        let key = (tab.target(), format!("{}:{thumbs}", place(tab)), language);
        let collect = move |doc: &OpenDocument| {
            let mut rows = outline(doc, language);
            let sections = thumbs && rows.is_empty();
            if sections {
                rows = samples::sections(doc, language);
            }
            Items { rows, sections }
        };
        if self.key.as_ref() == Some(&key) {
            self.changed = None;
            return;
        }
        let same = self.key.as_ref();
        let is_same_document = same.is_some_and(|(old, ..)| old.document == key.0.document);
        if !is_same_document {
            self.current = None;
            self.scroll = None;
        }
        if !is_same_document || self.cost < FAST {
            let started = Instant::now();
            self.items = collect(&tab.document);
            self.cost = started.elapsed();
            self.key = Some(key);
            self.changed = None;
            return;
        }
        // Большой документ: список обновится, когда набор остановится.
        let now = Instant::now();
        if self.changed.as_ref().is_none_or(|(old, _)| *old != key) {
            self.changed = Some((key.clone(), now));
        }
        let since = self.changed.as_ref().map_or(now, |(_, since)| *since);
        if self.is_asked {
            return;
        }
        if now - since < PAUSE {
            ctx.request_repaint_after(PAUSE);
            return;
        }
        self.is_asked = true;
        let document = tab.document.clone();
        jobs.start(
            Phrase::new("Структура", "Outline"),
            None,
            move || {
                let started = Instant::now();
                let items = collect(&document);
                Report::Outline(key, items, started.elapsed())
            },
        );
    }

    /// Принимает список, собранный в фоне.
    pub fn receive(&mut self, key: Key, items: Items, cost: Duration) {
        self.is_asked = false;
        // За время сбора могли поменяться вкладка, правка или режим панели.
        if self
            .changed
            .as_ref()
            .is_some_and(|(wanted, _)| *wanted == key)
        {
            (self.key, self.items, self.cost) = (Some(key), items, cost);
            self.changed = None;
        }
    }
}

fn place(tab: &Tab) -> String {
    match &tab.document {
        OpenDocument::Writer(opened) => format!("{:?}", opened.session.selection().head.paragraph),
        OpenDocument::Sheets(opened) => format!("{:?}", opened.session.selection()),
        OpenDocument::Slides(opened) => format!("{:?}", opened.session.selection().slide),
        OpenDocument::Markdown(opened) | OpenDocument::Latex(opened) => {
            format!("{:?}", opened.session.selection().head)
        }
        OpenDocument::Pdf(opened) => format!("{:?}", opened.session.selection().page),
    }
}

fn row(ui: &mut Ui, kit: &Kit, item: &OutlineItem, height: f32, output: &mut Vec<Request>) {
    let size = vec2(ui.available_width(), height);
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    response.widget_info(|| {
        let role = egui::accesskit::Role::ListItem;
        egui::WidgetInfo::selected(role, true, item.is_current, &item.text)
    });
    let colors = kit.colors;
    if item.is_current {
        ui.painter().rect_filled(rect, 5.0, colors.selection);
    } else if response.hovered() {
        ui.painter().rect_filled(rect, 5.0, colors.hover);
    }
    if response.has_focus() {
        let stroke = egui::Stroke::new(1.5, colors.focus);
        ui.painter()
            .rect_stroke(rect, 5.0, stroke, egui::StrokeKind::Inside);
    }
    let mut inner = rect.shrink2(vec2(8.0, 0.0));
    if item.is_hidden {
        let mark = egui::Align2::RIGHT_CENTER.align_size_within_rect(vec2(14.0, 14.0), inner);
        paint_icon(ui.painter(), mark, Icon::Hidden, colors.weak);
        inner.max.x -= 20.0;
    }
    // На узкой панели глубокие уровни оставляют место хотя бы для начала строки.
    let indent = (inner.width() / 12.0).min(14.0);
    inner.min.x += (f32::from(item.level) * indent).min(inner.width() * 0.5);
    let mut line = ui.new_child(
        UiBuilder::new()
            .max_rect(inner)
            .layout(Layout::left_to_right(Align::Center)),
    );
    let color = if item.is_hidden {
        colors.weak
    } else {
        colors.text
    };
    let text = RichText::new(&item.text).color(color);
    line.add(egui::Label::new(text).truncate().selectable(false));
    if response.clicked() {
        output.push(Request::Jump(item.jump));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ro_documents::{DocumentKind, OpenOptions};
    use ro_shell::{Window, blank};

    #[test]
    fn slow_outline_keeps_line_groups_out_of_the_compact_list() {
        let ctx = egui::Context::default();
        let mut jobs = Jobs::new(ctx.clone());
        let lang = Language::Russian;
        let mut window = Window::new(lang);
        let (name, doc) = blank(DocumentKind::Markdown, &OpenOptions::default()).unwrap();
        window.open(name, None, doc);
        let tab = window.active().unwrap();
        let mut side = Side {
            thumbnails: true,
            ..Side::default()
        };
        side.update(&ctx, tab, lang, &mut jobs);
        assert_eq!(side.items.for_mode(true)[0].text, "Строка 1");
        // Имитируем дорогой сбор и отложенный ответ без ожидания по таймеру.
        side.cost = FAST;
        side.thumbnails = false;
        side.update(&ctx, tab, lang, &mut jobs);
        assert!(side.items.for_mode(false).is_empty());
        let (pending, _) = side.changed.clone().unwrap();
        side.thumbnails = true;
        side.update(&ctx, tab, lang, &mut jobs);
        side.receive(pending, Items::default(), FAST);
        assert_eq!(side.items.for_mode(true)[0].text, "Строка 1");
    }
}
