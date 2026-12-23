//! Холст GDI: состояние рисования и список нарисованного.

use std::sync::Arc;

use crate::arcs;
use crate::bitmap::{self, Mixing, Source};
use crate::drawing::{
    Drawing, Fill, Horizontal, Item, Lettering, Matrix, Shape, Step, Stroke, Vertical,
};
use crate::letters;
use crate::objects::{Font, Object, Pen};

const MAX_ITEMS: usize = 200_000;
/// Частей контуров, вместе с повторами границ видимого.
const MAX_STEPS: usize = 2_000_000;
/// Точек во всех растрах.
const MAX_POINTS: usize = 64 << 20;
const MAX_SAVED: usize = 256;
const MAX_CLIPS: usize = 16;
const MAX_LETTERS: usize = 1 << 20;

pub(crate) type Area = [[f64; 2]; 2];

/// Точка, которую держит надпись, и продолжение от текущей точки.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Align(pub u32);

impl Align {
    fn horizontal(self) -> Horizontal {
        match self.0 & 6 {
            2 => Horizontal::Right,
            6 => Horizontal::Center,
            _ => Horizontal::Left,
        }
    }

    fn vertical(self) -> Vertical {
        match self.0 & 24 {
            8 => Vertical::Bottom,
            24 => Vertical::Baseline,
            _ => Vertical::Top,
        }
    }

    pub fn is_moving(self) -> bool {
        self.0 & 1 != 0
    }
}

#[derive(Debug, Clone)]
pub(crate) struct State {
    /// Из единиц страницы в пункты рисунка: начало и масштаб осей.
    pub page: Matrix,
    pub world: Matrix,
    pub pen: Option<Pen>,
    pub brush: Option<[u8; 3]>,
    pub font: Font,
    pub text_color: [u8; 3],
    pub back_color: [u8; 3],
    pub is_opaque: bool,
    pub align: Align,
    pub is_winding: bool,
    /// Дуги идут по часовой стрелке.
    pub is_clockwise: bool,
    /// Действие `R2_NOP`: ничего не рисуется.
    pub is_silent: bool,
    pub position: [f64; 2],
    /// Окно и область вывода. Их смысл знает формат.
    pub window: Area,
    pub viewport: Area,
    pub mode: u32,
    /// Видимый прямоугольник в пунктах и прочие границы.
    area: Option<Area>,
    clips: Vec<Arc<[Step]>>,
}

impl Default for State {
    fn default() -> Self {
        Self {
            page: Matrix::ONE,
            world: Matrix::ONE,
            pen: Some(Pen::BLACK),
            brush: Some([255; 3]),
            font: Font::default(),
            text_color: [0; 3],
            back_color: [255; 3],
            is_opaque: true,
            align: Align(0),
            is_winding: false,
            is_clockwise: false,
            is_silent: false,
            position: [0.0; 2],
            window: [[0.0; 2], [1.0; 2]],
            viewport: [[0.0; 2], [1.0; 2]],
            mode: 1,
            area: None,
            clips: Vec::new(),
        }
    }
}

/// Строка для вывода.
pub(crate) struct Line {
    pub at: [f64; 2],
    pub text: String,
    pub steps: Option<Vec<f64>>,
}

#[derive(Default)]
pub(crate) struct Canvas {
    pub state: State,
    saved: Vec<State>,
    /// Контур, который собирают между `BeginPath` и `EndPath`, в пунктах.
    path: Vec<Step>,
    is_recording: bool,
    drawing: Drawing,
    /// Границы последней фигуры: одинаковые подряд считаются один раз.
    shown: Vec<Arc<[Step]>>,
    steps: usize,
    points: usize,
    letters: usize,
}

impl Canvas {
    pub fn finish(mut self, size: (f64, f64)) -> Drawing {
        self.drawing.size = size;
        self.drawing
    }

    /// Отмечает, что часть рисунка показана неточно.
    pub fn miss(&mut self) {
        self.drawing.is_partial = true;
    }

    pub fn is_full(&self) -> bool {
        self.drawing.items.len() >= MAX_ITEMS || self.steps >= MAX_STEPS
    }

    pub fn matrix(&self) -> Matrix {
        self.state.page.after(self.state.world)
    }

    pub fn select(&mut self, object: &Object) {
        match object {
            Object::Pen(pen) => self.state.pen = *pen,
            Object::Brush(brush) => self.state.brush = *brush,
            Object::Font(font) => self.state.font = font.clone(),
            Object::Other => {}
        }
    }

    pub fn save(&mut self) {
        if self.saved.len() < MAX_SAVED {
            self.saved.push(self.state.clone());
        } else {
            self.miss();
        }
    }

    /// Отрицательное число — сколько состояний вернуть, положительное — номер.
    pub fn restore(&mut self, number: i32) {
        let count = self.saved.len();
        let index = match usize::try_from(number) {
            Ok(number) => number.checked_sub(1),
            Err(_) => count.checked_sub(number.unsigned_abs() as usize),
        };
        if let Some(index) = index.filter(|index| *index < count) {
            self.state = self.saved.swap_remove(index);
            self.saved.truncate(index);
        }
    }

    // Границы видимого.

    pub fn clip_none(&mut self) {
        self.state.area = None;
        self.state.clips.clear();
    }

    pub fn clip_area(&mut self, area: Area) {
        let matrix = self.matrix();
        let [_, b, c, ..] = matrix.0;
        if b != 0.0 || c != 0.0 {
            let steps = placed(matrix, arcs::rectangle(area));
            return self.clip_path(steps);
        }
        let [one, two] = area.map(|point| matrix.apply(point));
        let mut own = [
            [one[0].min(two[0]), one[1].min(two[1])],
            [one[0].max(two[0]), one[1].max(two[1])],
        ];
        if let Some([from, to]) = self.state.area {
            own = [
                [own[0][0].max(from[0]), own[0][1].max(from[1])],
                [own[1][0].min(to[0]), own[1][1].min(to[1])],
            ];
        }
        // Пустая область скрывает всё.
        own[1] = [own[1][0].max(own[0][0]), own[1][1].max(own[0][1])];
        self.state.area = Some(own);
    }

    /// Граница в пунктах.
    pub fn clip_path(&mut self, steps: Vec<Step>) {
        if self.state.clips.len() < MAX_CLIPS {
            self.state.clips.push(steps.into());
        } else {
            self.miss();
        }
    }

    // Контуры.

    pub fn begin_path(&mut self) {
        self.path.clear();
        self.is_recording = true;
    }

    pub fn end_path(&mut self) {
        self.is_recording = false;
    }

    pub fn take_path(&mut self) -> Vec<Step> {
        self.is_recording = false;
        std::mem::take(&mut self.path)
    }

    pub fn close_path(&mut self) {
        if self.is_recording && !self.path.is_empty() {
            self.path.push(Step::Close);
        }
    }

    /// Рисует собранный контур.
    pub fn draw_path(&mut self, is_filled: bool, is_stroked: bool) {
        let steps = self.take_path();
        self.emit(steps, is_filled, is_stroked);
    }

    /// Замкнутая фигура: заливка кистью и линия пером.
    pub fn figure(&mut self, steps: Vec<Step>) {
        self.path_or_shape(steps, true);
    }

    /// Незамкнутая линия.
    pub fn line(&mut self, steps: Vec<Step>) {
        self.path_or_shape(steps, false);
    }

    fn path_or_shape(&mut self, steps: Vec<Step>, is_filled: bool) {
        let steps = placed(self.matrix(), steps);
        if !self.is_recording {
            self.emit(steps, is_filled, true);
        } else if self.path.len() + steps.len() <= MAX_STEPS {
            self.path.extend(steps);
        } else {
            self.miss();
        }
    }

    /// Линия от текущей точки. Последняя точка становится текущей.
    pub fn extend(&mut self, steps: Vec<Step>) {
        let last = steps.iter().rev().find_map(|step| match step {
            Step::Move(to) | Step::Line(to) | Step::Curve(_, _, to) => Some(*to),
            Step::Close => None,
        });
        let is_begun = self.is_recording
            && !matches!(self.path.last(), None | Some(Step::Close))
            && self.is_continued();
        let mut whole = Vec::with_capacity(steps.len() + 1);
        if !is_begun {
            whole.push(Step::Move(self.state.position));
        }
        whole.extend(steps);
        self.line(whole);
        if let Some(last) = last {
            self.state.position = last;
        }
    }

    /// Собираемый контур заканчивается в текущей точке.
    fn is_continued(&self) -> bool {
        let at = self.matrix().apply(self.state.position);
        match self.path.last() {
            Some(Step::Move(to) | Step::Line(to) | Step::Curve(_, _, to)) => {
                (to[0] - at[0]).abs() < 1e-6 && (to[1] - at[1]).abs() < 1e-6
            }
            _ => false,
        }
    }

    /// Заливка прямоугольника своим цветом без линии.
    pub fn fill_area(&mut self, area: Area, color: [u8; 3]) {
        let steps = placed(self.matrix(), arcs::rectangle(area));
        self.fill_steps(steps, color);
    }

    /// Заливка контура в единицах рисунка.
    pub fn fill_outline(&mut self, steps: Vec<Step>, color: [u8; 3]) {
        let steps = placed(self.matrix(), steps);
        self.fill_steps(steps, color);
    }

    fn fill_steps(&mut self, steps: Vec<Step>, color: [u8; 3]) {
        let fill = Fill {
            color,
            is_even_odd: false,
        };
        self.push(Shape::Path {
            steps,
            fill: Some(fill),
            stroke: None,
        });
    }

    fn emit(&mut self, steps: Vec<Step>, is_filled: bool, is_stroked: bool) {
        let fill = self.state.brush.filter(|_| is_filled).map(|color| Fill {
            color,
            is_even_odd: !self.state.is_winding,
        });
        let scale = self.matrix().scale();
        let stroke = self.state.pen.filter(|_| is_stroked).map(|pen| Stroke {
            color: pen.color,
            width: pen.width * scale,
            dash: pen.dash,
            is_round: pen.is_round,
        });
        if fill.is_some() || stroke.is_some() {
            self.push(Shape::Path {
                steps,
                fill,
                stroke,
            });
        }
    }

    // Растры и надписи.

    /// Ставит растр в прямоугольник: начало и размеры осей.
    pub fn picture(
        &mut self,
        place: Matrix,
        (header, bits): (&[u8], &[u8]),
        source: Option<Source>,
        mixing: Mixing,
        opacity: u8,
    ) {
        if self.points >= MAX_POINTS {
            return self.miss();
        }
        let Some((pixels, flips)) = bitmap::read(header, bits, source, mixing, opacity) else {
            return self.miss();
        };
        self.points += pixels.rgba.len() / 4;
        let part = |is_flipped: bool| if is_flipped { (-1.0, 1.0) } else { (1.0, 0.0) };
        let ((x, left), (y, top)) = (part(flips[0]), part(flips[1]));
        let flip = Matrix([x, 0.0, 0.0, y, left, top]);
        let place = self.matrix().after(place).after(flip);
        self.push(Shape::Picture { pixels, place });
    }

    /// Готовые точки, например переход цвета.
    pub fn pixels(&mut self, place: Matrix, pixels: crate::drawing::Pixels) {
        self.points += pixels.rgba.len() / 4;
        let place = self.matrix().after(place);
        self.push(Shape::Picture {
            pixels: Arc::new(pixels),
            place,
        });
    }

    pub fn text(&mut self, line: Line) {
        let length = line.text.chars().count();
        self.letters += length;
        if length == 0 || self.letters > MAX_LETTERS {
            return;
        }
        if self.is_recording {
            // Буквы как часть контура не поддержаны.
            return self.miss();
        }
        let state = &self.state;
        let at = match state.align.is_moving() {
            true => state.position,
            false => line.at,
        };
        let [a, .., d, _, _] = state.page.0;
        let whole = self.matrix();
        // Без поворота GDI не сжимает буквы: их размер задаёт вертикаль.
        let is_plain = state.world == Matrix::ONE && a != 0.0 && d != 0.0;
        let wide = if is_plain { (a / d).abs() } else { 1.0 };
        // Буквы стоят прямо и тогда, когда ось страницы направлена вверх.
        let upright = Matrix([a.signum() / wide, 0.0, 0.0, d.signum(), 0.0, 0.0]);
        let (sin, cos) = state.font.angle.to_radians().sin_cos();
        let turn = Matrix([cos, -sin, sin, cos, 0.0, 0.0]);
        let mut place = whole.after(upright).after(turn);
        let start = whole.apply(at);
        place.0[4] = start[0];
        place.0[5] = start[1];
        let steps = line.steps.map(|steps| {
            let steps = steps.into_iter().map(|step| step * wide);
            steps.collect::<Vec<f64>>()
        });
        let height = state.font.height;
        let lettering = Lettering {
            text: line.text,
            place,
            family: state.font.family.clone(),
            size: if height == 0.0 { 12.0 } else { height.abs() },
            is_line_height: height > 0.0,
            is_bold: state.font.is_bold,
            is_italic: state.font.is_italic,
            is_underlined: state.font.is_underlined,
            is_struck: state.font.is_struck,
            color: state.text_color,
            background: state.is_opaque.then_some(state.back_color),
            horizontal: state.align.horizontal(),
            vertical: state.align.vertical(),
            steps,
        };
        if state.align.is_moving() {
            let steps = lettering.steps.as_ref();
            let length = steps.map_or_else(
                || lettering.size * 0.5 * length as f64,
                |steps| steps.iter().sum(),
            );
            self.state.position[0] = at[0] + length / wide;
        }
        self.push(Shape::Text(lettering));
    }

    /// Надпись, которая видна только внутри прямоугольника.
    pub fn text_within(&mut self, line: Line, area: Option<Area>) {
        let Some(area) = area else {
            return self.text(line);
        };
        let known = (self.state.area, self.state.clips.clone());
        self.clip_area(area);
        self.text(line);
        (self.state.area, self.state.clips) = known;
    }

    /// Строка в однобайтовой кодировке выбранного шрифта.
    pub fn narrow(&self, bytes: &[u8]) -> String {
        letters::narrow(bytes, &self.state.font.family, self.state.font.charset)
    }

    pub fn wide(&self, units: &[u16], steps: Option<Vec<f64>>) -> (String, Option<Vec<f64>>) {
        letters::wide(units, steps, &self.state.font.family)
    }

    fn push(&mut self, shape: Shape) {
        if self.state.is_silent {
            return;
        }
        let (length, is_whole) = match &shape {
            Shape::Path { steps, .. } => (steps.len(), steps.iter().all(is_finite)),
            Shape::Picture { place, .. } => (1, place.is_finite()),
            Shape::Text(text) => (1, text.place.is_finite() && text.size.is_finite()),
        };
        if length == 0 {
            return;
        }
        if !is_whole || self.is_full() {
            return self.miss();
        }
        let clips = self.clips();
        let is_same = clips.len() == self.shown.len()
            && clips
                .iter()
                .zip(&self.shown)
                .all(|(one, two)| Arc::ptr_eq(one, two) || one == two);
        if !is_same {
            self.steps += clips.iter().map(|clip| clip.len()).sum::<usize>();
            self.shown = clips;
        }
        self.steps += length;
        self.drawing.items.push(Item {
            clips: self.shown.clone(),
            shape,
        });
    }

    fn clips(&self) -> Vec<Arc<[Step]>> {
        let mut clips = self.state.clips.clone();
        clips.extend(self.state.area.map(|area| arcs::rectangle(area).into()));
        clips
    }
}

fn is_finite(step: &Step) -> bool {
    let is_finite = |point: &[f64; 2]| point.iter().all(|part| part.is_finite());
    match step {
        Step::Move(to) | Step::Line(to) => is_finite(to),
        Step::Curve(one, two, to) => is_finite(one) && is_finite(two) && is_finite(to),
        Step::Close => true,
    }
}

/// Переводит контур в пункты.
pub(crate) fn placed(matrix: Matrix, mut steps: Vec<Step>) -> Vec<Step> {
    for step in &mut steps {
        *step = match *step {
            Step::Move(to) => Step::Move(matrix.apply(to)),
            Step::Line(to) => Step::Line(matrix.apply(to)),
            Step::Curve(one, two, to) => {
                Step::Curve(matrix.apply(one), matrix.apply(two), matrix.apply(to))
            }
            Step::Close => Step::Close,
        };
    }
    steps
}

/// Ломаная по точкам.
pub(crate) fn polyline(points: &[[f64; 2]], is_closed: bool) -> Vec<Step> {
    let mut steps = Vec::with_capacity(points.len() + 1);
    for (index, point) in points.iter().enumerate() {
        steps.push(match index {
            0 => Step::Move(*point),
            _ => Step::Line(*point),
        });
    }
    if is_closed && !steps.is_empty() {
        steps.push(Step::Close);
    }
    steps
}

/// Кривые Безье после начальной точки.
pub(crate) fn curves(points: &[[f64; 2]]) -> Vec<Step> {
    let parts = points.as_chunks::<3>().0.iter();
    parts
        .map(|[one, two, to]| Step::Curve(*one, *two, *to))
        .collect()
}
