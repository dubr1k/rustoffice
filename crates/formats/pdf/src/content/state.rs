//! Состояние графики на каждом операторе: место, шрифт, цвет и границы.

use hayro_interpret::hayro_syntax::object::Dict;
use hayro_interpret::hayro_syntax::page::Resources;
use hayro_interpret::kurbo::{Affine, Point, Rect, Vec2};

use crate::syntax::{Operator, plain_name};

/// Глубже вложенных `q` страница не разбирается.
const MAX_DEPTH: usize = 512;

/// Операторы, которые задали цвет. Пусто — чёрный по умолчанию.
#[derive(Debug, Clone, Default)]
pub(super) struct Ink {
    space: Vec<u8>,
    shade: Vec<u8>,
}

impl Ink {
    fn of(space: Vec<u8>) -> Self {
        Self {
            space,
            shade: Vec::new(),
        }
    }

    /// Операторы, которые возвращают этот цвет. `black` — чёрный цвет.
    pub fn bytes(&self, black: &str) -> Vec<u8> {
        match self.space.is_empty() && self.shade.is_empty() {
            true => black.as_bytes().to_vec(),
            false => [self.space.as_slice(), &self.shade].concat(),
        }
    }

    /// Имя узора, которым закрашивают.
    pub fn pattern(&self) -> Option<Vec<u8>> {
        let end = self.shade.trim_ascii();
        let end = end.strip_suffix(b"scn").or(end.strip_suffix(b"SCN"))?;
        let name = end.iter().rposition(|byte| *byte == b'/')?;
        Some(plain_name(end[name..].trim_ascii()))
    }

    fn is_named(&self) -> bool {
        self.space.contains(&b'/') || self.shade.contains(&b'/')
    }
}

#[derive(Debug, Clone)]
pub(super) struct State {
    /// Из координат потока в координаты страницы.
    pub place: Affine,
    /// Видимая часть страницы. Для сложного контура — рамка вокруг него.
    pub clip: Rect,
    /// Имя шрифта с косой чертой и кегль. `None` — шрифт задан не здесь.
    pub font: Option<(Vec<u8>, f64)>,
    pub letter_space: f64,
    pub word_space: f64,
    /// Растяжение букв по ширине, обычно единица.
    pub stretch: f64,
    pub rise: f64,
    pub mode: i64,
    /// `None` — цвет задан вне этого потока и повторить его нечем.
    pub fill: Option<Ink>,
    pub stroke: Option<Ink>,
    /// Операторы `gs`, которые действуют сейчас.
    pub looks: Vec<u8>,
    /// Матрица строки.
    pub line: Affine,
    pub is_text: bool,
}

impl State {
    pub fn new(place: Affine, clip: Rect) -> Self {
        Self {
            place,
            clip,
            font: None,
            letter_space: 0.0,
            word_space: 0.0,
            stretch: 1.0,
            rise: 0.0,
            mode: 0,
            fill: Some(Ink::default()),
            stroke: Some(Ink::default()),
            looks: Vec::new(),
            line: Affine::IDENTITY,
            is_text: false,
        }
    }

    /// Состояние в начале вложенного рисунка. Имена шрифтов и цветов там свои.
    pub fn nested(&self, matrix: Affine, bounds: Rect) -> Self {
        let own = |ink: &Option<Ink>| ink.clone().filter(|ink| !ink.is_named());
        let place = self.place * matrix;
        Self {
            place,
            clip: self.clip.intersect(place.transform_rect_bbox(bounds)),
            font: None,
            fill: own(&self.fill),
            stroke: own(&self.stroke),
            looks: Vec::new(),
            line: Affine::IDENTITY,
            is_text: false,
            ..self.clone()
        }
    }

    /// Оси текста на странице: вдоль строки и вверх от неё.
    pub fn axes(&self) -> (Vec2, Vec2) {
        let whole = self.place * self.line;
        let start = whole * Point::ZERO;
        (
            whole * Point::new(1.0, 0.0) - start,
            whole * Point::new(0.0, 1.0) - start,
        )
    }

    /// Сдвиг пера после символа до растяжения, в единицах текста.
    pub fn advance(&self, width: f64, is_space: bool) -> f64 {
        let size = self.font.as_ref().map_or(0.0, |font| font.1);
        let space = if is_space { self.word_space } else { 0.0 };
        width * size / 1000.0 + self.letter_space + space
    }
}

/// Проходит операторы по порядку и помнит состояние.
pub(super) struct Walker {
    pub state: State,
    pub saved: Vec<State>,
    /// Открытые метки содержимого: номера операторов, которые их начали.
    pub marks: Vec<usize>,
    path: Option<Rect>,
    is_clipped: bool,
}

impl Walker {
    pub fn new(state: State) -> Self {
        Self {
            state,
            saved: Vec::new(),
            marks: Vec::new(),
            path: None,
            is_clipped: false,
        }
    }

    /// Между операторами можно вставить свои: текст и контур не начаты.
    pub fn is_free(&self) -> bool {
        !self.state.is_text && self.path.is_none() && !self.is_clipped
    }

    fn reach(&mut self, x: f64, y: f64) {
        let point = self.state.place * Point::new(x, y);
        let own = Rect::from_points(point, point);
        self.path = Some(self.path.map_or(own, |path| path.union(own)));
    }

    fn next_line(&mut self, x: f64, y: f64) {
        self.state.line *= Affine::translate((x, y));
    }

    pub fn step(&mut self, data: &[u8], index: usize, operator: &Operator, own: &Resources<'_>) {
        let state = &mut self.state;
        let numbers = || operator.numbers(data);
        let first = || operator.numbers(data).first().copied();
        let raw = || {
            let mut raw = data[operator.range()].to_vec();
            raw.push(b' ');
            raw
        };
        match operator.name(data) {
            b"q" => {
                if self.saved.len() < MAX_DEPTH {
                    self.saved.push(state.clone());
                }
            }
            b"Q" => {
                if let Some(saved) = self.saved.pop() {
                    self.state = saved;
                }
            }
            b"cm" => {
                if let [a, b, c, d, e, f] = numbers()[..] {
                    state.place *= Affine::new([a, b, c, d, e, f]);
                }
            }
            b"BT" => {
                state.is_text = true;
                state.line = Affine::IDENTITY;
            }
            b"ET" => state.is_text = false,
            b"Tm" => {
                if let [a, b, c, d, e, f] = numbers()[..] {
                    state.line = Affine::new([a, b, c, d, e, f]);
                }
            }
            b"Td" | b"TD" => {
                if let [x, y] = numbers()[..] {
                    self.next_line(x, y);
                }
            }
            b"Tc" => state.letter_space = first().unwrap_or(state.letter_space),
            b"Tw" => state.word_space = first().unwrap_or(state.word_space),
            b"\"" => {
                if let [word, letter, ..] = numbers()[..] {
                    (state.word_space, state.letter_space) = (word, letter);
                }
            }
            b"Tz" => state.stretch = first().map_or(state.stretch, |value| value / 100.0),
            b"Ts" => state.rise = first().unwrap_or(state.rise),
            b"Tr" => state.mode = first().map_or(state.mode, |value| value as i64),
            b"Tf" => {
                let operands = operator.operands(data);
                if let [.., name, _] = operands[..]
                    && let Some(size) = first()
                {
                    state.font = Some((name.to_vec(), size));
                }
            }
            b"g" | b"rg" | b"k" | b"cs" => state.fill = Some(Ink::of(raw())),
            b"G" | b"RG" | b"K" | b"CS" => state.stroke = Some(Ink::of(raw())),
            b"sc" | b"scn" => {
                if let Some(ink) = &mut state.fill {
                    ink.shade = raw();
                }
            }
            b"SC" | b"SCN" => {
                if let Some(ink) = &mut state.stroke {
                    ink.shade = raw();
                }
            }
            b"gs" => {
                let operands = operator.operands(data);
                let name = operands.first().map(|name| plain_name(name));
                let look = name.and_then(|name| own.ext_g_states.get::<Dict<'_>>(name));
                if look.is_some_and(|look| look.contains_key("Font")) {
                    state.font = None;
                }
                state.looks.extend_from_slice(&raw());
            }
            b"BMC" | b"BDC" => self.marks.push(index),
            b"EMC" => drop(self.marks.pop()),
            b"re" => {
                if let [x, y, width, height] = numbers()[..] {
                    self.reach(x, y);
                    self.reach(x + width, y);
                    self.reach(x, y + height);
                    self.reach(x + width, y + height);
                }
            }
            b"m" | b"l" | b"c" | b"v" | b"y" => {
                let numbers = numbers();
                for [x, y] in numbers.as_chunks().0 {
                    self.reach(*x, *y);
                }
            }
            b"W" | b"W*" => self.is_clipped = true,
            b"S" | b"s" | b"f" | b"F" | b"f*" | b"B" | b"B*" | b"b" | b"b*" | b"n" => {
                let path = self.path.take().unwrap_or(Rect::ZERO);
                if std::mem::take(&mut self.is_clipped) {
                    state.clip = state.clip.intersect(path);
                }
            }
            _ => {}
        }
    }
}
