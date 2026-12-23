//! Пути движения на слайде: показ, правка узлов и рисование своего пути.

use egui::{Align2, Color32, CursorIcon, FontId, Pos2, Response, Shape as Drawing, Stroke, Ui};
use egui::{Vec2, vec2};
use ro_slides::{EditError, Route, Selection, ShapeId, Slide, SlideId, SlidesSession, Spot};
use ro_view_kit::{Input, Kit};

use crate::paint::slide_points;
use crate::pointer::Drag;
use crate::view::{Place, SlidesView, commit, current};

/// Расстояние захвата узла в точках экрана.
const REACH: f32 = 7.0;
/// Расстояние между точками линии, которую ведут указателем.
const STEP: f32 = 10.0;
/// Узлов, которые можно взять. Длинный чужой путь закрыл бы слайд.
const KNOTS: usize = 200;
const START: Color32 = Color32::from_rgb(0x2E, 0x9E, 0x4F);
const END: Color32 = Color32::from_rgb(0xD1, 0x3B, 0x3B);

/// Узел пути, который ведут указателем.
pub(crate) struct RouteDrag {
    effect: usize,
    knot: usize,
    start: Route,
    now: Route,
}

/// Путь, который рисуют для фигур.
pub(crate) struct Tracing {
    slide: SlideId,
    shapes: Vec<ShapeId>,
    points: Vec<Spot>,
    /// Линию вели указателем, а не ставили точками.
    is_drawn: bool,
}

/// Место пути на экране.
#[derive(Clone, Copy)]
struct Ground {
    center: Pos2,
    page: Vec2,
}

impl Ground {
    fn new(slide: &Slide, shape: ShapeId, place: Place, page: (f32, f32)) -> Option<Self> {
        let target = place.target(slide.shape(shape).ok()?);
        Some(Self {
            center: target.rect.center(),
            page: vec2(page.0, page.1) * place.scale,
        })
    }

    fn screen(&self, spot: Spot) -> Pos2 {
        self.center + vec2(spot.0 as f32, spot.1 as f32) * self.page
    }

    fn spot(&self, point: Pos2) -> Spot {
        let share = (point - self.center) / self.page.max(Vec2::splat(1.0));
        (f64::from(share.x), f64::from(share.y))
    }

    /// Узлы, которые можно двигать. Начало пути держит сама фигура.
    fn knots(&self, route: &Route) -> Vec<(usize, Pos2)> {
        let knots = route.knots().into_iter().take(KNOTS).enumerate();
        let knots = knots.map(|(at, spot)| (at, self.screen(spot)));
        let is_free = |at: &Pos2| at.distance(self.center) > REACH;
        knots.filter(|(_, at)| is_free(at)).collect()
    }
}

impl RouteDrag {
    /// Узел пути выбранной фигуры под указателем.
    pub fn grab(
        slide: &Slide,
        selection: &Selection,
        place: Place,
        page: (f32, f32),
        point: Pos2,
    ) -> Option<Self> {
        let shape = selection.shape.filter(|_| selection.text.is_none())?;
        let ground = Ground::new(slide, shape, place, page)?;
        let effects = slide.effects.iter().enumerate();
        let own = effects.filter(|(_, effect)| effect.shape == shape && slide.plays(effect));
        own.filter_map(|(at, effect)| Some((at, effect.route()?)))
            .find_map(|(effect, route)| {
                let mut knots = ground.knots(&route).into_iter().rev();
                let (knot, _) = knots.find(|(_, at)| at.distance(point) <= REACH)?;
                Some(Self {
                    effect,
                    knot,
                    now: route.clone(),
                    start: route,
                })
            })
    }

    pub fn lead(&mut self, slide: &Slide, place: Place, page: (f32, f32), point: Pos2) {
        let shape = slide.effects.get(self.effect).map(|effect| effect.shape);
        let ground = shape.and_then(|shape| Ground::new(slide, shape, place, page));
        if let Some(ground) = ground {
            self.now = self.start.moved(self.knot, ground.spot(point));
        }
    }

    pub fn finish(self, session: &mut SlidesSession) -> Result<(), EditError> {
        if self.now == self.start {
            return Ok(());
        }
        let selection = session.selection().clone();
        let edit = session
            .model()
            .change_effect(selection.slide, self.effect, |effect| {
                effect.set_route(&self.now);
            })?;
        commit(session, edit.select(selection), None)
    }
}

impl SlidesView {
    /// Начинает рисование пути для этих фигур.
    pub fn trace(&mut self, slide: SlideId, shapes: Vec<ShapeId>) {
        self.leave_slide();
        self.sorter.takes_focus = true;
        self.tracing = Some(Tracing {
            slide,
            shapes,
            points: Vec::new(),
            is_drawn: false,
        });
    }

    /// Рисует ли пользователь путь на этом слайде.
    pub(crate) fn is_tracing(&mut self, session: &SlidesSession) -> bool {
        let slide = current(session);
        let is_alive = |own: &mut Tracing| {
            slide.is_some_and(|slide| {
                let mut shapes = own.shapes.iter();
                slide.id == own.slide && shapes.all(|shape| slide.shape(*shape).is_ok())
            })
        };
        self.tracing.take_if(|own| !is_alive(own));
        self.tracing.is_some()
    }

    /// Щелчок ставит точку, движение с нажатой кнопкой ведёт линию.
    pub(crate) fn trace_pointer(
        &mut self,
        ui: &Ui,
        session: &mut SlidesSession,
        response: &Response,
        place: Place,
    ) -> Result<(), EditError> {
        if response.hovered() {
            ui.ctx().set_cursor_icon(CursorIcon::Crosshair);
        }
        if response.is_pointer_button_down_on() || response.clicked() {
            response.request_focus();
        }
        if response.double_clicked() {
            return self.finish_trace(session);
        }
        let page = slide_points(session.model());
        let ground = current(session)
            .zip(self.tracing.as_ref())
            .and_then(|(slide, tracing)| Ground::new(slide, *tracing.shapes.first()?, place, page));
        let point = ro_view_kit::pointer_pos(ui, response);
        if let (Some(ground), Some(point), Some(tracing)) = (ground, point, &mut self.tracing) {
            let is_led = response.dragged_by(egui::PointerButton::Primary);
            let last = tracing.points.last().map(|spot| ground.screen(*spot));
            let is_far = last.unwrap_or(ground.center).distance(point) >= STEP;
            if response.clicked() || is_led && is_far {
                tracing.points.push(ground.spot(point));
                tracing.is_drawn |= is_led;
            }
        }
        if response.drag_stopped() {
            return self.finish_trace(session);
        }
        Ok(())
    }

    pub(crate) fn trace_input(
        &mut self,
        session: &mut SlidesSession,
        input: &Input,
    ) -> Result<(), EditError> {
        match input {
            Input::Escape => self.tracing = None,
            Input::Enter { .. } => return self.finish_trace(session),
            Input::Backspace { .. } => {
                if let Some(tracing) = &mut self.tracing {
                    tracing.points.pop();
                }
            }
            _ => {}
        }
        Ok(())
    }

    fn finish_trace(&mut self, session: &mut SlidesSession) -> Result<(), EditError> {
        let Some(tracing) = self.tracing.take() else {
            return Ok(());
        };
        let Some(route) = Route::through(&tracing.points, tracing.is_drawn) else {
            return Ok(());
        };
        let model = session.model();
        let edit = model.add_route(tracing.slide, &tracing.shapes, &route)?;
        commit(session, edit, None)
    }

    /// Пути фигур слайда. У выбранной видны узлы.
    pub(crate) fn routes(
        &self,
        ui: &Ui,
        kit: &Kit,
        slide: &Slide,
        selection: &Selection,
        place: Place,
        page: (f32, f32),
    ) {
        let painter = ui.painter();
        for (index, effect) in slide.effects.iter().enumerate() {
            if !slide.plays(effect) {
                continue;
            }
            let led = match &self.drag {
                Drag::Route(drag) if drag.effect == index => Some(drag.now.clone()),
                _ => None,
            };
            let ground = Ground::new(slide, effect.shape, place, page);
            let (Some(route), Some(ground)) = (led.or_else(|| effect.route()), ground) else {
                continue;
            };
            let is_chosen = selection.contains(effect.shape);
            let color = match is_chosen {
                true => kit.colors.accent,
                false => kit.colors.border,
            };
            let points = route.points().into_iter();
            let points: Vec<Pos2> = points.map(|spot| ground.screen(spot)).collect();
            let line = Stroke::new(1.5, color);
            painter.extend(Drawing::dashed_line(&points, line, 5.0, 3.0));
            let edge = Stroke::new(1.0, Color32::WHITE);
            if selection.shape == Some(effect.shape) {
                for (_, at) in ground.knots(&route) {
                    painter.circle(at, 4.0, Color32::WHITE, line);
                }
            }
            if let (Some(first), Some(last)) = (points.first(), points.last()) {
                painter.circle(*last, 4.5, END, edge);
                painter.circle(*first, 4.5, START, edge);
            }
        }
    }

    /// Путь, который рисуют сейчас, и подсказка.
    pub(crate) fn traced(&self, ui: &Ui, kit: &Kit, slide: &Slide, place: Place, page: (f32, f32)) {
        let Some(tracing) = &self.tracing else {
            return;
        };
        let painter = ui.painter();
        let shape = tracing.shapes.first();
        let ground = shape.and_then(|shape| Ground::new(slide, *shape, place, page));
        if let Some(ground) = ground {
            let spots = tracing.points.iter().map(|spot| ground.screen(*spot));
            let mut points: Vec<Pos2> = std::iter::once(ground.center).chain(spots).collect();
            points.extend(ui.input(|input| input.pointer.hover_pos()));
            painter.add(Drawing::line(points, Stroke::new(2.0, kit.colors.accent)));
            painter.circle_filled(ground.center, 4.5, START);
        }
        let hint = kit.language.pick(
            "Щёлкайте, чтобы ставить точки, или ведите линию. Двойной щелчок или Enter — готово, Esc — отмена.",
            "Click to add points or drag to draw. Double-click or Enter to finish, Esc to cancel.",
        );
        let font = FontId::proportional(13.0);
        let galley = painter.layout_no_wrap(hint.to_owned(), font, kit.colors.canvas);
        let at = ui.clip_rect().center_top() + vec2(0.0, 10.0);
        let area = Align2::CENTER_TOP.anchor_size(at, galley.size() + vec2(16.0, 8.0));
        painter.rect_filled(area, 4.0, kit.colors.accent);
        painter.galley(area.min + vec2(8.0, 4.0), galley, kit.colors.canvas);
    }
}
