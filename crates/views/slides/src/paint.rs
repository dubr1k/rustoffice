//! Отрисовка слайда. Цвета берутся из файла и не зависят от темы окна.

use egui::epaint::{ClippedShape, TextShape};
use egui::layers::ShapeIdx;
use egui::{
    Align2, Color32, Context, FontId, Painter, Pos2, Rect, Shape as Drawing, Stroke, StrokeKind,
    Vec2, pos2, vec2,
};
use ro_i18n::Language;
use ro_motion::Tint;
use ro_scene::{Placed, Rect as Area, place};
use ro_slides::shapes::{Color, Fill, Geometry, Look, Slot, Theme};
use ro_slides::{Flow, Placeholder, Presentation, Shape, ShapeId, ShapeKind, Slide};
use ro_view_kit::{
    Figure, Fonts, Picture, Pictures, Proof, Vectors, chart_number, paint_chart, paint_picture, rgb,
};

use crate::body::{Body, Shaper, Text};
use crate::film::Still;
use crate::grid::Grid;
use crate::letters;
use crate::pose::Pose;
use crate::solid::{self, Stand};
use crate::turn::Turn;

const SHADE: Color32 = Color32::from_rgb(0xEE, 0xEE, 0xEB);
const LINE: Color32 = Color32::from_rgb(0x8A, 0x8D, 0x91);
const INK: Color32 = Color32::from_rgb(0x3C, 0x3F, 0x43);

/// Вид фигуры в этот миг показа. `None` — фигуры сейчас нет.
pub(crate) type Posing<'a> = &'a dyn Fn(&Shape) -> Option<Pose>;

pub(crate) struct Artist<'a, 'r> {
    pub ctx: &'a Context,
    pub painter: Painter,
    pub fonts: &'a mut Fonts,
    pub pictures: &'a mut Pictures,
    pub vectors: &'a mut Vectors,
    pub resource: &'a dyn Fn(&str) -> Option<&'r [u8]>,
    /// Презентация: в ней лежат файлы, которых ещё нет на диске.
    pub deck: &'a Presentation,
    pub language: Language,
    /// Левый верхний угол слайда.
    pub origin: Pos2,
    /// Точек экрана в пункте.
    pub scale: f32,
    /// Показывать подсказки пустых заполнителей и границы пустых фигур.
    pub is_editing: bool,
    /// Подчёркивает ошибки правописания. Нужна только на холсте редактора.
    pub proof: Option<&'a Proof>,
    /// Фигура, текст которой правят: каретка требует плоского рисунка.
    pub flat: Option<ShapeId>,
    /// Анимация показа. Без неё фигуры стоят на своих местах.
    pub pose: Option<Posing<'a>>,
    /// Непрозрачность фигур слайда при переходе.
    pub opacity: f32,
    /// Непрозрачность фона вместе с фигурами макета.
    pub paper: f32,
}

/// Размер слайда в пунктах.
pub(crate) fn slide_points(show: &Presentation) -> (f32, f32) {
    let points = |emu: i64| (emu as f64 / ro_slides::EMU_PER_POINT as f64).max(1.0) as f32;
    (points(show.width), points(show.height))
}

pub(crate) fn to_screen(origin: Pos2, scale: f32, area: &Area) -> Rect {
    let corner = origin + vec2(area.x as f32, area.y as f32) * scale;
    Rect::from_min_size(corner, vec2(area.width as f32, area.height as f32) * scale)
}

/// Место текста фигуры: внутри контура и с поворотом строк.
pub(crate) fn text_area(shape: &Shape, rect: Rect, turn: Turn, scale: f32) -> (Rect, Turn) {
    let mut area = rect;
    if !shape.geometry.is_rectangle() && shape.kind == ShapeKind::Figure && scale > 0.0 {
        let size = rect.size() / scale;
        let outline = shape.geometry.outline(f64::from(size.x), f64::from(size.y));
        let [left, top, right, bottom] = outline.text.map(|side| side as f32 * scale);
        area = Rect::from_min_max(rect.min + vec2(left, top), rect.min + vec2(right, bottom));
    }
    // Отражённая сверху вниз фигура показывает текст вверх ногами.
    let mut angle = if shape.frame.flips.1 { 180.0_f32 } else { 0.0 };
    let middle = turn.apply(area.center());
    if shape.flow != Flow::Horizontal {
        angle += if shape.flow == Flow::Down {
            90.0
        } else {
            -90.0
        };
        area = Rect::from_center_size(area.center(), vec2(area.height(), area.width()));
    }
    let area = Rect::from_center_size(middle, area.size());
    let turn = Turn {
        center: middle,
        angle: turn.angle + angle.to_radians(),
    };
    (area, turn)
}

impl Artist<'_, '_> {
    pub fn slide(&mut self, show: &Presentation, slide: &Slide) {
        let (width, height) = slide_points(show);
        let page = Rect::from_min_size(self.origin, vec2(width, height) * self.scale);
        let theme = &*show.theme(slide);
        self.background(show, slide, theme, page);
        let outer = self.painter.clone();
        if !self.is_editing {
            // При правке видны и фигуры, выступающие за слайд.
            self.painter.shrink_clip_rect(page);
        }
        let pose = self.pose.take();
        for shape in show.backdrop(slide) {
            for placed in place(std::slice::from_ref(shape)) {
                self.shape(show, slide, theme, &placed, &Pose::faded(self.paper));
            }
        }
        for placed in place(&slide.shapes) {
            let own = match pose {
                Some(pose) => pose(placed.owner),
                None => Some(Pose::default()),
            };
            if let Some(own) = own {
                self.shape(show, slide, theme, &placed, &own);
            }
        }
        self.pose = pose;
        self.painter = outer;
    }

    fn background(&mut self, show: &Presentation, slide: &Slide, theme: &Theme, page: Rect) {
        let white = Color32::WHITE.gamma_multiply(self.paper);
        let Some(known) = show.background(slide) else {
            self.painter.rect_filled(page, 0.0, white);
            return;
        };
        match &known.fill {
            Fill::Solid(color) => {
                let [r, g, b, a] = color.resolve(theme);
                if a < 255 {
                    self.painter.rect_filled(page, 0.0, white);
                }
                let color = Color32::from_rgba_unmultiplied(r, g, b, a);
                self.painter
                    .rect_filled(page, 0.0, color.gamma_multiply(self.paper));
            }
            fill => {
                self.painter.rect_filled(page, 0.0, white);
                let look = Look {
                    fill: fill.clone(),
                    ..Look::default()
                };
                let turn = Turn::new(page.center(), 0.0);
                let geometry = Geometry::default();
                self.figure(
                    &geometry,
                    &look,
                    theme,
                    page,
                    turn,
                    (false, false),
                    self.paper,
                );
            }
        }
    }

    /// Рисует контур, заливку и тень. Изображение в прямоугольнике обходится
    /// без растра.
    #[expect(clippy::too_many_arguments, reason = "одна фигура целиком")]
    pub(crate) fn figure(
        &mut self,
        geometry: &Geometry,
        look: &Look,
        theme: &Theme,
        rect: Rect,
        turn: Turn,
        flips: (bool, bool),
        opacity: f32,
    ) {
        if look.is_empty() {
            return;
        }
        let opacity = opacity * self.opacity;
        let mut picture = None;
        if let Fill::Picture {
            resource,
            crop,
            is_tiled,
            tone,
        } = &look.fill
        {
            let (deck, file) = (self.deck, self.resource);
            let bytes = |name: &str| deck.resource(name).or_else(|| file(name));
            let is_plain = !is_tiled && !look.needs_raster() && tone.duotone.is_none();
            if geometry.is_rectangle() && is_plain {
                let found = self
                    .pictures
                    .corrected(self.ctx, resource, tone.correction, || bytes(resource));
                if let Picture::Ready(texture) = found {
                    let part = visible(*crop);
                    let own = opacity * tone.opacity as f32 / 100_000.0;
                    paint_picture(
                        &self.painter,
                        &texture,
                        (rect, part),
                        turn.angle,
                        flips,
                        own,
                    );
                }
                let rest = Look {
                    fill: Fill::None,
                    ..look.clone()
                };
                let figure = Figure {
                    geometry,
                    look: &rest,
                    theme,
                    size: points(rect, self.scale),
                    flips,
                    scale: self.scale,
                    picture: None,
                };
                self.vectors
                    .paint(&self.painter, &figure, rect, turn.angle, opacity);
                return;
            }
            let pixels = self.pictures.pixels(self.ctx, resource, || bytes(resource));
            picture = pixels.map(|pixels| (resource.as_str(), pixels));
        }
        let figure = Figure {
            geometry,
            look,
            theme,
            size: points(rect, self.scale),
            flips,
            scale: self.scale,
            picture,
        };
        self.vectors
            .paint(&self.painter, &figure, rect, turn.angle, opacity);
    }

    fn shape(
        &mut self,
        show: &Presentation,
        slide: &Slide,
        theme: &Theme,
        placed: &Placed<'_>,
        pose: &Pose,
    ) {
        if pose.opacity <= 0.0 {
            return;
        }
        let mut rect = to_screen(self.origin, self.scale, &placed.rect);
        let mut degrees = placed.rotation;
        let whole = Area::of(&placed.owner.frame);
        let home = to_screen(self.origin, self.scale, &whole);
        let mut now = home;
        if !pose.is_plain() {
            let (width, height) = slide_points(show);
            // Анимация группы двигает её целиком вокруг общей середины.
            let shift = pose.shift * vec2(width, height) * self.scale;
            let middle = home.center();
            let turn = Turn::new(middle, f64::from(pose.turn));
            let center = turn.apply(middle + (rect.center() - middle) * pose.scale) + shift;
            // Отрицательный размер встречается на полпути переворота.
            let grown = pose.scale.abs();
            rect = Rect::from_center_size(center, rect.size() * grown);
            now = Rect::from_center_size(middle + shift, home.size() * grown);
            degrees += f64::from(pose.turn);
        }
        // Фигура макета без рамки в PowerPoint не видна.
        if placed.rect.width <= 0.0 && placed.rect.height <= 0.0 {
            return;
        }
        let turn = Turn::new(rect.center(), degrees);
        // Тень и выноски выходят за рамку, поэтому запас с размер фигуры.
        let near = rect.expand(rect.size().max_elem() + 64.0);
        if !near.intersects(self.painter.clip_rect()) || rect.width().is_nan() {
            return;
        }
        let start = self.mark();
        let is_flat = self.flat == Some(placed.shape.id);
        match solid::view(placed.shape).filter(|_| !is_flat) {
            Some(view) => {
                let stand = Stand { view, rect, turn };
                self.solid(show, slide, theme, placed, &stand, pose);
            }
            None => self.content(show, slide, theme, placed, (rect, turn), pose),
        }
        if let Some(clips) = pose.clips(home, now) {
            self.split(start, &clips);
        }
    }

    /// Место в списке рисования, с которого начнётся следующая фигура.
    pub fn mark(&self) -> ShapeIdx {
        let layer = self.painter.layer_id();
        self.ctx
            .graphics_mut(|layers| layers.entry(layer).next_idx())
    }

    /// Оставляет от нарисованного после `start` только части внутри рамок.
    pub fn split(&self, start: ShapeIdx, clips: &[Rect]) {
        let layer = self.painter.layer_id();
        let drawn: Vec<ClippedShape> = self.ctx.graphics_mut(|layers| {
            let list = layers.entry(layer);
            let drawn: Vec<ClippedShape> = list.all_entries().skip(start.0).cloned().collect();
            for at in start.0..start.0 + drawn.len() {
                list.reset_shape(ShapeIdx(at));
            }
            drawn
        });
        for clip in clips {
            for own in &drawn {
                let clip = own.clip_rect.intersect(*clip);
                if clip.is_positive() {
                    self.painter.with_clip_rect(clip).add(own.shape.clone());
                }
            }
        }
    }

    pub(crate) fn content(
        &mut self,
        show: &Presentation,
        slide: &Slide,
        theme: &Theme,
        placed: &Placed<'_>,
        (rect, turn): (Rect, Turn),
        pose: &Pose,
    ) {
        let shape = placed.shape;
        let opacity = pose.opacity;
        let own;
        let look = match (&pose.fill, &pose.line) {
            (None, None) => &shape.look,
            (fill, line) => {
                let mut look = shape.look.clone();
                tint(&mut look.fill, fill, theme);
                tint(&mut look.line.fill, line, theme);
                own = look;
                &own
            }
        };
        // Фон фигуры иногда появляется отдельно от её текста.
        let (back, back_turn, faded) = match &pose.background {
            None => (rect, turn, opacity),
            Some(None) => (rect, turn, 0.0),
            Some(Some(own)) => {
                let (width, height) = slide_points(show);
                let shift = own.shift * vec2(width, height) * self.scale;
                let back = Rect::from_center_size(rect.center(), rect.size() * own.scale.abs());
                let turn = Turn {
                    center: turn.center + shift,
                    angle: turn.angle + own.turn.to_radians(),
                };
                (back.translate(shift), turn, opacity * own.opacity)
            }
        };
        let start = self.mark();
        match shape.kind {
            ShapeKind::Picture if pose.film.is_some() => {
                let whole = Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0));
                let opacity = faded * self.opacity;
                if let Some(Still(film)) = &pose.film {
                    let place = (back, whole);
                    paint_picture(
                        &self.painter,
                        film,
                        place,
                        back_turn.angle,
                        placed.flips,
                        opacity,
                    );
                }
            }
            ShapeKind::Picture => {
                self.figure(
                    &shape.geometry,
                    &self.picture_look(shape),
                    theme,
                    back,
                    back_turn,
                    placed.flips,
                    faded,
                );
                let name = shape.resource.as_deref().unwrap_or_default();
                let (deck, file) = (self.deck, self.resource);
                let bytes = |name: &str| deck.resource(name).or_else(|| file(name));
                match self
                    .pictures
                    .corrected(self.ctx, name, shape.tone.correction, || bytes(name))
                {
                    Picture::Ready(_) => {}
                    Picture::Loading => {
                        self.painter.add(turn.filled(rect, SHADE));
                    }
                    Picture::Unsupported => self.missing(rect, &shape.name),
                }
            }
            ShapeKind::Group => {}
            _ => self.figure(
                &shape.geometry,
                look,
                theme,
                back,
                back_turn,
                placed.flips,
                faded,
            ),
        }
        if let Some(Some(own)) = &pose.background
            && let Some(clips) = own.clips(rect, back)
        {
            self.split(start, &clips);
        }
        match shape.kind {
            ShapeKind::Chart => match &shape.chart {
                Some(chart) => {
                    let language = self.language;
                    let number = |value: f64| chart_number(value, language);
                    paint_chart(&self.painter, rect, self.scale, chart, &number);
                }
                None => self.missing(rect, &shape.name),
            },
            ShapeKind::Table => match &shape.table {
                Some(table) => {
                    let mut painter = self.painter.clone();
                    painter.multiply_opacity(opacity * self.opacity);
                    let mut shaper = self.shaper(theme);
                    let grid = Grid::new(&mut shaper, show, slide, table, rect.width());
                    grid.paint(&painter, &mut shaper, shape, rect.min);
                }
                None => self.missing(rect, &shape.name),
            },
            // Пустое место на показе скрыло бы от докладчика потерю.
            ShapeKind::Diagram | ShapeKind::Unknown
                if shape.preview.is_none() && shape.text.is_none() =>
            {
                self.missing(rect, &shape.name);
            }
            _ => {}
        }
        if let Some(text) = Text::of(shape) {
            let (area, turn) = text_area(shape, rect, turn, self.scale);
            // Группа сжимает фигуры, но не кегль: так делает и PowerPoint.
            let grown = pose.scale.min_elem().abs().max(0.001);
            let number = show.index_of(slide.id).map_or(0, |index| index + 1);
            let mut shaper = self.shaper(theme);
            shaper.scale *= grown;
            shaper.number = number;
            let body = shaper.body(&text, area.size());
            let page = Vec2::from(slide_points(show)) * self.scale;
            self.text(&body, area, turn, pose, theme, page);
        }
        self.prompt(show, slide, shape, rect);
    }

    fn picture_look(&self, shape: &Shape) -> Look {
        Look {
            fill: Fill::Picture {
                resource: shape.resource.clone().unwrap_or_default(),
                crop: shape.crop,
                is_tiled: false,
                tone: shape.tone.clone(),
            },
            ..shape.look.clone()
        }
    }

    fn shaper<'s>(&'s mut self, theme: &'s Theme) -> Shaper<'s> {
        Shaper {
            ctx: self.ctx,
            fonts: self.fonts,
            theme,
            scale: self.scale,
            number: 0,
        }
    }

    fn text(&self, body: &Body, rect: Rect, turn: Turn, pose: &Pose, theme: &Theme, page: Vec2) {
        let blend = |(color, share): &(Color, f64)| {
            let from = theme.color(Slot::Text1);
            rgb(mixed(from, color.opaque(theme), *share as f32))
        };
        for (index, line) in body.lines.iter().enumerate() {
            let own = match pose.paragraphs.get(&index) {
                Some(None) => continue,
                Some(Some(own)) => Some(own),
                None => None,
            };
            let opacity = own.map_or(1.0, |own| own.opacity) * pose.opacity * self.opacity;
            if opacity <= 0.0 {
                continue;
            }
            let shift = own.map_or(Vec2::ZERO, |own| own.shift * page);
            let tinted = own.and_then(|own| own.text.as_ref()).or(pose.text.as_ref());
            let color = tinted.map(blend);
            let start = self.mark();
            let draw = |galley: &std::sync::Arc<egui::Galley>,
                        corner: Vec2,
                        shift: Vec2,
                        opacity: f32,
                        color: Option<Color32>| {
                let at = turn.apply(rect.min + corner) + shift;
                let mut shape = TextShape::new(at, galley.clone(), Color32::BLACK)
                    .with_angle(turn.angle)
                    .with_opacity_factor(opacity);
                if let Some(color) = color {
                    shape = shape.with_override_text_color(color);
                }
                self.painter.add(shape);
            };
            // Повёрнутый текст не подчёркивается: волна легла бы мимо строки.
            if let Some(proof) = self.proof.filter(|_| turn.angle == 0.0) {
                let text = line.galley.text();
                let symbol = |offset| text[..offset].chars().count();
                let at = turn.apply(rect.min + line.corner) + shift;
                proof.mark(&self.painter, &line.galley, at, text, symbol);
            }
            let mut is_begun = true;
            match pose.pieces.get(&index) {
                None => draw(&line.galley, line.corner, shift, opacity, color),
                Some(pieces) => {
                    // Маркер списка выходит вместе с первой видимой частью.
                    is_begun = pieces.iter().any(|(_, own)| own.is_some());
                    for (range, own) in pieces {
                        let Some(own) = own else { continue };
                        let Some((galley, area)) = letters::piece(&line.galley, range, own) else {
                            continue;
                        };
                        let start = self.mark();
                        let shift = shift + own.shift * page;
                        let color = own.text.as_ref().map(blend).or(color);
                        draw(&galley, line.corner, shift, opacity * own.opacity, color);
                        let home = area.translate(rect.min.to_vec2() + line.corner);
                        if let Some(clips) = own.clips(home, home.translate(shift)) {
                            self.split(start, &clips);
                        }
                    }
                }
            }
            if let Some((label, corner)) = line.label.as_ref().filter(|_| is_begun) {
                draw(label, *corner, shift, opacity, color);
            }
            let height = line.galley.size().y;
            let top = rect.top() + line.corner.y;
            let home = Rect::from_x_y_ranges(rect.x_range(), top..=top + height);
            let clips = own.and_then(|own| own.clips(home, home.translate(shift)));
            if let Some(clips) = clips {
                self.split(start, &clips);
            }
        }
    }

    /// Содержимое, которое не рисуется. В файле оно сохраняется.
    fn missing(&self, rect: Rect, name: &str) {
        self.painter.rect_filled(rect, 0.0, SHADE);
        let border = Stroke::new(1.0, LINE);
        self.painter
            .rect_stroke(rect, 0.0, border, StrokeKind::Inside);
        let font = FontId::proportional((10.0 * self.scale).max(4.0));
        let width = (rect.width() - 6.0).max(1.0);
        let galley = self.painter.layout(name.to_owned(), font, INK, width);
        if galley.size().y <= rect.height() {
            let corner = rect.center() - galley.size() / 2.0;
            self.painter.galley(corner, galley, INK);
        }
    }

    fn prompt(&self, show: &Presentation, slide: &Slide, shape: &Shape, rect: Rect) {
        let is_empty = shape.text.is_some() && shape.plain_text().is_empty();
        let has_outline = !shape.look.is_empty();
        if !self.is_editing || !is_empty || has_outline {
            return;
        }
        for pair in Turn::new(rect.center(), 0.0).corners(rect).windows(2) {
            let dashes = Drawing::dashed_line(pair, Stroke::new(1.0, LINE), 4.0, 3.0);
            self.painter.extend(dashes);
        }
        let left = [rect.left_bottom(), rect.left_top()];
        let dashes = Drawing::dashed_line(&left, Stroke::new(1.0, LINE), 4.0, 3.0);
        self.painter.extend(dashes);
        let Some(kind) = shape.placeholder() else {
            return;
        };
        let language = self.language;
        let is_picture = shape
            .holder
            .as_ref()
            .is_some_and(|key| key.kind.as_deref() == Some("pic"));
        let text = match kind {
            _ if is_picture => language.pick("Рисунок", "Picture"),
            Placeholder::Title => language.pick("Заголовок слайда", "Slide title"),
            Placeholder::Subtitle => language.pick("Подзаголовок", "Subtitle"),
            Placeholder::Body | Placeholder::Other => language.pick("Текст слайда", "Slide text"),
            Placeholder::Footer => language.pick("Нижний колонтитул", "Footer"),
            Placeholder::Date => language.pick("Дата", "Date"),
            Placeholder::SlideNumber => language.pick("Номер", "Number"),
        };
        // Цвет подсказки выбирается по фону: на тёмном серый не виден.
        let theme = &*show.theme(slide);
        let tone = show
            .background(slide)
            .map_or([255; 3], |known| known.tone(theme));
        let light = tone.iter().map(|part| u32::from(*part)).sum::<u32>() / 3;
        let ink = if light < 110 {
            Color32::from_gray(0xC8)
        } else {
            LINE
        };
        let font = FontId::proportional((16.0 * self.scale).min(rect.height() * 0.7).max(1.0));
        let center = rect.center();
        self.painter
            .text(center, Align2::CENTER_CENTER, text, font, ink);
    }
}

fn points(rect: Rect, scale: f32) -> (f64, f64) {
    let size = rect.size() / scale.max(0.001);
    (f64::from(size.x), f64::from(size.y))
}

/// Видимая часть изображения в долях.
fn visible(crop: ro_slides::shapes::Crop) -> Rect {
    let part = |side: i32| side as f32 / 100_000.0;
    Rect::from_min_max(
        pos2(part(crop.left), part(crop.top)),
        pos2(1.0 - part(crop.right), 1.0 - part(crop.bottom)),
    )
}

/// Сдвигает цвет заливки к заданному анимацией.
fn tint(fill: &mut Fill, to: &Tint, theme: &Theme) {
    if let Some((color, share)) = to {
        let from = match &*fill {
            Fill::None => return,
            fill => fill.color().map_or([255; 3], |color| color.opaque(theme)),
        };
        let now = mixed(from, color.opaque(theme), *share as f32);
        *fill = Fill::Solid(ro_slides::shapes::Color::rgb(now));
    }
}

fn mixed(from: [u8; 3], to: [u8; 3], share: f32) -> [u8; 3] {
    let part = |at: usize| {
        let value = f32::from(from[at]) * (1.0 - share) + f32::from(to[at]) * share;
        value.round() as u8
    };
    [part(0), part(1), part(2)]
}
