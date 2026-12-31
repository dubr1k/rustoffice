use std::borrow::Cow;

use egui::{
    Color32, Pos2, Rect, Response, ScrollArea, Sense, Stroke, StrokeKind, TextEdit, Ui, Vec2, vec2,
};
use ro_i18n::{Language, Localize, tr};
use ro_session::Model as _;
use ro_slides::{
    EMU_PER_POINT, EditError, Frame, Operation, Presentation, Selection, Shape, ShapeKind, Slide,
    SlideId, SlidesSession, SlidesTransaction,
};
use ro_view_kit::{Fonts, Kit, Pictures, Vectors, caret};

use crate::body::{Body, Shaper, Text};
use crate::grid::Grid;
use crate::paint::{Artist, slide_points, text_area, to_screen};
use crate::people::{caret_spot, shade};
use crate::picks::Picks;
use crate::pointer::Drag;
use crate::route::Tracing;
use crate::show::SlideShow;
use crate::sorter::{Collapsed, Sorter};
use crate::strip::page_name;
use crate::turn::Turn;

/// Поле вокруг слайда.
const MARGIN: f32 = 24.0;
/// Высота строки заметок под слайдом.
const NOTES: f32 = 84.0;
const SELECTION: Color32 = Color32::from_rgba_premultiplied(0x0D, 0x22, 0x40, 0x46);
/// Расстояние от фигуры до маркера поворота.
const TURN: f32 = 22.0;

/// Вид одной презентации.
#[derive(Default)]
pub struct SlidesView {
    pub focus_mode: bool,
    /// Фактическое состояние панелей в этой презентации.
    pub shows_comments: bool,
    /// Пока примечания открыты из строки состояния, помним, был ли виден
    /// инспектор. Выбор его вкладки вручную завершает временный просмотр.
    pub inspector_before_comments: Option<bool>,
    pub shows_notes: bool,
    /// В низком окне заметки по умолчанию скрыты до явного включения.
    notes_choice: Option<bool>,
    sorter_zoom: Option<f32>,
    last_slide: Option<Place>,
    pub(crate) pictures: Pictures,
    pub(crate) vectors: Vectors,
    pub(crate) drag: Drag,
    pub guides: crate::CustomGuides,
    /// Горизонталь, которую каретка держит при движении вверх и вниз.
    pub(crate) goal: Option<f32>,
    pub(crate) preedit: String,
    /// Номер серии набора или сдвигов. Одна серия отменяется одним шагом.
    pub(crate) burst: u64,
    seen: Option<Selection>,
    /// Где работают другие участники.
    pub(crate) others: Vec<(Selection, ro_view_kit::Person)>,
    /// Проверка анимации прямо на слайде.
    preview: Option<(SlideId, SlideShow)>,
    /// Путь движения, который сейчас рисуют.
    pub(crate) tracing: Option<Tracing>,
    /// Показывать номера шагов и пути движения рядом с анимированными фигурами.
    pub shows_steps: bool,
    /// Выбранный слайд, шаг и верх миниатюры при последней прокрутке к ней.
    pub(crate) seen_thumbnail: Option<(SlideId, f32, f32)>,
    pub(crate) sorter: Sorter,
    /// Группа слайдов для переноса, копирования и удаления.
    pub(crate) picks: Picks,
    /// Боковую панель нарисовали в этом кадре. Без неё группу не видно.
    pub(crate) has_strip: bool,
    /// Слайд, миниатюру которого ведут на боковой панели.
    pub(crate) pulled: Option<usize>,
    /// Пользователь разрешил показу запускать звук и видео этого файла.
    pub plays_media: bool,
    /// Свёрнутые секции вкладки сохраняются и при выходе из сортировщика.
    pub(crate) collapsed: Collapsed,
}

pub struct SlidesShown {
    /// Область слайда. К ней окно привязывает контекстное меню.
    pub response: Response,
    pub error: Option<String>,
}

/// Положение слайда на экране.
#[derive(Clone, Copy)]
pub(crate) struct Place {
    pub origin: Pos2,
    /// Точек экрана в пункте слайда.
    pub scale: f32,
}

/// Фигура с рамкой на экране.
pub(crate) struct Target<'a> {
    pub shape: &'a Shape,
    pub rect: Rect,
    pub turn: Turn,
}

/// Текст, который сейчас правят: область, поворот и строки.
pub(crate) struct Field {
    pub rect: Rect,
    pub turn: Turn,
    pub body: Body,
}

impl Place {
    pub fn target<'a>(&self, shape: &'a Shape) -> Target<'a> {
        let area = ro_scene::Rect::of(&shape.frame);
        let rect = to_screen(self.origin, self.scale, &area);
        Target {
            shape,
            rect,
            turn: Turn::new(rect.center(), shape.frame.rotation as f64 / 60_000.0),
        }
    }

    pub fn emu(&self, value: f32) -> i64 {
        (f64::from(value / self.scale) * EMU_PER_POINT as f64) as i64
    }
}

impl Target<'_> {
    /// Точка в долях пункта от угла фигуры, без поворота и отражения.
    pub fn local(&self, point: Pos2, scale: f32) -> (f64, f64) {
        let inside = self.turn.undo(point) - self.rect.min;
        let size = self.rect.size();
        let flips = self.shape.frame.flips;
        let x = if flips.0 { size.x - inside.x } else { inside.x };
        let y = if flips.1 { size.y - inside.y } else { inside.y };
        (f64::from(x / scale), f64::from(y / scale))
    }

    /// Точки изменения формы на экране.
    pub fn knobs(&self, scale: f32) -> Vec<Pos2> {
        if self.shape.kind != ShapeKind::Figure {
            return Vec::new();
        }
        let size = self.rect.size() / scale;
        let all = self
            .shape
            .geometry
            .handles(f64::from(size.x), f64::from(size.y));
        let flips = self.shape.frame.flips;
        all.into_iter()
            .map(|(x, y)| {
                let (x, y) = (x as f32 * scale, y as f32 * scale);
                let x = if flips.0 { self.rect.width() - x } else { x };
                let y = if flips.1 { self.rect.height() - y } else { y };
                self.turn.apply(self.rect.min + vec2(x, y))
            })
            .collect()
    }

    /// Маркер поворота над фигурой.
    pub fn spinner(&self) -> Pos2 {
        self.turn.apply(self.rect.center_top() - vec2(0.0, TURN))
    }
}

/// Находит правимый текст: в фигуре или в ячейке таблицы.
pub(crate) fn field(
    ctx: &egui::Context,
    fonts: &mut Fonts,
    deck: &Presentation,
    selection: &Selection,
    place: Place,
) -> Option<Field> {
    let slide = deck.slide(selection.slide).ok()?;
    let shape = slide.shape(selection.shape?).ok()?;
    let target = place.target(shape);
    let mut shaper = Shaper {
        ctx,
        fonts,
        theme: &deck.theme(slide),
        scale: place.scale,
        number: 0,
    };
    if let Some(cell) = selection.cell {
        let table = shape.table.as_ref()?;
        let grid = Grid::new(&mut shaper, deck, slide, table, target.rect.width());
        let (rect, body) = grid.body(&mut shaper, table, cell)?;
        let rect = rect.translate(target.rect.min.to_vec2());
        return Some(Field {
            rect,
            turn: Turn::new(rect.center(), 0.0),
            body,
        });
    }
    let (rect, turn) = text_area(shape, target.rect, target.turn, place.scale);
    let body = shaper.body(&Text::of(shape)?, rect.size());
    Some(Field { rect, turn, body })
}

impl SlidesView {
    /// У миниатюр собственный масштаб. Возврат к слайду сохраняет масштаб правки.
    pub fn sorter_zoom(&self) -> f32 {
        self.sorter_zoom.unwrap_or(1.)
    }

    pub fn set_sorter_zoom(&mut self, zoom: f32) {
        if zoom.is_finite() {
            self.sorter_zoom = Some(zoom.clamp(0.25, 4.));
        }
    }

    pub fn toggle_notes(&mut self) {
        self.notes_choice = Some(!self.shows_notes);
    }

    /// Слайды, выбранные в ленте или сортировщике.
    pub fn chosen(&self, session: &SlidesSession) -> Option<Vec<SlideId>> {
        let indices = self.picks.indices(session)?;
        let slides = &session.model().slides;
        let chosen = indices.iter().filter_map(|index| slides.get(*index));
        Some(chosen.map(|slide| slide.id).collect())
    }

    /// Проигрывает переход и анимацию слайда на его месте в редакторе.
    pub fn play(&mut self, model: &Presentation, slide: SlideId) {
        self.preview = SlideShow::preview(model, slide).map(|show| (slide, show));
        self.sorter = Sorter::default();
    }

    /// Прекращает всё, что начали на слайде.
    pub(crate) fn leave_slide(&mut self) {
        self.preview = None;
        self.tracing = None;
        self.drag = Drag::None;
        self.preedit.clear();
    }

    /// Рисует кадр проверки. `false` — она закончилась.
    fn play_frame<'a>(
        &mut self,
        ui: &Ui,
        kit: &mut Kit,
        model: &Presentation,
        resource: &dyn Fn(&str) -> Option<&'a [u8]>,
        page: Rect,
    ) -> bool {
        let Some((slide, mut show)) = self.preview.take() else {
            return false;
        };
        let now = ui.input(|input| input.time) * 1000.0;
        let is_stopped =
            ui.input(|input| input.pointer.any_pressed() || input.key_pressed(egui::Key::Escape));
        if is_stopped || !show.rehearse(model, slide, now) {
            ui.ctx().request_repaint();
            return false;
        }
        show.draw(ui, kit, self, model, resource, page, now);
        ui.ctx().request_repaint();
        self.preview = Some((slide, show));
        true
    }

    pub fn cancel_composition(&mut self) {
        self.preedit.clear();
    }

    /// Показывает выбранный слайд и принимает ввод. При масштабе 1 слайд
    /// виден целиком.
    pub fn show<'a>(
        &mut self,
        ui: &mut Ui,
        kit: &mut Kit,
        session: &mut SlidesSession,
        zoom: f32,
        editable: bool,
        resource: &dyn Fn(&str) -> Option<&'a [u8]>,
    ) -> SlidesShown {
        let whole = ui.max_rect();
        ui.painter().rect_filled(whole, 0.0, kit.colors.canvas);
        // Отмена, поиск или вставка выделили фигуру: её видно только на слайде.
        self.sorter.is_open &= session.selection().shape.is_none();
        if self.sorter.is_open {
            return self.sort(ui, kit, session, self.sorter_zoom(), editable, resource);
        }
        if !std::mem::take(&mut self.has_strip) {
            self.picks = Picks::default();
        }
        let notes = current(session).filter(|slide| !slide.id.is_page());
        let notes = notes.map(|slide| (slide.id, slide.notes.clone()));
        let is_shown = |notes: &str| editable || !notes.trim().is_empty();
        let notes = notes.filter(|(_, notes)| is_shown(notes));
        // В низком окне слайд важнее заметок.
        let wanted = self.notes_choice.unwrap_or(whole.height() > 3. * NOTES);
        let notes = notes.filter(|_| wanted && !self.focus_mode && whole.height() > NOTES + 48.);
        self.shows_notes = notes.is_some();
        let split = match notes {
            Some(_) => whole.bottom() - NOTES,
            None => whole.bottom(),
        };
        let mut failure = None;
        if let Some((slide, notes)) = notes {
            let area = Rect::from_min_max(egui::pos2(whole.left(), split), whole.max);
            if let Some(text) = show_notes(ui, kit, area, slide, &notes, editable) {
                failure = write_notes(session, slide, &text).err();
            }
        }
        let canvas = Rect::from_min_max(whole.min, egui::pos2(whole.right(), split));
        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(canvas));
        let mut shown = self.canvas(&mut child, kit, session, zoom, editable, resource);
        if let Some(error) = failure {
            shown.error = Some(error.localize(kit.language));
        }
        shown
    }

    fn canvas<'a>(
        &mut self,
        ui: &mut Ui,
        kit: &mut Kit,
        session: &mut SlidesSession,
        zoom: f32,
        editable: bool,
        resource: &dyn Fn(&str) -> Option<&'a [u8]>,
    ) -> SlidesShown {
        let id = ui.scope_id().with("slides");
        let language = kit.language;
        let (width, height) = slide_points(session.model());
        let view = ui.max_rect().size();
        let free = (view - Vec2::splat(2.0 * MARGIN)).max(Vec2::splat(16.0));
        let scale = (free.x / width).min(free.y / height) * zoom;
        let paper = vec2(width, height) * scale;
        let mut error = None;
        let mut note = |result: Result<(), EditError>| {
            if let Err(reason) = result {
                error = Some(reason.localize(language));
            }
        };
        let area = ScrollArea::both().id_salt(id).auto_shrink(false);
        let focus = ro_view_kit::zoom_focus(ui, ui.max_rect());
        let area = if let Some(last) = self.last_slide
            && let Some(screen) = focus
        {
            let field = (paper + Vec2::splat(2. * MARGIN)).max(view);
            let corner = ((field - paper) * 0.5).round();
            let old = Rect::from_min_size(last.origin, vec2(width, height) * last.scale);
            let edge = old.clamp(screen.to_pos2());
            let local = (edge - last.origin) / last.scale;
            let offset = corner + local * scale - edge.to_vec2();
            area.scroll_offset(offset.clamp(Vec2::ZERO, field - view))
        } else {
            area
        };
        let shown = ro_view_kit::zoom_viewport(area, ui, focus.is_some(), |ui, viewport| {
            let field = (paper + Vec2::splat(2.0 * MARGIN)).max(viewport.size());
            ui.set_min_size(field);
            let corner = ui.min_rect().min;
            let inset = ((field - paper) / 2.0).round();
            let origin = corner + inset;
            self.last_slide = Some(Place {
                origin: (inset - viewport.min.to_vec2()).to_pos2(),
                scale,
            });
            let place = Place { origin, scale };
            let response = ui.interact(
                Rect::from_min_size(corner, field),
                id,
                Sense::click_and_drag(),
            );
            if std::mem::take(&mut self.sorter.takes_focus) {
                response.request_focus();
            }
            if response.has_focus() {
                ro_view_kit::keep_keys(ui, id);
                let inputs = ro_view_kit::read_input(ui);
                if !inputs.is_empty() {
                    self.preview = None;
                }
                for input in inputs {
                    note(self.input(ui, kit, session, input, place, editable));
                }
            }
            note(self.pointer(ui, kit, session, &response, place, editable));
            describe(&response, session, language, editable);
            self.others = kit.people.known(session.guests());
            let model = session.model();
            let Some(slide) = current(session) else {
                empty(ui, kit, viewport.size(), corner);
                return response;
            };
            let page = Rect::from_min_size(origin, paper);
            if self.play_frame(ui, kit, model, resource, page) {
                return response;
            }
            let slide = self.preview(slide);
            let ctx = ui.ctx().clone();
            let selection = session.selection();
            let is_writing = selection.text.is_some() || selection.cell.is_some();
            let flat = selection.shape.filter(|_| is_writing);
            Artist {
                ctx: &ctx,
                painter: ui.painter().clone(),
                fonts: &mut kit.fonts,
                pictures: &mut self.pictures,
                vectors: &mut self.vectors,
                resource,
                deck: model,
                language,
                origin,
                scale,
                is_editing: true,
                proof: Some(&kit.proof),
                flat,
                pose: None,
                opacity: 1.0,
                paper: 1.0,
            }
            .slide(model, &slide);
            let border = Stroke::new(1.0, kit.colors.border);
            ui.painter()
                .rect_stroke(page, 0.0, border, StrokeKind::Outside);
            discussions(ui, kit, &slide, place);
            if self.shows_steps {
                let selection = session.selection();
                self.routes(ui, kit, &slide, selection, place, (width, height));
                steps(ui, kit, &slide, place);
            }
            self.traced(ui, kit, &slide, place, (width, height));
            self.people(ui, kit, model, &slide, place);
            let has_focus = response.has_focus();
            let selection = session.selection().clone();
            let has_caret = has_focus && editable;
            self.marks(ui, kit, model, &slide, &selection, place, has_caret);
            response
        });
        SlidesShown {
            response: shown.inner,
            error,
        }
    }

    /// Слайд с фигурами на новом месте, пока их ведут указателем.
    fn preview<'a>(&self, slide: &'a Slide) -> Cow<'a, Slide> {
        let Drag::Shape(drag) = &self.drag else {
            return Cow::Borrowed(slide);
        };
        if drag.now == drag.start {
            return Cow::Borrowed(slide);
        }
        let mut slide = slide.clone();
        let (dx, dy) = drag.shift();
        for shape in &mut slide.shapes {
            if shape.id == drag.now.id {
                *shape = (*drag.now).clone();
            } else if drag.others.contains(&shape.id) {
                shape.frame = shape.frame.offset(dx, dy);
            }
        }
        Cow::Owned(slide)
    }

    /// Рамка выделения, маркеры размера, направляющие, каретка.
    #[expect(clippy::too_many_arguments, reason = "все пометки поверх слайда")]
    fn marks(
        &mut self,
        ui: &Ui,
        kit: &mut Kit,
        deck: &Presentation,
        slide: &Slide,
        selection: &Selection,
        place: Place,
        has_caret: bool,
    ) {
        let focus = kit.colors.focus;
        let line = Stroke::new(1.5, focus);
        self.guides.paint(ui, kit, place, slide_points(deck));
        crate::guides::paint(ui, kit, place, slide_points(deck), self.drag.guides());
        if let Drag::Area { from, to } = self.drag {
            let area = Rect::from_two_pos(from, to);
            ui.painter().rect_filled(area, 0.0, SELECTION);
            ui.painter()
                .rect_stroke(area, 0.0, Stroke::new(1.0, focus), StrokeKind::Inside);
        }
        for other in &selection.others {
            if let Ok(shape) = slide.shape(*other) {
                let target = place.target(shape);
                let corners = target.turn.corners(target.rect);
                ui.painter().add(egui::Shape::closed_line(corners, line));
            }
        }
        let shape = selection.shape.and_then(|id| slide.shape(id).ok());
        let Some(target) = shape.map(|shape| place.target(shape)) else {
            self.seen = Some(selection.clone());
            return;
        };
        let corners = target.turn.corners(target.rect);
        ui.painter().add(egui::Shape::closed_line(corners, line));
        if has_handles(selection, target.shape) {
            self.handles(ui, &target, place, line);
        }
        if selection.text.is_some() {
            // Новая рамка видна сразу, поэтому текст берётся со слайда показа.
            let own;
            let deck = match slide == deck.slide(slide.id).unwrap_or(slide) {
                true => deck,
                false => {
                    own = with_slide(deck, slide);
                    &own
                }
            };
            self.caret(ui, kit, deck, selection, place, has_caret);
        }
        if self.seen.as_ref() != Some(selection) && !matches!(self.drag, Drag::Shape(_)) {
            let is_new = self
                .seen
                .as_ref()
                .is_some_and(|seen| seen.slide == selection.slide);
            if is_new {
                ui.scroll_to_rect(target.rect.expand(8.0), None);
            }
            self.seen = Some(selection.clone());
        }
    }

    fn handles(&self, ui: &Ui, target: &Target<'_>, place: Place, line: Stroke) {
        let painter = ui.painter();
        if target.shape.kind != ShapeKind::Table {
            let (top, spinner) = (
                target.turn.apply(target.rect.center_top()),
                target.spinner(),
            );
            painter.line_segment([top, spinner], line);
            painter.circle(spinner, 5.0, Color32::WHITE, line);
        }
        let crop = target.shape.kind == ShapeKind::Picture
            && target.shape.track.is_none()
            && ui.input(|i| i.modifiers.alt);
        for (point, _) in handles(target.rect) {
            let square = Rect::from_center_size(target.turn.apply(point), Vec2::splat(8.0));
            painter.rect_filled(square, 1.0, if crop { line.color } else { Color32::WHITE });
            painter.rect_stroke(square, 1.0, line, StrokeKind::Middle);
        }
        for knob in target.knobs(place.scale) {
            let side = 5.0;
            let points = vec![
                knob - vec2(0.0, side),
                knob + vec2(side, 0.0),
                knob + vec2(0.0, side),
                knob - vec2(side, 0.0),
            ];
            let gold = Color32::from_rgb(0xFF, 0xC8, 0x3D);
            painter.add(egui::Shape::convex_polygon(points, gold, line));
        }
    }

    fn caret(
        &self,
        ui: &Ui,
        kit: &mut Kit,
        deck: &Presentation,
        selection: &Selection,
        place: Place,
        has_caret: bool,
    ) {
        let Some(span) = selection.text else {
            return;
        };
        let Some(field) = field(ui.ctx(), &mut kit.fonts, deck, selection, place) else {
            return;
        };
        shade(ui.painter(), deck, selection, (span, &field), SELECTION);
        let Some(spot) = caret_spot(deck, selection, span, &field) else {
            return;
        };
        let turn = field.turn;
        let ends = [turn.apply(spot.left_top()), turn.apply(spot.left_bottom())];
        if !self.preedit.is_empty() {
            let (ink, paper) = (Color32::BLACK, Color32::WHITE);
            let height = spot.height();
            caret::composition(ui, ends[0], height, &self.preedit, ink, paper);
        } else if has_caret && caret::is_lit(ui) {
            // Контрастная подложка: цвет фона слайда заранее не известен.
            ui.painter()
                .line_segment(ends, Stroke::new(3.5, Color32::WHITE));
            ui.painter()
                .line_segment(ends, Stroke::new(1.75, Color32::BLACK));
        }
        if has_caret {
            let spot = Rect::from_two_pos(ends[0], ends[1]);
            ro_view_kit::anchor_ime(ui, ui.clip_rect(), spot);
        }
    }

    /// Заканчивает серию: следующая правка отменяется отдельно.
    pub(crate) fn settle(&mut self) {
        self.burst += 1;
    }
}

/// Вместо номера шага: эффект запускает щелчок по фигуре.
const TRIGGERED: usize = usize::MAX;

/// Номера щелчков, по которым движется каждая фигура.
fn steps(ui: &Ui, kit: &Kit, slide: &Slide, place: Place) {
    let mut numbers: Vec<(ro_slides::ShapeId, Vec<usize>)> = Vec::new();
    let mut count = 0;
    for effect in slide.effects.iter().filter(|effect| slide.plays(effect)) {
        let is_common = effect.trigger.is_none();
        if is_common && effect.start == ro_slides::Start::Click {
            count += 1;
        }
        // Эффект, который ждёт щелчка по фигуре, в общий порядок не входит.
        let step = if is_common { count } else { TRIGGERED };
        match numbers.iter_mut().find(|(shape, _)| *shape == effect.shape) {
            Some((_, known)) if known.last() != Some(&step) => known.push(step),
            Some(_) => {}
            None => numbers.push((effect.shape, vec![step])),
        }
    }
    for (shape, steps) in numbers {
        let Ok(shape) = slide.shape(shape) else {
            continue;
        };
        let target = place.target(shape);
        let texts = steps.iter().map(|step| match *step {
            TRIGGERED => "⚡".to_owned(),
            step => step.to_string(),
        });
        let texts: Vec<String> = texts.collect();
        let font = ro_view_kit::control_font(ui, 11.0);
        let ink = kit.colors.canvas;
        let galley = ui.painter().layout_no_wrap(texts.join(", "), font, ink);
        let corner = target.turn.apply(target.rect.left_top());
        let size = galley.size() + vec2(8.0, 4.0);
        let mark = Rect::from_min_size(corner - vec2(size.x + 4.0, 0.0), size);
        ui.painter().rect_filled(mark, 3.0, kit.colors.accent);
        ui.painter().galley(mark.min + vec2(4.0, 2.0), galley, ink);
    }
}

/// Значки нерешённых примечаний. Число — сколько в обсуждении высказываний.
fn discussions(ui: &Ui, kit: &Kit, slide: &Slide, place: Place) {
    let mut taken: Vec<Rect> = Vec::new();
    for comment in slide
        .comments
        .iter()
        .filter(|known| !known.thread.is_resolved)
    {
        let (x, y) = comment.place(slide);
        let screen = |value: i64| (value as f64 / EMU_PER_POINT as f64) as f32 * place.scale;
        let corner = place.origin + vec2(screen(x), screen(y));
        let font = ro_view_kit::control_font(ui, 11.0);
        let count = comment.thread.remarks().count().to_string();
        let galley = ui.painter().layout_no_wrap(count, font, Color32::BLACK);
        let size = galley.size() + vec2(10.0, 4.0);
        let mut mark = Rect::from_min_size(corner, size);
        // Значки одного места стоят в ряд.
        while taken.iter().any(|known| known.intersects(mark)) {
            mark = mark.translate(vec2(size.x + 2.0, 0.0));
        }
        taken.push(mark);
        let paper = Color32::from_rgb(0xFF, 0xD9, 0x66);
        ui.painter().rect_filled(mark, 6.0, paper);
        let line = Stroke::new(1.0, kit.colors.border);
        ui.painter()
            .rect_stroke(mark, 6.0, line, StrokeKind::Inside);
        ui.painter()
            .galley(mark.min + vec2(5.0, 2.0), galley, Color32::BLACK);
    }
}

/// Презентация с другим видом одного слайда.
fn with_slide(deck: &Presentation, slide: &Slide) -> Presentation {
    let mut output = deck.clone();
    // Неудача оставляет прежний вид: это только показ до конца движения.
    let _ = output.apply(&Operation::ReplaceSlide(Box::new(slide.clone())));
    output
}

/// Размер меняют у одной выбранной фигуры. Таблица почти всегда в правке
/// текста, поэтому её маркеры остаются и тогда.
pub(crate) fn has_handles(selection: &Selection, shape: &Shape) -> bool {
    let is_table = shape.kind == ShapeKind::Table;
    selection.others.is_empty() && (is_table || selection.text.is_none())
}

/// Маркеры размера: точка и сторона, которую она двигает.
pub(crate) fn handles(rect: Rect) -> Vec<(Pos2, (i8, i8))> {
    let sides = [-1_i8, 0, 1];
    let place = |side: i8, from: f32, to: f32| from + (to - from) * (f32::from(side) + 1.0) / 2.0;
    let mut output = Vec::with_capacity(8);
    for vertical in sides {
        for horizontal in sides {
            if (horizontal, vertical) != (0, 0) {
                let x = place(horizontal, rect.left(), rect.right());
                let y = place(vertical, rect.top(), rect.bottom());
                output.push((egui::pos2(x, y), (horizontal, vertical)));
            }
        }
    }
    output
}

pub(crate) fn current(session: &SlidesSession) -> Option<&Slide> {
    let model = session.model();
    let chosen = model.slide(session.selection().slide).ok();
    chosen.or(model.slides.first())
}

pub(crate) fn commit(
    session: &mut SlidesSession,
    transaction: SlidesTransaction,
    burst: Option<u64>,
) -> Result<(), EditError> {
    if transaction.operations.is_empty() {
        return Ok(());
    }
    match burst {
        Some(key) => session.commit_merging(transaction, ro_session::MergeKey(key)),
        None => session.commit(transaction),
    }
}

/// Новое место главной фигуры и такой же сдвиг остальных.
pub(crate) fn place_shapes(
    model: &Presentation,
    selection: &Selection,
    frame: Frame,
) -> Result<SlidesTransaction, EditError> {
    let shape = selection.shape.unwrap_or_default();
    let known = model.shape(selection.slide, shape)?.frame;
    let shift = (frame.x - known.x, frame.y - known.y);
    let mut edit = model.set_frame(selection.slide, shape, frame)?;
    let others = model.move_shapes(selection.slide, &selection.others, shift)?;
    edit.operations.extend(others.operations);
    Ok(edit.select(selection.clone()))
}

fn write_notes(session: &mut SlidesSession, slide: SlideId, text: &str) -> Result<(), EditError> {
    let selection = session.selection().clone();
    let edit = session.model().set_notes(slide, text)?.select(selection);
    // Набор заметок к одному слайду отменяется одним шагом.
    let key = (1 << 62) | u64::from(slide.0);
    commit(session, edit, Some(key))
}

pub(crate) fn empty(ui: &Ui, kit: &Kit, view: Vec2, corner: Pos2) {
    let text = kit.language.pick(
        "В презентации нет слайдов",
        "This presentation has no slides",
    );
    let font = ro_view_kit::control_font(ui, 16.0);
    let center = corner + view / 2.0;
    let align = egui::Align2::CENTER_CENTER;
    ui.painter()
        .text(center, align, text, font, kit.colors.weak);
}

/// Поле заметок. Возвращает новый текст, если его изменили.
fn show_notes(
    ui: &mut Ui,
    kit: &Kit,
    area: Rect,
    slide: SlideId,
    notes: &str,
    editable: bool,
) -> Option<String> {
    ui.painter().rect_filled(area, 0.0, kit.colors.panel);
    let line = Stroke::new(1.0, kit.colors.border);
    ui.painter().hline(area.x_range(), area.top(), line);
    let builder = egui::UiBuilder::new().max_rect(area.shrink2(vec2(12.0, 6.0)));
    let mut child = ui.new_child(builder);
    let title = kit.language.pick("Заметки", "Notes");
    child.label(egui::RichText::new(title).small().color(kit.colors.weak));
    let list = ScrollArea::vertical().id_salt("notes").auto_shrink(false);
    let mut text = notes.to_owned();
    let is_changed = list.show(&mut child, |ui| {
        if !editable {
            ui.label(notes);
            return false;
        }
        let hint = kit
            .language
            .pick("Что сказать на этом слайде", "What to say on this slide");
        let field = TextEdit::multiline(&mut text)
            .id_salt(("notes", slide.0))
            .frame(egui::Frame::NONE)
            .hint_text(hint)
            .desired_rows(2)
            .desired_width(f32::INFINITY);
        let response = ui.add(field);
        response.widget_info(|| {
            let mut info = egui::WidgetInfo::text_edit(true, notes, notes, hint);
            info.label = Some(title.to_owned());
            info
        });
        response.changed()
    });
    is_changed.inner.then_some(text)
}

/// Сведения для программ чтения с экрана.
fn describe(response: &Response, session: &SlidesSession, language: Language, editable: bool) {
    response.widget_info(|| {
        let selection = session.selection();
        let slide = current(session);
        let shape = selection.shape.and_then(|id| slide?.shape(id).ok());
        let page = match selection.slide.is_page() {
            true => page_name(session.model(), selection.slide, language),
            false => {
                let number = session.model().index_of(selection.slide).unwrap_or(0) + 1;
                tr!(language, "Слайд {number}", "Slide {number}")
            }
        };
        let place = selection.place().filter(|_| shape.is_some());
        let text = place.map_or(String::new(), |place| {
            let whole = session.model().whole(place).unwrap_or_default();
            session.model().selected_text(place, &whole)
        });
        let mut info = egui::WidgetInfo::text_edit(editable, &text, &text, "");
        let title = slide.map(Slide::title).unwrap_or_default();
        let cell = selection.cell.map_or(String::new(), |(row, column)| {
            let (row, column) = (row + 1, column + 1);
            tr!(
                language,
                ", строка {row}, столбец {column}",
                ", row {row}, column {column}"
            )
        });
        info.label = Some(match shape {
            Some(shape) => {
                let name = match shape.description.as_str() {
                    "" => &shape.name,
                    text => text,
                };
                format!("{page}, {name}{cell}")
            }
            None => format!("{page}. {title}"),
        });
        info
    });
}
