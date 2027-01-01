mod blank;
mod book;
mod fit;
mod gesture;
mod panes;
pub use blank::BlankTool;
pub use fit::FitMode;
mod region;
mod thumbnail;

use std::collections::{BTreeMap, BTreeSet};

use egui::{
    Align2, Color32, CursorIcon, FontId, Key, PointerButton, Pos2, Response, Sense, Shape, Stroke,
    StrokeKind, Ui, Vec2, pos2, vec2,
};
use ro_i18n::{Localize, tr};
use ro_pdf::{
    Annotation, AnnotationKind, Body, Document, Field, ImageEdit, Ink, LineEdit, LinkTarget,
    OcrLayer, Page, PagePlace, Part, PdfSession, Point, Reach, Rect, Selection,
};
use ro_session::{DocumentId, Revision};
use ro_view_kit::{Kit, SCREEN_PER_POINT, rgb};

use crate::content::{self, Content, Typed};
use crate::form::{Filled, Form, Spot};
use crate::grip::{self, Grip, Held, Placed};
use crate::marks::{self, Sheet};
use crate::measure::{MeasureTool, Measurement};
use crate::night;
use crate::pen::{Drawn, Pen};
use crate::raster::{ImageKey, Job, PdfSource, Raster};
use crate::stamp::Stamps;
use crate::travel::{self, Travel};

const GAP: f32 = 14.0;

/// Предложенный распознаванием текст до подтверждения.
#[derive(Debug, Clone, PartialEq)]
pub struct Review {
    pub page: usize,
    pub layer: OcrLayer,
    /// Слово, выбранное на странице или в списке.
    pub word: Option<usize>,
}

/// Вид одного документа.
#[derive(Default)]
pub struct PdfView {
    /// Ночной режим для чтения в этой вкладке. В документ не записывается.
    pub night_mode: bool,
    /// Инструмент заполнения плоского бланка.
    pub blank_tool: Option<BlankTool>,
    blank: blank::Blank,
    /// Где работают другие участники.
    others: Vec<(ro_pdf::Selection, ro_view_kit::Person)>,
    /// Результат распознавания, который сейчас проверяют.
    pub review: Option<Review>,
    /// Перо. Пока оно есть, указатель рисует, а не выделяет.
    pub pen: Option<Pen>,
    /// Измерения на чертеже не входят ни в документ, ни в историю правок.
    pub measurement: Measurement,
    /// Правка строк и изображений самой страницы.
    content: Content,
    /// Правки содержимого, с которыми нарисованы страницы.
    edits: Vec<Edits>,
    /// Отложенное перо помнит цвет и толщину.
    spare: Option<Pen>,
    /// Линия, законченная в этом кадре.
    drawn: Option<Drawn>,
    raster: Option<Raster>,
    stamps: Stamps,
    document: Option<DocumentId>,
    /// Пометки файлов, с которыми нарисованы страницы.
    origins: BTreeSet<Mark>,
    /// Где стояла страница с проверяемым текстом.
    reviewed: Option<PagePlace>,
    /// Верхний край каждой страницы при масштабе 1 точка на пункт, без зазоров.
    tops: Vec<f32>,
    /// Выбранная пометка, которую тянут.
    grip: Option<Grip>,
    /// Новое место пометки, выбранное в этом кадре.
    placed: Option<Placed>,
    /// Угол, от которого тянут область.
    corner: Option<(usize, Point)>,
    seen: Option<Selection>,
    current: usize,
    fit: fit::Fit,
    gesture: gesture::Pinch,
    pub magnifier: bool,
    companion: Option<Box<panes::Companion>>,
    displayed: std::ops::Range<usize>,
    pub(crate) travel: Travel,
    /// Ссылка, которую нажали в этом кадре.
    pressed: Option<LinkTarget>,
    form: Form,
    /// Поля, с которыми нарисованы страницы, и правка, после которой их сверяли.
    fields: (Option<Revision>, Vec<Field>),
}

/// Страница, на которой стоит пометка файла, её объект и рамка в сотых долях
/// пункта.
type Mark = (Option<ImageKey>, (u32, u16), [i32; 4]);

/// Правки строк и изображений одной страницы файла.
type Edits = (
    Option<ImageKey>,
    BTreeMap<usize, LineEdit>,
    BTreeMap<usize, ImageEdit>,
);

pub struct PdfShown {
    /// Область документа. К ней окно привязывает контекстное меню.
    pub response: Response,
    /// Нажатая ссылка в сеть или на действие. Переход внутри файла вид
    /// выполняет сам.
    pub asked: Option<LinkTarget>,
    /// Линия пера, которую нужно записать в документ.
    pub drawn: Option<Drawn>,
    /// Рисунок под ластиком в момент щелчка.
    pub erased: Option<(usize, ro_pdf::AnnotationId)>,
    /// Новая рамка выбранной пометки, строки или изображения.
    pub placed: Option<Placed>,
    /// Новый текст строки страницы.
    pub typed: Option<Typed>,
    /// Новые значения полей формы.
    pub filled: Vec<Filled>,
    /// Введённая надпись для выбранной области бланка.
    pub blank_text: Option<(usize, String)>,
}

/// Положение страниц на экране.
#[derive(Clone, Copy)]
struct Place {
    origin: Pos2,
    width: f32,
    scale: f32,
    fit_height: Option<f32>,
}

impl PdfView {
    pub fn show(
        &mut self,
        ui: &mut Ui,
        kit: &Kit,
        session: &mut PdfSession,
        zoom: f32,
        source: &PdfSource,
    ) -> PdfShown {
        self.update(ui, session, source);
        if self.companion.is_some() {
            return self.show_split(ui, kit, session, zoom, source);
        }
        self.show_editor(ui, kit, session, zoom)
    }

    fn show_editor(
        &mut self,
        ui: &mut Ui,
        kit: &Kit,
        session: &mut PdfSession,
        zoom: f32,
    ) -> PdfShown {
        let canvas = if self.reads_at_night() {
            night::CANVAS
        } else {
            kit.colors.canvas
        };
        ui.painter().rect_filled(ui.max_rect(), 0.0, canvas);
        let id = ui.scope_id().with("pdf");
        let fit = self.fit_mode() == Some(FitMode::Page);
        let zooming = self.fit.cursor.is_some();
        let (area, canvas, scale) = self.canvas(session, ui.available_size(), zoom);
        let area = area.id_salt(id.with(fit)).auto_shrink(false);
        let screen = ui.available_rect_before_wrap();
        let mut erased = None;
        let shown = ro_view_kit::zoom_viewport(area, ui, zooming, |ui, viewport| {
            let size = canvas.max(viewport.size());
            ui.set_min_size(size);
            let place = Place {
                origin: ui.min_rect().min,
                width: size.x,
                scale,
                fit_height: fit.then_some(viewport.height()),
            };
            let field = egui::Rect::from_min_size(place.origin, size);
            let response = ui.interact(field, id, Sense::click_and_drag());
            let view = viewport.translate(place.origin.to_vec2());
            let visible = self.visible(session.model(), place, view);
            self.displayed = visible.clone();
            self.others = kit.people.known(session.guests());
            self.follow(session, place, view, visible.clone());
            // Начало отрисовки округлено до пикселя. Для следующего шага
            // жеста сохраняем точную прокрутку до этого округления.
            let logical = Place {
                origin: screen.min - viewport.min.to_vec2(),
                ..place
            };
            self.update_zoom(ui, session, logical, screen, zoom);
            self.mark_place(session.model(), place, view);
            if session.model().read_only.is_some() || self.review.is_some() {
                self.spare = self.pen.take().or(self.spare.take());
                self.content.is_on = false;
            }
            let is_content = self.content.is_on && self.pen.is_none();
            if is_content
                || self.review.is_some()
                || self.pen.is_some()
                || self.measurement.tool().is_some()
                || session.model().read_only.is_some()
            {
                self.blank_tool = None;
            }
            if !is_content
                && let Some(part) = session.selection().part
                && (matches!(part, Part::Line(_))
                    || self.pen.is_some()
                    || self.review.is_some()
                    || self.blank_tool.is_some())
            {
                // Картинку можно выбрать и при чтении. Перо и проверка OCR
                // работают с самой страницей, без рамки изображения.
                let next = content::chosen(session.selection().page, None);
                session.select(next);
                self.seen = Some(next);
            }
            if self.pen.is_some() || self.review.is_some() || is_content {
                self.measurement.select(None);
            }
            if self.measurement.tool().is_some() {
                self.measure(ui, session, &response, place);
            } else if self.pen.is_some() {
                self.corner = None;
                erased = self.write(ui, session, &response, place);
            } else {
                self.pointer(ui, kit, session, &response, place);
            }
            if let Some(LinkTarget::Place(target)) = &self.pressed {
                let target = target.clone();
                self.pressed = None;
                self.go_to(session, &target);
                ui.ctx().request_repaint();
            }
            if response.has_focus() {
                ro_view_kit::keep_keys(ui, id);
                let mut pages = session.model().pages[visible.clone()].iter();
                if !is_content && pages.any(|page| !page.widgets.is_empty()) {
                    // Tab уходит со страницы к её полям.
                    let filter = egui::EventFilter {
                        horizontal_arrows: true,
                        vertical_arrows: true,
                        escape: true,
                        tab: false,
                    };
                    ui.memory_mut(|memory| memory.set_focus_lock_filter(id, filter));
                }
                if is_content {
                    self.content_keys(ui, session, visible.clone());
                }
                self.keys(ui, session, viewport.size());
            }
            self.describe(&response, session, kit);
            self.request(ui, session.model(), place, view, visible.clone());
            for page in visible {
                let area = self.area(session.model(), place, page);
                let scale = place.scale_for(&session.model().pages[page]);
                self.page(ui, kit, session, Sheet { area, scale }, page, false);
                let is_open = session.model().read_only.is_none();
                if is_open
                    && self.pen.is_none()
                    && self.review.is_none()
                    && self.measurement.tool().is_none()
                {
                    let spot = Spot { page, area, scale };
                    match is_content {
                        true => self.content.show(ui, kit, session, spot),
                        false => {
                            self.blank.show(ui, kit, spot);
                            self.form.show(ui, kit, session, spot);
                        }
                    }
                }
            }
            if self.magnifier
                && let Some(at) = response.hover_pos()
            {
                self.lens(ui, kit, session, place, at);
            }
            self.reveal(ui, session, place);
            response
        });
        PdfShown {
            response: shown.inner,
            asked: self.pressed.take(),
            drawn: self.drawn.take(),
            erased,
            placed: self.placed.take(),
            typed: self.content.finish(session.model()),
            filled: self.form.finish(session),
            blank_text: self.blank.finish(session),
        }
    }

    /// Берёт перо или откладывает его.
    pub fn toggle_pen(&mut self) {
        match self.pen.take() {
            Some(pen) => self.spare = Some(pen),
            None => {
                let mut pen = self.spare.take().unwrap_or_default();
                pen.set_eraser(false);
                self.pen = Some(pen);
            }
        }
    }

    /// Начинает или заканчивает правку содержимого страниц.
    pub fn toggle_content(&mut self, session: &PdfSession) {
        match self.content.is_on {
            true => self.content.stop(session.model()),
            false => {
                self.spare = self.pen.take().or(self.spare.take());
                self.content.is_on = true;
            }
        }
    }

    /// Фигуры используют цвет и толщину пера этой вкладки, даже если
    /// сейчас указатель выделяет область.
    pub fn shape_pen(&mut self) -> &mut Pen {
        match &mut self.pen {
            Some(pen) => pen,
            None => self.spare.get_or_insert_default(),
        }
    }

    pub fn is_editing_content(&self) -> bool {
        self.content.is_on && self.pen.is_none()
    }

    /// При редактировании, вводе пером и проверке OCR нужны настоящие цвета.
    fn reads_at_night(&self) -> bool {
        self.night_mode
            && self.measurement.tool() != Some(MeasureTool::Polygon)
            && self.blank_tool.is_none()
            && self.pen.is_none()
            && self.review.is_none()
            && !self.content.is_on
    }

    /// Страница в середине окна, с единицы.
    pub fn current_page(&self) -> usize {
        self.current + 1
    }

    /// Явное выделение на любой из видимых страниц важнее середины окна.
    /// После прокрутки оставшееся за экраном выделение не задаёт место вставки.
    pub fn paste_page(&self, selection: &Selection) -> usize {
        if self.displayed.is_empty()
            || (self.displayed.contains(&selection.page)
                && (selection.region.is_some()
                    || selection.annotation.is_some()
                    || selection.part.is_some()
                    || selection.extent > 0))
        {
            selection.page
        } else {
            self.current
        }
    }

    /// Изображение страницы готово.
    pub fn is_drawn(&mut self, model: &Document, page: usize) -> bool {
        let (Some(raster), Some(page)) = (&mut self.raster, model.pages.get(page)) else {
            return false;
        };
        let key = raster.key(page);
        key.is_none_or(|key| raster.page(key).is_some())
    }

    fn update(&mut self, ui: &Ui, session: &PdfSession, source: &PdfSource) {
        let model = session.model();
        let is_new = self.document != Some(session.id());
        if is_new {
            self.blank = blank::Blank::default();
            self.raster = Some(Raster::start(ui.ctx(), source));
        }
        let mut origins = BTreeSet::new();
        self.tops.clear();
        self.tops.push(0.0);
        let mut top = 0.0;
        for page in &model.pages {
            top += page.height;
            self.tops.push(top);
            let key = match page.annotations.is_empty() {
                true => None,
                false => self.raster.as_mut().and_then(|raster| raster.key(page)),
            };
            // Поворот пометок не меняет.
            let key = key.map(ImageKey::straight);
            let own = page.annotations.iter();
            origins.extend(own.filter_map(|annotation| {
                let rect = straight(page, &annotation.rect);
                Some((key, annotation.origin?, rect))
            }));
        }
        self.keep_review(model);
        let revision = Some(session.revision());
        let is_changed = self.fields.0 != revision;
        let is_filled = is_changed && self.fields.1 != model.fields;
        let mut is_edited = false;
        if is_new || is_changed {
            let raster = &mut self.raster;
            let pages = model.pages.iter().filter(|page| page.has_content_edits());
            let edits = pages.map(|page| {
                let key = raster.as_mut().and_then(|raster| raster.key(page));
                let key = key.map(ImageKey::straight);
                (key, page.line_edits.clone(), page.image_edits.clone())
            });
            let edits: Vec<Edits> = edits.collect();
            is_edited = edits != self.edits;
            self.edits = edits;
        }
        self.fields.0 = revision;
        if is_new || is_filled {
            self.fields.1.clone_from(&model.fields);
        }
        if is_new {
            self.document = Some(session.id());
            self.corner = None;
            self.stamps = Stamps::default();
            self.grip = None;
            self.form = Form::default();
            self.content = Content::default();
            self.measurement = Measurement::default();
            self.origins.clone_from(&origins);
            // Восстановленный черновик может отличаться от файла с самого начала.
            self.rebase(model);
        } else if self.origins != origins || is_filled || is_edited {
            self.origins = origins;
            self.rebase(model);
        }
        let night = self.reads_at_night();
        if let Some(raster) = &mut self.raster {
            raster.night = night;
            raster.receive(ui.ctx());
        }
    }

    /// Отмена и повтор могли переставить или повернуть страницу, текст которой
    /// сейчас проверяют.
    fn keep_review(&mut self, model: &Document) {
        let Some(review) = &mut self.review else {
            self.reviewed = None;
            return;
        };
        if let Some(place) = &self.reviewed
            && let Some((page, layer)) = model.find_layer(place, &review.layer)
        {
            (review.page, review.layer) = (page, layer);
        }
        self.reviewed = model.pages.get(review.page).map(Page::place);
    }

    /// Новые пометки рисует сам вид, поэтому в основу они не входят.
    fn rebase(&mut self, model: &Document) {
        let mut base = model.clone();
        for page in &mut base.pages {
            page.annotations.retain(|annotation| {
                annotation.origin.is_some() || annotation.kind == AnnotationKind::Other
            });
            page.ocr.clear();
        }
        if let Some(raster) = &mut self.raster {
            raster.rebase(base);
        }
    }

    fn area(&self, model: &Document, place: Place, page: usize) -> egui::Rect {
        let Some(sheet) = model.pages.get(page) else {
            return egui::Rect::from_min_size(place.origin, Vec2::ZERO);
        };
        let size = vec2(sheet.width, sheet.height) * place.scale_for(sheet);
        if let Some(height) = place.fit_height {
            let center = vec2(place.width * 0.5, (page as f32 + 0.5) * height);
            let corner = place.origin + (center - size * 0.5).round();
            return egui::Rect::from_min_size(corner, size);
        }
        let top = self.tops.get(page).copied().unwrap_or(0.0) * place.scale;
        let left = ((place.width - size.x) / 2.0).max(GAP).round();
        let corner = place.origin + vec2(left, (top + GAP * (page as f32 + 1.0)).round());
        egui::Rect::from_min_size(corner, size)
    }

    fn visible(&self, model: &Document, place: Place, view: egui::Rect) -> std::ops::Range<usize> {
        let count = model.pages.len();
        let first = partition(count, |page| {
            self.area(model, place, page).bottom() < view.top()
        });
        let last = partition(count, |page| {
            self.area(model, place, page).top() < view.bottom()
        });
        first..last.max(first)
    }

    /// Страница в середине окна становится текущей, если ничего не выделено.
    fn follow(
        &mut self,
        session: &mut PdfSession,
        place: Place,
        view: egui::Rect,
        visible: std::ops::Range<usize>,
    ) {
        let selection = *session.selection();
        let model = session.model();
        let middle = view.center().y;
        if let Some(height) = place.fit_height {
            let page = ((middle - place.origin.y) / height) as usize;
            self.current = page.min(model.pages.len().saturating_sub(1));
        } else {
            let found = visible
                .clone()
                .find(|page| self.area(model, place, *page).bottom() + GAP >= middle);
            if let Some(page) = found.or(visible.last()) {
                self.current = page;
            }
        }
        let is_settled = self.seen == Some(selection);
        let is_free = selection.region.is_none()
            && selection.annotation.is_none()
            && selection.part.is_none()
            && selection.extent == 0;
        // Начало отрезка на краю соседнего листа остаётся на этом листе.
        let measuring = self.measurement.tool().is_some()
            && self.measurement.count() > 0
            && self.displayed.contains(&selection.page);
        if is_settled && is_free && !measuring && selection.page != self.current {
            let next = Selection {
                page: self.current,
                ..Selection::default()
            };
            session.select(next);
            self.seen = Some(next);
        }
    }

    /// Запоминает место у верхнего края окна: к нему ведёт возврат.
    fn mark_place(&mut self, model: &Document, place: Place, view: egui::Rect) {
        if place.fit_height.is_some() {
            self.travel.here = (self.current, 0.);
            return;
        }
        let last = model.pages.len().saturating_sub(1);
        let page = partition(model.pages.len(), |page| {
            self.area(model, place, page).bottom() < view.top()
        });
        let page = page.min(last);
        let top = view.top() + GAP - self.area(model, place, page).top();
        self.travel.here = (page, (top / place.scale).max(0.0));
    }

    fn request(
        &mut self,
        ui: &Ui,
        model: &Document,
        place: Place,
        view: egui::Rect,
        visible: std::ops::Range<usize>,
    ) {
        let pixels = ui.ctx().pixels_per_point();
        let max_side = ui.input(|input| input.max_texture_side.min(8192)) as f32;
        let mut jobs = Vec::new();
        let mut details = Vec::new();
        let moving = self.gesture.active(ui, place.scale);
        let mut drawn = 0;
        let near = visible.end..(visible.end + 1).min(model.pages.len());
        let before = visible.start.saturating_sub(1)..visible.start;
        for page in visible.clone().chain(near).chain(before) {
            if moving && !visible.contains(&page) {
                break;
            }
            let sheet = &model.pages[page];
            let page_scale = place.scale_for(sheet);
            let dense = page_scale * pixels;
            let scale = Raster::page_scale(sheet.width, sheet.height, dense, max_side);
            let Some(raster) = self.raster.as_mut() else {
                return;
            };
            let Some(key) = raster.key(sheet) else {
                continue;
            };
            let scale = if moving {
                let reserve = Raster::page_scale(sheet.width, sheet.height, dense * 1.12, max_side);
                raster.pinch_scale(key, scale, reserve)
            } else {
                scale
            };
            drawn += usize::from(visible.contains(&page));
            jobs.push(Job {
                page: key,
                scale,
                region: None,
            });
            if moving || dense <= scale * 1.05 || !visible.contains(&page) || !details.is_empty() {
                continue;
            }
            let area = self.area(model, place, page);
            let shown = area.intersect(view);
            if !shown.is_positive() {
                continue;
            }
            // Границы кратны сетке, чтобы мелкая прокрутка не меняла задание.
            let step = (view.size().max_elem() / page_scale / 4.0).max(1.0);
            let grid = |value: f32, up: bool| {
                let cells = value / page_scale / step;
                step * if up { cells.ceil() } else { cells.floor() }
            };
            let (from, to) = (shown.min - area.min, shown.max - area.min);
            let region = Rect::from_corners(
                Point {
                    x: grid(from.x, false),
                    y: grid(from.y, false),
                },
                Point {
                    x: grid(to.x, true),
                    y: grid(to.y, true),
                },
            );
            let Some(region) = region.intersection(&sheet.bounds()) else {
                continue;
            };
            details.push(Job {
                page: key,
                scale: dense.min(max_side / region.width.max(region.height)),
                region: Some(region),
            });
        }
        // Сначала все видимые страницы, затем резкая часть, затем соседние.
        jobs.splice(drawn..drawn, details);
        if let Some(raster) = &mut self.raster {
            raster.request(jobs);
        }
    }

    fn page(
        &mut self,
        ui: &Ui,
        kit: &Kit,
        session: &PdfSession,
        own: Sheet,
        page: usize,
        reading: bool,
    ) {
        let Sheet { area, scale } = own;
        let sheet = &session.model().pages[page];
        let painter = ui.painter();
        let dark = self.reads_at_night();
        let paper = if dark { night::PAPER } else { Color32::WHITE };
        painter.rect_filled(area, 0.0, paper);
        let key = self.raster.as_mut().and_then(|raster| raster.key(sheet));
        if let (Some(raster), Some(key)) = (&mut self.raster, key) {
            let pixels = ui.ctx().pixels_per_point();
            let whole = egui::Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
            if let Some(picture) = raster.page(key) {
                painter.image(
                    picture.texture.id(),
                    raster_rect(area, pixels),
                    whole,
                    Color32::WHITE,
                );
            } else if let Some(error) = raster.failure(key) {
                let text = error.localize(kit.language);
                let font = FontId::proportional(14.0);
                let color = if dark {
                    night::INK
                } else {
                    Color32::from_gray(0x50)
                };
                painter.text(area.center(), Align2::CENTER_CENTER, text, font, color);
            }
            let detail = raster.detail(key);
            if let Some((picture, region)) =
                detail.and_then(|picture| Some((picture, picture.job.region?)))
            {
                let part = on_screen(area, scale, &region);
                painter.image(
                    picture.texture.id(),
                    raster_rect(part, pixels),
                    whole,
                    Color32::WHITE,
                );
            }
        }
        let border = Stroke::new(1.0, kit.colors.border);
        painter.rect_stroke(area, 0.0, border, StrokeKind::Outside);
        let painter = painter.with_clip_rect(area.intersect(ui.clip_rect()));
        let selection = session.selection();

        if let Some(pen) = &self.pen
            && let Some((_, points)) = pen.line.as_ref().filter(|(at, _)| *at == page)
        {
            let ink = Ink {
                strokes: vec![points.clone()],
                width: pen.width,
                opacity: pen.opacity,
            };
            marks::ink(&painter, &ink, rgb(pen.color), own);
        }
        for annotation in &sheet.annotations {
            // Пока пометку тянут, она видна на новом месте.
            let grip = self.grip.as_ref();
            let grip =
                grip.filter(|grip| (grip.page, grip.held) == (page, Held::Mark(annotation.id)));
            let moved = grip.and_then(|grip| sheet.placed(annotation, grip.now?).ok());
            let annotation = moved.as_ref().unwrap_or(annotation);
            let rect = on_screen(area, scale, &annotation.rect);
            match &annotation.body {
                Body::Picture(picture) => self.stamps.paint(&painter, rect, picture),
                _ => marks::paint(&painter, annotation, own, dark),
            }
            if self.pen.as_ref().and_then(|pen| pen.target) == Some((page, annotation.id))
                && let Body::Ink(ink) = &annotation.body
            {
                marks::ink(&painter, ink, Color32::from_rgb(220, 48, 62), own);
                painter.rect_stroke(
                    rect.expand(2.0),
                    2.0,
                    Stroke::new(1.0, kit.colors.focus),
                    StrokeKind::Outside,
                );
            }
            // Рамка вокруг рисунка мешала бы писать дальше.
            let is_chosen = selection.annotation == Some(annotation.id) && self.pen.is_none();
            if !reading && selection.page == page && is_chosen {
                let line = Stroke::new(2.0, kit.colors.focus);
                let is_editable = session.model().read_only.is_none() && self.review.is_none();
                if is_editable && annotation.reach() == Reach::Resize {
                    painter.rect_stroke(rect, 0.0, line, StrokeKind::Middle);
                    // Маркеры у края страницы видны целиком.
                    let whole = painter.with_clip_rect(ui.clip_rect());
                    grip::paint(&whole, rect, kit.colors.focus);
                } else {
                    painter.rect_stroke(rect.expand(3.0), 2.0, line, StrokeKind::Outside);
                }
            }
        }
        if reading {
            return;
        }
        if let Some(part) = selection.part.filter(|_| selection.page == page)
            && let Some(known) = sheet.part_rect(part)
        {
            let grip = self.grip.as_ref();
            let grip = grip.filter(|grip| (grip.page, grip.held) == (page, Held::Part(part)));
            let rect = grip.and_then(|grip| grip.now).unwrap_or(known);
            let rect = on_screen(area, scale, &rect);
            let line = Stroke::new(2.0, kit.colors.focus);
            content::outline(&painter, rect, line);
            if matches!(part, Part::Image(_)) && session.model().read_only.is_none() {
                let whole = painter.with_clip_rect(ui.clip_rect());
                grip::paint(&whole, rect, kit.colors.focus);
            }
        }
        if let Some(region) = selection.region.filter(|_| selection.page == page) {
            let rect = on_screen(area, scale, &region);
            painter.rect_filled(rect, 0.0, kit.colors.selection);
            dashed(&painter, rect, kit.colors.focus);
        }
        self.people(ui, &painter, sheet, (area, scale), page);
        self.words(&painter, kit, area, scale, page, sheet);
        let stroke = if self.measurement.tool() == Some(MeasureTool::Polygon) {
            let pen = self.shape_pen();
            Stroke::new(
                pen.width * scale,
                rgb(pen.color).gamma_multiply(f32::from(pen.opacity) / 100.),
            )
        } else {
            Stroke::new(2.0, kit.colors.focus)
        };
        self.measurement.paint(&painter, own, page, sheet, stroke);
    }

    /// Что выделили на странице другие участники.
    fn people(
        &self,
        ui: &Ui,
        painter: &egui::Painter,
        sheet: &ro_pdf::Page,
        (area, scale): (egui::Rect, f32),
        page: usize,
    ) {
        for (selection, person) in &self.others {
            if selection.page != page {
                continue;
            }
            let known = |id| sheet.annotations.iter().find(|own| own.id == id);
            let note = selection.annotation.and_then(known).map(|own| own.rect);
            let part = selection.part.and_then(|part| sheet.part_rect(part));
            match note.or(part).or(selection.region) {
                Some(rect) => {
                    let rect = on_screen(area, scale, &rect);
                    person.frame(ui, painter, rect.expand(2.0));
                }
                // Участник только смотрит на страницу.
                None => {
                    let corner = area.left_top() + vec2(4.0, 4.0);
                    let near = egui::Rect::from_min_size(corner, vec2(24.0, 24.0));
                    painter.circle_filled(near.center(), 5.0, person.color);
                    person.label(ui, painter, near);
                }
            }
        }
    }

    /// Рамки слов: сомнительные в принятом тексте и все в проверяемом.
    fn words(
        &self,
        painter: &egui::Painter,
        kit: &Kit,
        area: egui::Rect,
        scale: f32,
        page: usize,
        sheet: &Page,
    ) {
        let warning = Stroke::new(1.5, Color32::from_rgb(0xB8, 0x6A, 0x00));
        for word in sheet.ocr.iter().flat_map(|layer| &layer.words) {
            if word.is_doubtful() {
                let rect = on_screen(area, scale, &word.rect);
                painter.hline(rect.x_range(), rect.bottom() + 1.0, warning);
            }
        }
        let Some(review) = self.review.as_ref().filter(|review| review.page == page) else {
            return;
        };
        dashed(
            painter,
            on_screen(area, scale, &review.layer.region),
            kit.colors.focus,
        );
        for (index, word) in review.layer.words.iter().enumerate() {
            let rect = on_screen(area, scale, &word.rect).expand(1.5);
            let is_chosen = review.word == Some(index);
            let line = match (is_chosen, word.is_doubtful()) {
                (true, _) => Stroke::new(2.5, Color32::from_rgb(0x1F, 0x5F, 0xC4)),
                (false, true) => warning,
                (false, false) => Stroke::new(1.0, Color32::from_rgb(0x1E, 0x7A, 0x45)),
            };
            painter.rect_stroke(rect, 2.0, line, StrokeKind::Outside);
        }
    }

    /// Снимает точку на листе без перехода по ссылке или захвата объекта.
    fn measure(&mut self, ui: &Ui, session: &mut PdfSession, response: &Response, place: Place) {
        self.grip = None;
        self.corner = None;
        if ui.is_enabled()
            && ui.input_mut(|input| input.consume_key(egui::Modifiers::NONE, Key::Escape))
        {
            self.measurement.select(None);
            return;
        }
        let mut page = session.selection().page;
        let model = session.model();
        let hovered = ro_view_kit::pointer_pos(ui, response)
            .or_else(|| response.hover_pos())
            .and_then(|at| self.locate(model, place, at, None));
        if let Some((at, point)) = hovered.filter(|(at, p)| model.pages[*at].bounds().contains(*p))
        {
            ui.ctx().set_cursor_icon(CursorIcon::Crosshair);
            if response.clicked() {
                response.request_focus();
                page = at;
                self.measurement.attach(page, &model.pages[page]);
                self.measurement.add(&model.pages[page], point);
                ui.ctx().request_repaint();
            }
        }
        if let Some(sheet) = model.pages.get(page) {
            self.measurement.attach(page, sheet);
        }
        let chosen = Selection {
            page,
            ..Selection::default()
        };
        if session.selection() != &chosen {
            session.select(chosen);
            self.seen = Some(chosen);
        }
    }

    /// Ведёт линию пера или показывает весь удаляемый рисунок.
    fn write(
        &mut self,
        ui: &Ui,
        session: &PdfSession,
        response: &Response,
        place: Place,
    ) -> Option<(usize, ro_pdf::AnnotationId)> {
        let mut pen = self.pen.take()?;
        if response.hovered() {
            ui.ctx().set_cursor_icon(CursorIcon::Crosshair);
        }
        let model = session.model();
        let locate = |at: Pos2, page: Option<usize>| self.locate(model, place, at, page);
        let mut erased = None;
        if pen.erasing() {
            pen.target = response
                .interact_pointer_pos()
                .or_else(|| response.hover_pos())
                .and_then(|at| {
                    let (page, _) = locate(at, None)?;
                    let area = self.area(model, place, page);
                    let sheet = Sheet {
                        area,
                        scale: place.scale_for(&model.pages[page]),
                    };
                    crate::eraser::hit(&model.pages[page], sheet, at).map(|id| (page, id))
                });
            if pen.target.is_some() {
                ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
                if response.clicked() {
                    response.request_focus();
                    erased = pen.target.take();
                    ui.ctx().request_repaint();
                }
            }
        } else {
            self.drawn = pen.follow(ui, response, session, &locate);
        }
        self.pen = Some(pen);
        erased
    }

    /// Страница под указателем и точка на ней. Для известной страницы точка
    /// может лежать и за её краем.
    fn locate(
        &self,
        model: &Document,
        place: Place,
        at: Pos2,
        page: Option<usize>,
    ) -> Option<(usize, Point)> {
        let count = model.pages.len();
        let page = page.unwrap_or_else(|| {
            partition(count, |page| {
                self.area(model, place, page).bottom() + GAP / 2.0 < at.y
            })
        });
        let page = page.min(count.checked_sub(1)?);
        let local = (at - self.area(model, place, page).min) / place.scale_for(&model.pages[page]);
        let (x, y) = (local.x, local.y);
        Some((page, Point { x, y }))
    }

    fn pointer(
        &mut self,
        ui: &Ui,
        kit: &Kit,
        session: &mut PdfSession,
        response: &Response,
        place: Place,
    ) {
        if let Some(tool) = self.blank_tool
            && self.blank_pointer(tool, ui, session, response, place)
        {
            return;
        }
        if self.carry(ui, session, response, place) {
            self.corner = None;
            return;
        }
        if let Some(next) = self.drag_region(ui, session, response, place) {
            session.select(next);
            self.seen = Some(next);
            return;
        }
        let model = session.model();
        let locate = |at: Pos2| self.locate(model, place, at, None);
        let is_content = self.content.is_on;
        let hovered = response.hover_pos().and_then(locate);
        if let Some((page, point)) = hovered.filter(|_| is_content) {
            let picked = content::pick(&model.pages[page], page, point);
            let is_found = picked.part.is_some() || picked.annotation.is_some();
            ui.ctx().set_cursor_icon(match is_found {
                true => CursorIcon::PointingHand,
                false => CursorIcon::Default,
            });
        } else if let Some((page, point)) = hovered {
            let sheet = &model.pages[page];
            let found = sheet.annotation_at(point);
            let link = sheet.link_at(point).filter(|_| found.is_none());
            let is_inside = sheet.bounds().contains(point);
            let is_picture = self.review.is_none()
                && found.is_none()
                && link.is_none()
                && content::image_at(sheet, point).is_some();
            let icon = match (found.is_some() || link.is_some() || is_picture, is_inside) {
                (true, _) => CursorIcon::PointingHand,
                (false, true) => CursorIcon::Crosshair,
                _ => CursorIcon::Default,
            };
            ui.ctx().set_cursor_icon(icon);
            let link = link.map(|link| travel::hint(model, link, kit.language));
            if let Some(text) = found.and_then(hint).or(link) {
                response.clone().on_hover_text_at_pointer(text);
            }
        }
        let point = ro_view_kit::pointer_pos(ui, response);
        let Some((page, point)) = point.and_then(locate) else {
            return;
        };
        let mut next = None;
        if is_content {
            if response.clicked() || response.secondary_clicked() || response.double_clicked() {
                response.request_focus();
                let next = content::pick(&model.pages[page], page, point);
                session.select(next);
                self.seen = Some(next);
            }
            if response.double_clicked() {
                self.content.open(session);
            }
            return;
        }
        if response.clicked() || response.secondary_clicked() {
            response.request_focus();
            let sheet = &model.pages[page];
            let word = self.review.as_mut().filter(|review| review.page == page);
            if let Some(review) = word {
                let words = review.layer.words.iter();
                let found = words.clone().position(|word| word.rect.contains(point));
                review.word = found.or(review.word);
            }
            let annotation = sheet.annotation_at(point).map(|annotation| annotation.id);
            let is_checked = self.review.as_ref().is_some_and(|one| one.page == page);
            if response.clicked() && annotation.is_none() && !is_checked {
                let link = sheet.link_at(point);
                self.pressed = link.and_then(|link| link.target.clone());
            }
            let selection = session.selection();
            let is_inside = selection.page == page
                && selection
                    .region
                    .is_some_and(|region| region.contains(point));
            if !(response.secondary_clicked() && is_inside) {
                let part = (annotation.is_none() && self.review.is_none())
                    .then(|| content::image_at(sheet, point))
                    .flatten();
                let region = (response.secondary_clicked() && annotation.is_none() && !is_checked)
                    .then(|| sheet.link_at(point).map(|link| link.rect))
                    .flatten();
                next = Some(Selection {
                    page,
                    annotation,
                    part,
                    region,
                    ..Selection::default()
                });
            }
        }
        if response.double_clicked() && model.pages[page].annotation_at(point).is_none() {
            let fragments = model.pages[page].text.iter();
            let found = fragments
                .filter(|part| !part.is_blank())
                .map(|part| part.rect)
                .find(|rect| rect.contains(point));
            let sheet = &model.pages[page];
            if found.is_none()
                && sheet.bounds().contains(point)
                && sheet.link_at(point).is_none()
                && content::image_at(sheet, point).is_none()
                && self.review.is_none()
                && self.blank_tool.is_none()
            {
                let next = if self.fit_mode() == Some(FitMode::Page) {
                    FitMode::Width
                } else {
                    FitMode::Page
                };
                self.set_fit_mode(Some(next));
                ui.ctx().request_repaint();
                return;
            }
            next = found.map(|region| Selection {
                page,
                region: Some(region),
                ..Selection::default()
            });
        }
        if let Some(next) = next {
            session.select(next);
            self.seen = Some(next);
        }
    }

    /// Ведёт выбранную пометку. Отвечает, занят ли ею указатель.
    fn carry(&mut self, ui: &Ui, session: &PdfSession, response: &Response, place: Place) -> bool {
        let chosen = grip::chosen(session).filter(|_| self.review.is_none());
        let Some(chosen) = chosen else {
            self.grip = None;
            return false;
        };
        let (press, release) = ro_view_kit::primary_edges(ui);
        let down = ui.input(|i| i.pointer.primary_down());
        let known = self
            .grip
            .take()
            .filter(|g| press.is_none() && (g.page, g.held) == (chosen.page, chosen.held));
        let locate = |at: Pos2| {
            let (_, point) = self.locate(session.model(), place, at, Some(chosen.page))?;
            Some(point)
        };
        let Some(mut grip) = known else {
            let is_pressed = press.is_some();
            if let Some(start) = press
                && (!response.enabled()
                    || !response.interact_rect.contains(start)
                    || ui.ctx().layer_id_at(start) != Some(ui.layer_id())
                    || (down && !response.is_pointer_button_down_on()))
            {
                return false;
            }
            let at = press.or_else(|| response.hover_pos());
            let found = at.and_then(locate);
            let scale = place.scale_for(&session.model().pages[chosen.page]);
            let found = found.and_then(|point| Some((grip::part(&chosen, point, scale)?, point)));
            let Some((side, point)) = found else {
                return false;
            };
            if is_pressed
                && side == (0, 0)
                && !self.content.is_on
                && let Held::Part(part @ Part::Image(_)) = chosen.held
            {
                let sheet = &session.model().pages[chosen.page];
                if grip::inside_scan(sheet, chosen.rect, point, scale)
                    || sheet.annotation_at(point).is_some()
                    || content::image_at(sheet, point) != Some(part)
                {
                    return false;
                }
            }
            if is_pressed {
                response.request_focus();
                let mut grip = Grip::new(&chosen, side, point);
                if let (Some(start), Some(end)) = (press, release) {
                    let threshold = ui.ctx().options(|o| o.input_options.max_click_dist);
                    if start.distance(end) > threshold
                        && let Some(point) = locate(end)
                    {
                        grip.follow(session, point, ui.input(|i| i.modifiers.shift));
                        self.placed = grip.finish();
                    }
                    return self.placed.is_some() || side != (0, 0);
                }
                self.grip = Some(grip);
            } else if side == (0, 0) {
                // Щелчок по пометке и подсказка работают как обычно.
                return false;
            }
            ui.ctx().set_cursor_icon(grip::cursor(side));
            return true;
        };
        ui.ctx().set_cursor_icon(grip::cursor(grip.side));
        let at = release.or_else(|| response.interact_pointer_pos());
        let is_led = response.dragged_by(PointerButton::Primary)
            || response.drag_stopped()
            || (release.is_some() && grip.now.is_some());
        if is_led && let Some((at, point)) = at.and_then(|at| Some((at, locate(at)?))) {
            let is_shift = ui.input(|input| input.modifiers.shift);
            grip.follow(session, point, is_shift);
            ui.scroll_to_rect(egui::Rect::from_center_size(at, Vec2::splat(4.0)), None);
        }
        if down {
            self.grip = Some(grip);
        } else {
            self.placed = release.and_then(|_| grip.finish());
            // Щелчок без движения может выбрать пометку, которая лежит выше.
            return self.placed.is_some() || grip.side != (0, 0);
        }
        true
    }

    /// Tab переходит между частями страницы, Enter открывает набор строки.
    fn content_keys(&mut self, ui: &Ui, session: &mut PdfSession, visible: std::ops::Range<usize>) {
        let (is_tab, is_enter, back) = ui.input(|input| {
            (
                input.key_pressed(Key::Tab),
                input.key_pressed(Key::Enter),
                input.modifiers.shift,
            )
        });
        if is_enter {
            self.content.open(session);
        } else if is_tab && let Some(next) = content::next(session, back, visible) {
            // Прокрутка к выбранному нужна, поэтому `seen` прежний.
            session.select(next);
        }
    }

    fn keys(&mut self, ui: &Ui, session: &mut PdfSession, view: Vec2) {
        let pressed = |key: Key| ui.input(|input| input.key_pressed(key));
        let selection = *session.selection();
        let last = session.model().pages.len().saturating_sub(1);
        if pressed(Key::Escape) && self.blank_tool.take().is_some() {
            self.blank = blank::Blank::default();
            return;
        }
        if pressed(Key::Escape) && self.grip.is_some() {
            // Пометка возвращается на прежнее место, выделение остаётся.
            self.grip = None;
        } else if pressed(Key::Escape) && self.pen.is_some() {
            self.toggle_pen();
        } else if pressed(Key::Escape) && self.content.is_on && selection.part.is_none() {
            self.content.stop(session.model());
        } else if pressed(Key::Escape) {
            self.corner = None;
            self.seen = Some(Selection {
                page: selection.page,
                ..Selection::default()
            });
            session.select(self.seen.unwrap_or_default());
        }
        let step = if self.fit_mode() == Some(FitMode::Page) {
            view.y
        } else {
            view.y * 0.9
        };
        let shift = ui.input(|input| input.modifiers.shift);
        let delta = [
            (Key::ArrowDown, vec2(0.0, -48.0)),
            (Key::ArrowUp, vec2(0.0, 48.0)),
            (Key::ArrowLeft, vec2(48.0, 0.0)),
            (Key::ArrowRight, vec2(-48.0, 0.0)),
            (Key::PageDown, vec2(0.0, -step)),
            (Key::PageUp, vec2(0.0, step)),
            (Key::Space, vec2(0.0, if shift { step } else { -step })),
        ];
        if ui.input(|input| input.modifiers.alt) && pressed(Key::ArrowLeft) {
            self.go_back(session);
            return;
        }
        let is_free =
            self.pen.is_none() && self.review.is_none() && self.measurement.tool().is_none();
        // Пометку на прокрученной странице стрелки не трогают: сдвига не видно.
        let chosen = grip::chosen(session).filter(|one| is_free && one.page == self.current);
        let is_held = chosen.is_some();
        if let Some(chosen) = chosen
            && self.placed.is_none()
        {
            self.placed = grip::step(ui, &chosen);
        }
        for (key, delta) in delta {
            let is_arrow = matches!(
                key,
                Key::ArrowDown | Key::ArrowUp | Key::ArrowLeft | Key::ArrowRight
            );
            if pressed(key) && !(is_arrow && is_held) {
                ui.scroll_with_delta(delta);
            }
        }
        let target = match () {
            () if pressed(Key::Home) => Some(0),
            () if pressed(Key::End) => Some(last),
            () => None,
        };
        if let Some(page) = target {
            self.seen = None;
            session.select(Selection {
                page,
                ..Selection::default()
            });
        }
    }

    /// Прокручивает к выделению, выбранному не указателем.
    fn reveal(&mut self, ui: &Ui, session: &PdfSession, place: Place) {
        let selection = *session.selection();
        if place.fit_height.is_some() {
            // Переходы по клавишам и ссылкам применит scroll_area в начале кадра.
            if self.pen.is_some() {
                self.seen = Some(selection);
            }
            if self.travel.aim.is_some() || self.seen != Some(selection) {
                ui.ctx().request_repaint();
            }
            return;
        }
        if let Some((page, point)) = self.travel.aim.take() {
            self.seen = Some(selection);
            let area = self.area(session.model(), place, page);
            self.arrive(ui, area, place.scale, point);
            return;
        }
        // Новый рисунок под пером: прокрутка увела бы страницу из-под руки.
        if self.seen == Some(selection) || self.pen.is_some() {
            self.seen = Some(selection);
            return;
        }
        self.seen = Some(selection);
        let model = session.model();
        let Some(sheet) = model.pages.get(selection.page) else {
            return;
        };
        let area = self.area(model, place, selection.page);
        let marked = sheet.annotations.iter();
        let marked = marked
            .clone()
            .find(|found| Some(found.id) == selection.annotation);
        let part = selection.part.and_then(|part| sheet.part_rect(part));
        let target = selection
            .region
            .or(part)
            .or(marked.map(|annotation| annotation.rect));
        match target {
            Some(rect) => {
                let rect = on_screen(area, place.scale, &rect).expand(24.0);
                ui.scroll_to_rect(rect, None);
            }
            None => {
                let top = egui::Rect::from_min_size(area.min - vec2(0.0, GAP), vec2(1.0, 1.0));
                ui.scroll_to_rect(top, Some(egui::Align::Min));
            }
        }
    }

    /// Сведения для программ чтения с экрана: текст страницы или области.
    fn describe(&self, response: &Response, session: &PdfSession, kit: &Kit) {
        response.widget_info(|| {
            let selection = session.selection();
            let pages = session.model().pages.len();
            let number = selection.page + 1;
            let page = session.model().pages.get(selection.page);
            let part = page.zip(selection.part);
            let part = part.and_then(|(page, part)| content::title(page, part, kit.language));
            let text: String = part
                .or(page.map(Page::plain_text))
                .map(|text| text.chars().take(4000).collect())
                .unwrap_or_default();
            let label = tr!(
                kit.language,
                "Страница {number} из {pages}. {text}",
                "Page {number} of {pages}. {text}"
            );
            egui::WidgetInfo::labeled(egui::accesskit::Role::Document, true, label)
        });
    }
}

/// Первый номер, для которого условие уже не выполняется.
fn partition(count: usize, holds: impl Fn(usize) -> bool) -> usize {
    let (mut low, mut high) = (0, count);
    while low < high {
        let middle = low + (high - low) / 2;
        if holds(middle) {
            low = middle + 1;
        } else {
            high = middle;
        }
    }
    low
}

/// Рамка пометки на странице без добавленного поворота.
fn straight(page: &Page, rect: &Rect) -> [i32; 4] {
    let back = (4 - page.turns % 4) % 4;
    let rect = rect.turned_by(back, (page.width, page.height));
    [rect.x, rect.y, rect.width, rect.height].map(|side| (side * 100.0).round() as i32)
}

/// Растеризатор округляет размер, поэтому и на экране округляем размер
/// независимо от начала. Иначе дробный сдвиг смешивает соседние пиксели.
fn raster_rect(area: egui::Rect, pixels: f32) -> egui::Rect {
    let origin = (area.min.to_vec2() * pixels).round() / pixels;
    let size = (area.size() * pixels).round() / pixels;
    egui::Rect::from_min_size(origin.to_pos2(), size)
}

fn on_screen(area: egui::Rect, scale: f32, rect: &Rect) -> egui::Rect {
    let corner = area.min + vec2(rect.x, rect.y) * scale;
    egui::Rect::from_min_size(corner, vec2(rect.width, rect.height) * scale)
}

fn hint(annotation: &Annotation) -> Option<String> {
    let text = annotation.contents.trim();
    let author = annotation.author.trim();
    match (text.is_empty(), author.is_empty()) {
        (true, _) => None,
        (false, true) => Some(text.to_owned()),
        (false, false) => Some(format!("{author}: {text}")),
    }
}

fn dashed(painter: &egui::Painter, rect: egui::Rect, color: Color32) {
    let corners = [
        rect.left_top(),
        rect.right_top(),
        rect.right_bottom(),
        rect.left_bottom(),
        rect.left_top(),
    ];
    painter.extend(Shape::dashed_line(
        &corners,
        Stroke::new(1.5, color),
        5.0,
        4.0,
    ));
}

#[cfg(test)]
mod pinch;
