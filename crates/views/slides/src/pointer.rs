//! Выбор, перемещение, поворот и изменение размера фигур, выделение текста
//! указателем.

use crate::guides::Targets;
use egui::{CursorIcon, PointerButton, Pos2, Rect, Response, Ui};
use ro_i18n::Phrase;
use ro_scene::{Guide, resize};
use ro_slides::{
    EMU_PER_POINT, EditError, Frame, Selection, Shape, ShapeId, ShapeKind, Slide, SlidesSession,
    TextSpan,
};
use ro_view_kit::Kit;

use crate::grid::Grid;
use crate::paint::slide_points;
use crate::route::RouteDrag;
use crate::view::{
    Place, SlidesView, Target, commit, current, field, handles, has_handles, place_shapes,
};

/// Расстояние захвата маркера и границы фигуры в точках экрана.
const REACH: f32 = 7.0;
/// С клавишей Shift поворот идёт такими ступенями.
const STEP: f64 = 15.0;

/// За что взяли фигуру.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum Grip {
    Body,
    Side(i8, i8),
    Crop(i8, i8),
    Spinner,
    /// Точка изменения формы.
    Knob(usize),
    /// Правая граница столбца таблицы.
    Column(usize),
}

pub(crate) struct ShapeDrag {
    from: Pos2,
    pub start: Box<Shape>,
    pub now: Box<Shape>,
    grip: Grip,
    revision: ro_session::Revision,
    slide: ro_slides::SlideId,
    guides: Vec<Guide>,
    targets: Option<Box<Targets>>,
    /// Shift со щелчком меняет выделение, с перетаскиванием фиксирует ось.
    on_click: Option<Box<Selection>>,
    /// Щелчок без движения начинает правку текста.
    enters_text: bool,
    /// Фигуры, которые едут вместе с главной.
    pub others: Vec<ShapeId>,
}

impl ShapeDrag {
    pub fn shift(&self) -> (i64, i64) {
        let (start, now) = (&self.start.frame, &self.now.frame);
        (now.x - start.x, now.y - start.y)
    }
}

#[derive(Default)]
pub(crate) enum Drag {
    #[default]
    None,
    Shape(ShapeDrag),
    /// Узел пути движения.
    Route(RouteDrag),
    /// Выделение текста от неподвижного края.
    Text,
    /// Рамка, которая выделяет фигуры.
    Area {
        from: Pos2,
        to: Pos2,
    },
}

impl Drag {
    pub fn guides(&self) -> &[Guide] {
        match self {
            Drag::Shape(drag) => &drag.guides,
            _ => &[],
        }
    }
}

impl SlidesView {
    pub(crate) fn pointer(
        &mut self,
        ui: &Ui,
        kit: &mut Kit,
        session: &mut SlidesSession,
        response: &Response,
        place: Place,
        editable: bool,
    ) -> Result<(), EditError> {
        if editable && self.is_tracing(session) {
            return self.trace_pointer(ui, session, response, place);
        }
        if matches!(&self.drag,Drag::Shape(d) if matches!(d.grip,Grip::Crop(..)))
            && ui.input(|i| i.key_pressed(egui::Key::Escape))
        {
            self.drag = Drag::None;
            return Ok(());
        }
        if let Some(point) = response.hover_pos() {
            let icon = match editable && self.route_at(session, place, point).is_some() {
                true => CursorIcon::Grab,
                false => cursor(session, place, point, editable),
            };
            ui.ctx().set_cursor_icon(icon);
        }
        // Если нажатие и отпускание пришли вместе, egui уже сбросил
        // press_origin и не всегда выставляет dragged у холста.
        if editable
            && matches!(self.drag, Drag::None)
            && let Some((from, to, keys)) = quick_drag(ui, response)
        {
            response.request_focus();
            self.press(ui, kit, session, place, from, keys, editable);
            self.lead(ui, kit, session, place, to, keys);
            return self.release(ui, kit, session, place, to, editable);
        }
        let Some(point) = ro_view_kit::pointer_pos(ui, response) else {
            return Ok(());
        };
        let (pressed, keys) = ui.input(|input| (input.pointer.primary_pressed(), input.modifiers));
        // Быстрое касание приходит одним кадром, кнопка в нём уже отпущена.
        let pressed = pressed && response.is_pointer_button_down_on()
            || response.clicked() && matches!(self.drag, Drag::None);
        if response.secondary_clicked() {
            response.request_focus();
            self.aim(session, place, point);
        } else if pressed {
            response.request_focus();
            self.press(ui, kit, session, place, point, keys, editable);
        }
        if response.double_clicked() {
            self.enter(ui, kit, session, place, point, editable);
            self.widen(session, false);
        }
        if response.triple_clicked() {
            self.widen(session, true);
        }
        if response.dragged_by(PointerButton::Primary)
            || (response.drag_stopped()
                && matches!(&self.drag, Drag::Shape(d) if matches!(d.grip,Grip::Body|Grip::Crop(..))))
        {
            self.lead(ui, kit, session, place, point, keys);
        }
        if response.drag_stopped() || response.clicked() {
            return self.release(ui, kit, session, place, point, editable);
        }
        Ok(())
    }

    /// Правая кнопка выбирает фигуру под указателем, но не снимает выделение
    /// нескольких.
    fn aim(&mut self, session: &mut SlidesSession, place: Place, point: Pos2) {
        self.drag = Drag::None;
        let selection = session.selection().clone();
        let Some(slide) = current(session) else {
            return;
        };
        let next = match hit(slide, place, point) {
            Some(target) if selection.contains(target.shape.id) => return,
            Some(target) => Selection::shape(slide.id, target.shape.id),
            None => Selection::slide(slide.id),
        };
        session.select(next);
    }

    #[expect(clippy::too_many_arguments, reason = "все части одного нажатия")]
    fn press(
        &mut self,
        ui: &Ui,
        kit: &mut Kit,
        session: &mut SlidesSession,
        place: Place,
        point: Pos2,
        keys: egui::Modifiers,
        editable: bool,
    ) {
        self.preedit.clear();
        self.settle();
        self.goal = None;
        self.drag = Drag::None;
        if let Some(drag) = self.route_at(session, place, point).filter(|_| editable) {
            self.drag = Drag::Route(drag);
            return;
        }
        let selection = session.selection().clone();
        let Some(slide) = current(session) else {
            return;
        };
        let revision = session.revision();
        let start = |shape: &Shape, grip, enters_text, others: &[ShapeId]| {
            Drag::Shape(ShapeDrag {
                from: point,
                start: Box::new(shape.clone()),
                now: Box::new(shape.clone()),
                grip,
                revision,
                slide: slide.id,
                guides: Vec::new(),
                targets: None,
                on_click: (keys.shift && grip == Grip::Body)
                    .then(|| Box::new(selection.toggle(shape.id))),
                enters_text,
                others: others.to_vec(),
            })
        };
        let extends = keys.shift || keys.command;
        let chosen = selection.shape.and_then(|id| slide.shape(id).ok());
        if let Some(target) = chosen.map(|shape| place.target(shape)) {
            let is_single = selection.others.is_empty();
            // Границу столбца двигают и во время правки текста.
            if let Some(column) = column_edge(&target, point).filter(|_| editable && is_single) {
                self.drag = start(target.shape, Grip::Column(column), false, &[]);
                return;
            }
            let grip = grip(&target, place, point)
                .filter(|_| editable && has_handles(&selection, target.shape));
            if let Some(grip) = grip {
                let grip = match grip {
                    Grip::Side(x, y)
                        if keys.alt
                            && target.shape.kind == ShapeKind::Picture
                            && target.shape.track.is_none() =>
                    {
                        Grip::Crop(x, y)
                    }
                    other => other,
                };
                self.drag = start(target.shape, grip, false, &[]);
                return;
            }
            if selection.text.is_some() && contains(&target, point, -REACH * 0.5) {
                self.point(ui, kit, session, place, point, keys.shift);
                return;
            }
            let near = contains(&target, point, REACH * 0.5);
            if near && is_single && !extends {
                let shape = target.shape;
                self.drag = start(shape, Grip::Body, selection.text.is_none(), &[]);
                let only = Selection::shape(slide.id, shape.id);
                session.select(only);
                return;
            }
        }
        let hit = hit(slide, place, point);
        let next = match hit {
            Some(target) if keys.command || (extends && !editable) => {
                selection.toggle(target.shape.id)
            }
            Some(target) if selection.contains(target.shape.id) => {
                // Несколько фигур едут вместе. Щелчок оставит одну.
                let id = target.shape.id;
                let others: Vec<ShapeId> = selection
                    .all()
                    .into_iter()
                    .filter(|own| *own != id)
                    .collect();
                self.drag = start(target.shape, Grip::Body, false, &others);
                Selection {
                    slide: slide.id,
                    shape: Some(id),
                    others,
                    ..Selection::default()
                }
            }
            Some(target) => {
                let is_table = target.shape.kind == ShapeKind::Table;
                self.drag = start(target.shape, Grip::Body, is_table, &[]);
                Selection::shape(slide.id, target.shape.id)
            }
            None if extends => selection,
            None => {
                self.drag = Drag::Area {
                    from: point,
                    to: point,
                };
                Selection::slide(slide.id)
            }
        };
        session.select(next);
    }

    /// Узел пути под указателем. Пути видны, пока открыт список анимации.
    fn route_at(&self, session: &SlidesSession, place: Place, point: Pos2) -> Option<RouteDrag> {
        let slide = current(session).filter(|_| self.shows_steps)?;
        let page = slide_points(session.model());
        RouteDrag::grab(slide, session.selection(), place, page, point)
    }

    /// Ставит каретку под указателем и начинает выделение.
    fn point(
        &mut self,
        ui: &Ui,
        kit: &mut Kit,
        session: &mut SlidesSession,
        place: Place,
        point: Pos2,
        extend: bool,
    ) {
        let mut selection = session.selection().clone();
        if let Some(cell) = cell_at(ui, kit, session, place, point) {
            if selection.cell != Some(cell) {
                selection.text = None;
            }
            selection.cell = Some(cell);
        }
        let Some(own) = selection.place() else {
            return;
        };
        let deck = session.model();
        let text = deck.paragraphs(own).unwrap_or_default();
        let Some(field) = field(ui.ctx(), &mut kit.fonts, deck, &selection, place) else {
            return;
        };
        let local = field.turn.undo(point) - field.rect.min;
        let Some(caret) = field.body.place(local, text) else {
            return;
        };
        let span = match selection.text {
            Some(known) if extend => TextSpan {
                head: caret,
                ..known
            },
            _ => TextSpan::caret(caret),
        };
        self.drag = Drag::Text;
        selection.text = Some(span);
        session.select(selection);
    }

    /// Начинает правку текста под указателем.
    fn enter(
        &mut self,
        ui: &Ui,
        kit: &mut Kit,
        session: &mut SlidesSession,
        place: Place,
        point: Pos2,
        editable: bool,
    ) {
        if editable && session.selection().shape.is_some() {
            self.point(ui, kit, session, place, point, false);
            self.drag = Drag::None;
        }
    }

    /// Расширяет каретку до слова или до абзаца.
    fn widen(&mut self, session: &mut SlidesSession, whole: bool) {
        let mut selection = session.selection().clone();
        let (Some(place), Some(span)) = (selection.place(), selection.text) else {
            return;
        };
        let text = session.model().paragraphs(place).unwrap_or_default();
        let at = span.head;
        let Some(line) = text.get(at.paragraph).map(|line| line.text()) else {
            return;
        };
        let range = match whole {
            true => 0..line.len(),
            false => ro_text::word_at(&line, at.offset.min(line.len())),
        };
        selection.text = Some(TextSpan::within(at.paragraph, range));
        session.select(selection);
    }

    fn lead(
        &mut self,
        ui: &Ui,
        kit: &mut Kit,
        session: &mut SlidesSession,
        place: Place,
        point: Pos2,
        keys: egui::Modifiers,
    ) {
        let (width, height) = slide_points(session.model());
        match &mut self.drag {
            Drag::None => {}
            Drag::Route(drag) => {
                if let Some(slide) = current(session) {
                    drag.lead(slide, place, (width, height), point);
                }
            }
            Drag::Text => {
                let mut selection = session.selection().clone();
                let (Some(own), Some(span)) = (selection.place(), selection.text) else {
                    return;
                };
                let deck = session.model();
                let text = deck.paragraphs(own).unwrap_or_default();
                let field = field(ui.ctx(), &mut kit.fonts, deck, &selection, place);
                let head = field.and_then(|field| {
                    let local = field.turn.undo(point) - field.rect.min;
                    field.body.place(local, text)
                });
                if let Some(head) = head {
                    selection.text = Some(TextSpan { head, ..span });
                    session.select(selection);
                }
            }
            Drag::Area { from, to } => {
                *to = point;
                let area = Rect::from_two_pos(*from, *to);
                let Some(slide) = current(session) else {
                    return;
                };
                let inside = slide.shapes.iter().filter(|shape| {
                    let target = place.target(shape);
                    let mut corners = target.turn.corners(target.rect).into_iter();
                    corners.all(|corner| area.contains(corner))
                });
                let found = inside.map(|shape| shape.id).collect();
                let next = Selection::many(slide.id, found);
                session.select(next);
            }
            Drag::Shape(drag) => {
                let Some(slide) = current(session) else {
                    return;
                };
                drag.lead(slide, place, point, keys, (width, height));
            }
        }
    }

    fn release(
        &mut self,
        ui: &Ui,
        kit: &mut Kit,
        session: &mut SlidesSession,
        place: Place,
        point: Pos2,
        editable: bool,
    ) -> Result<(), EditError> {
        let drag = match std::mem::take(&mut self.drag) {
            Drag::Shape(drag) => drag,
            Drag::Route(drag) if editable => return drag.finish(session),
            _ => return Ok(()),
        };
        let selection = session.selection().clone();
        if drag.now == drag.start {
            if let Some(next) = drag.on_click {
                session.select(*next);
                return Ok(());
            }
            if drag.enters_text {
                self.enter(ui, kit, session, place, point, editable);
            } else if !drag.others.is_empty() && matches!(drag.grip, Grip::Body) {
                session.select(Selection::shape(selection.slide, drag.now.id));
            }
            return Ok(());
        }
        if !editable {
            return Ok(());
        }
        let model = session.model();
        if matches!(drag.grip, Grip::Crop(..)) {
            if drag.revision != session.revision()
                || selection.shape != Some(drag.now.id)
                || selection.slide != drag.slide
            {
                return Ok(());
            }
            let edit = model.crop_picture(selection.slide, drag.now.id, drag.now.crop.sides())?;
            return commit(session, edit.select(selection), None);
        }
        if let Some(table) = drag.now.table.as_ref()
            && drag.now.table != drag.start.table
        {
            let edit = model.resize_table(selection.slide, drag.now.id, drag.now.frame, table)?;
            return commit(session, edit.select(selection), None);
        }
        let edit = match drag.now.geometry == drag.start.geometry {
            true => place_shapes(model, &selection, drag.now.frame)?,
            false => {
                let label = Phrase::new("Форма", "Shape");
                let geometry = drag.now.geometry.clone();
                model.change_shape(selection.slide, drag.now.id, label, |shape| {
                    shape.geometry = geometry;
                })?
            }
        };
        commit(session, edit, None)
    }
}

impl ShapeDrag {
    fn lead(
        &mut self,
        slide: &Slide,
        place: Place,
        point: Pos2,
        keys: egui::Modifiers,
        (width, height): (f32, f32),
    ) {
        let delta = point - self.from;
        let start = self.start.frame;
        self.guides.clear();
        match self.grip {
            Grip::Body => {
                let lock = keys.shift.then_some(delta.x.abs() <= delta.y.abs());
                let dx = if lock == Some(true) {
                    0
                } else {
                    place.emu(delta.x)
                };
                let dy = if lock == Some(false) {
                    0
                } else {
                    place.emu(delta.y)
                };
                let moved = start.offset(dx, dy);
                if keys.alt {
                    self.now.frame = moved;
                    return;
                }
                let targets = self.targets.get_or_insert_with(|| {
                    Box::new(Targets::new(slide, self.start.id, start, &self.others))
                });
                let page = (f64::from(width), f64::from(height));
                let reach = f64::from(REACH / place.scale);
                let found = targets.adjust((dx, dy), page, reach, lock);
                let points = |value: f64| (value * EMU_PER_POINT as f64).round() as i64;
                self.now.frame = moved.offset(points(found.dx), points(found.dy));
                self.guides = found.guides;
            }
            Grip::Crop(x, y) => {
                use ro_slides::shapes::{CropFrame, CropRule};
                let rect = place.target(&self.start).rect;
                let frame = CropFrame {
                    size: [rect.width().into(), rect.height().into()],
                    rotation: start.rotation,
                    flips: start.flips,
                    crop: self.start.crop,
                };
                self.now.crop = frame
                    .drag(
                        (x, y),
                        [delta.x.into(), delta.y.into()],
                        CropRule::KeepFrame,
                    )
                    .unwrap_or(frame.crop);
            }
            Grip::Side(x, y) => {
                let target = place.target(&self.start);
                let local = target.turn.undo_vec(delta);
                // Изображение сохраняет пропорции, если тянут за угол.
                let is_picture = self.start.kind == ShapeKind::Picture && x != 0 && y != 0;
                let keeps = keys.shift != is_picture;
                let (dx, dy) = (place.emu(local.x), place.emu(local.y));
                let sized = resize(&start, (x, y), dx, dy, keeps);
                self.now.frame = turned_resize(&start, sized, target.turn.angle);
                if let Some(table) = &mut self.now.table {
                    let source = self.start.table.as_ref();
                    if let Some(source) = source {
                        table.clone_from(source);
                    }
                    table.stretch(self.now.frame.width, self.now.frame.height);
                }
            }
            Grip::Spinner => {
                let center = place.target(&self.start).rect.center();
                let away = point - center;
                let mut degrees = f64::from(away.y.atan2(away.x)).to_degrees() + 90.0;
                let step = if keys.shift { STEP } else { 1.0 };
                degrees = (degrees / step).round() * step;
                // Возле прямого угла поворот прилипает.
                let straight = (degrees / 90.0).round() * 90.0;
                if (degrees - straight).abs() < 3.0 && !keys.alt {
                    degrees = straight;
                }
                self.now.frame.rotation = (degrees.rem_euclid(360.0) * 60_000.0).round() as i64;
            }
            Grip::Column(index) => {
                let (Some(table), Some(source)) = (&mut self.now.table, &self.start.table) else {
                    return;
                };
                table.clone_from(source);
                // Столбец не уже двух миллиметров.
                const LEAST: i64 = 72_000;
                let mut shift = place.emu(delta.x).max(LEAST - source.widths[index]);
                if let Some(next) = source.widths.get(index + 1) {
                    shift = shift.min(next - LEAST);
                    table.widths[index + 1] = next - shift;
                }
                table.widths[index] = source.widths[index] + shift;
                self.now.frame.width = table.widths.iter().sum();
            }
            Grip::Knob(index) => {
                let target = place.target(&self.start);
                let size = target.rect.size() / place.scale;
                let to = target.local(point, place.scale);
                self.now.geometry =
                    self.start
                        .geometry
                        .adjusted(index, to, f64::from(size.x), f64::from(size.y));
            }
        }
    }
}

/// Противоположный край повёрнутой фигуры остаётся на месте.
fn turned_resize(start: &Frame, sized: Frame, angle: f32) -> Frame {
    let middle = |frame: &Frame| {
        let x = frame.x as f64 + frame.width as f64 / 2.0;
        (x, frame.y as f64 + frame.height as f64 / 2.0)
    };
    let ((x, y), (new_x, new_y)) = (middle(start), middle(&sized));
    let (sin, cos) = f64::from(angle).sin_cos();
    let (dx, dy) = (new_x - x, new_y - y);
    let center = (x + dx * cos - dy * sin, y + dx * sin + dy * cos);
    Frame {
        x: (center.0 - sized.width as f64 / 2.0).round() as i64,
        y: (center.1 - sized.height as f64 / 2.0).round() as i64,
        ..sized
    }
}

fn cursor(session: &SlidesSession, place: Place, point: Pos2, editable: bool) -> CursorIcon {
    let selection = session.selection();
    let Some(slide) = current(session) else {
        return CursorIcon::Default;
    };
    let chosen = selection.shape.and_then(|id| slide.shape(id).ok());
    if let Some(target) = chosen.map(|shape| place.target(shape)) {
        let is_alone = selection.others.is_empty() && editable;
        if is_alone && column_edge(&target, point).is_some() {
            return CursorIcon::ResizeColumn;
        }
        if editable
            && has_handles(selection, target.shape)
            && let Some(grip) = grip(&target, place, point)
        {
            return match grip {
                Grip::Spinner => CursorIcon::Grab,
                Grip::Crop(..) | Grip::Knob(_) => CursorIcon::Crosshair,
                Grip::Side(0, _) => CursorIcon::ResizeVertical,
                Grip::Side(_, 0) => CursorIcon::ResizeHorizontal,
                Grip::Side(x, y) if x == y => CursorIcon::ResizeNwSe,
                Grip::Side(..) => CursorIcon::ResizeNeSw,
                Grip::Body => CursorIcon::Move,
                Grip::Column(_) => CursorIcon::ResizeColumn,
            };
        }
        if selection.text.is_some() && contains(&target, point, -REACH * 0.5) {
            return CursorIcon::Text;
        }
    }
    match hit(slide, place, point) {
        Some(target) if editable && target.shape.kind == ShapeKind::Table => {
            match contains(&target, point, -REACH * 0.5) {
                true => CursorIcon::Text,
                false => CursorIcon::Move,
            }
        }
        Some(_) if editable => CursorIcon::Move,
        _ => CursorIcon::Default,
    }
}

/// Ячейка выбранной таблицы под точкой.
fn cell_at(
    ui: &Ui,
    kit: &mut Kit,
    session: &SlidesSession,
    place: Place,
    point: Pos2,
) -> Option<(usize, usize)> {
    let deck = session.model();
    let slide = current(session)?;
    let shape = slide.shape(session.selection().shape?).ok()?;
    let table = shape.table.as_ref()?;
    let target = place.target(shape);
    let mut shaper = crate::body::Shaper {
        ctx: ui.ctx(),
        fonts: &mut kit.fonts,
        theme: &deck.theme(slide),
        scale: place.scale,
        number: 0,
    };
    let grid = Grid::new(&mut shaper, deck, slide, table, target.rect.width());
    grid.hit(table, point - target.rect.min)
}

fn contains(target: &Target<'_>, point: Pos2, extra: f32) -> bool {
    // Линия и тонкая фигура тоже должны попадаться указателю.
    let rect = target.rect.expand(extra);
    rect.is_positive() && rect.contains(target.turn.undo(point))
}

/// Столбец, правая граница которого рядом с точкой.
fn column_edge(target: &Target<'_>, point: Pos2) -> Option<usize> {
    let table = target.shape.table.as_ref()?;
    let rect = target.rect;
    // У самых краёв таблицы важнее маркеры её размера.
    let inside = rect.shrink2(egui::vec2(-REACH * 0.5, REACH));
    if !inside.contains(point) {
        return None;
    }
    let total: i64 = table.widths.iter().sum::<i64>().max(1);
    let mut at = 0;
    let mut found = None;
    for (index, width) in table.widths.iter().enumerate() {
        at += width;
        let edge = rect.left() + at as f32 / total as f32 * rect.width();
        let is_middle = (point.y - rect.center().y).abs() <= REACH;
        let is_last = index + 1 == table.widths.len();
        // Середину правого края занимает маркер ширины всей таблицы.
        if (point.x - edge).abs() <= REACH * 0.5 && !(is_last && is_middle) {
            found = Some(index);
        }
    }
    found
}

fn grip(target: &Target<'_>, place: Place, point: Pos2) -> Option<Grip> {
    let near = |spot: Pos2| (point - spot).abs().max_elem() <= REACH;
    let mut knobs = target.knobs(place.scale).into_iter();
    if let Some(index) = knobs.position(near) {
        return Some(Grip::Knob(index));
    }
    if target.shape.kind != ShapeKind::Table && near(target.spinner()) {
        return Some(Grip::Spinner);
    }
    let local = target.turn.undo(point);
    let near = |place: Pos2| (local - place).abs().max_elem() <= REACH;
    let found = handles(target.rect)
        .into_iter()
        .filter(|(place, _)| near(*place));
    // У маленькой фигуры маркеры перекрываются, тогда важнее угол.
    found
        .max_by_key(|(_, (x, y))| x.abs() + y.abs())
        .map(|(_, (x, y))| Grip::Side(x, y))
}

/// Верхняя фигура под точкой.
fn hit<'a>(slide: &'a Slide, place: Place, point: Pos2) -> Option<Target<'a>> {
    let shapes = slide.shapes.iter().rev().map(|shape| place.target(shape));
    let mut found = shapes.filter(|target| {
        if target.shape.kind == ShapeKind::Line {
            return near_line(target, point);
        }
        let thin = target.rect.size().min_elem() < REACH;
        contains(target, point, if thin { REACH * 0.5 } else { 0.0 })
    });
    found.next()
}

/// Наклонную линию выбирают у самой линии, а не во всей её рамке.
fn near_line(target: &Target<'_>, point: Pos2) -> bool {
    let is_straight = target
        .shape
        .geometry
        .name()
        .is_some_and(|name| matches!(name, "line" | "straightConnector1"));
    if !is_straight {
        return contains(target, point, REACH * 0.5);
    }
    let rect = target.rect;
    let flips = target.shape.frame.flips;
    let (from, to) = match flips.0 == flips.1 {
        true => (rect.left_top(), rect.right_bottom()),
        false => (rect.left_bottom(), rect.right_top()),
    };
    let point = target.turn.undo(point);
    let along = to - from;
    let part = (point - from).dot(along) / along.length_sq().max(0.001);
    let near = from + along * part.clamp(0.0, 1.0);
    (point - near).length() <= REACH
}

/// Обрабатываем только один жест в пределах холста, не перехватывая
/// движения из меню и соседних панелей.
fn quick_drag(ui: &Ui, response: &Response) -> Option<(Pos2, Pos2, egui::Modifiers)> {
    let (from, to, keys) = ui.input(|input| {
        if !input.pointer.primary_pressed() || !input.pointer.primary_released() {
            return None;
        }
        let mut events = input.events.iter().filter_map(|event| match event {
            egui::Event::PointerButton {
                pos,
                button: PointerButton::Primary,
                pressed,
                modifiers,
            } => Some((*pos, *pressed, *modifiers)),
            _ => None,
        });
        let (from, true, keys) = events.next()? else {
            return None;
        };
        let (to, false, _) = events.next()? else {
            return None;
        };
        (events.next().is_none() && from.distance(to) > 6.).then_some((from, to, keys))
    })?;
    let canvas = response.interact_rect.intersect(ui.clip_rect());
    [from, to]
        .into_iter()
        .all(|p| canvas.contains(p) && ui.ctx().layer_id_at(p) == Some(ui.layer_id()))
        .then_some((from, to, keys))
}
