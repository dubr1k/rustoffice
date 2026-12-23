//! Вид одной фигуры под действием эффектов.

use ro_slides::shapes::Color;
use ro_slides::{Action, Change, Effect, Key, Route, Value};

use crate::formula::{Known, evaluate};
use crate::mask::{Area, mask};

/// Середина и размер фигуры в долях слайда.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Place {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

impl Place {
    /// Место в пределах, которые можно нарисовать. Числа приходят из файла.
    fn limited(self, base: &Self) -> Self {
        /// Дальше тысячи слайдов фигуру всё равно не видно.
        const FAR: f64 = 1000.0;
        let side = |value: f64, or: f64| match value.is_finite() {
            true => value.clamp(-FAR, FAR),
            false => or,
        };
        Self {
            x: side(self.x, base.x),
            y: side(self.y, base.y),
            width: side(self.width, base.width),
            height: side(self.height, base.height),
        }
    }
}

/// Окраска заливки, линии или текста и её сила.
pub type Tint = Option<(Color, f64)>;

#[derive(Debug, Clone, PartialEq)]
pub struct State {
    pub is_visible: bool,
    /// Место без анимации.
    pub base: Place,
    pub place: Place,
    /// Поворот в градусах, добавленный к собственному.
    pub turn: f64,
    pub opacity: f64,
    /// Видимые части. Пустой список масок открывает фигуру целиком.
    pub masks: Vec<Vec<Area>>,
    /// Фигура выезжает внутри своей рамки и за неё не выходит.
    pub is_framed: bool,
    pub fill: Tint,
    pub line: Tint,
    pub text: Tint,
}

impl State {
    pub fn new(place: Place, is_visible: bool) -> Self {
        Self {
            is_visible,
            base: place,
            place,
            turn: 0.0,
            opacity: 1.0,
            masks: Vec::new(),
            is_framed: false,
            fill: None,
            line: None,
            text: None,
        }
    }

    /// Анимация ничего не меняет: фигура стоит как на слайде.
    pub fn is_rest(&self) -> bool {
        *self == Self::new(self.base, true)
    }

    /// Применяет эффект, который идёт `time` миллисекунд. Бесконечность
    /// означает, что он закончился.
    pub(crate) fn apply(&mut self, effect: &Effect, base: &Place, time: f64) {
        for action in &effect.actions {
            if let Some(share) = progress(action, time) {
                self.act(&action.change, base, share);
                self.place = self.place.limited(base);
            }
        }
    }

    fn act(&mut self, change: &Change, base: &Place, share: f64) {
        match change {
            Change::Set { attribute, value } => self.set(attribute, value, base),
            Change::Animate { attribute, keys } => {
                if let Some(value) = number_at(keys, base, share) {
                    self.number(attribute, value);
                }
            }
            Change::Filter { name, is_out } => {
                let shown = if *is_out { 1.0 - share } else { share };
                self.filter(name, base, shown);
            }
            Change::Move { path } => {
                let (x, y) = Route::parse(path).at(share);
                self.place.x += x;
                self.place.y += y;
            }
            Change::Scale { from, to } => {
                let part = |from: i32, to: i32| {
                    let (from, to) = (f64::from(from), f64::from(to));
                    (from + (to - from) * share) / 100_000.0
                };
                self.place.width *= part(from.0, to.0);
                self.place.height *= part(from.1, to.1);
            }
            Change::Turn { from, to } => {
                let (from, to) = (*from as f64, *to as f64);
                let angle = from + (to - from) * share;
                self.turn += angle / 60_000.0;
            }
            Change::Tint { attribute, to } => self.tint(attribute, to.clone(), share),
            Change::Command { .. } => {}
        }
    }

    fn set(&mut self, attribute: &str, value: &Value, base: &Place) {
        match (attribute, value) {
            ("style.visibility", Value::Text(text)) => self.is_visible = text != "hidden",
            (_, Value::Color(color)) => self.tint(attribute, color.clone(), 1.0),
            (_, value) => {
                if let Some(number) = number(value, base) {
                    self.number(attribute, number);
                }
            }
        }
    }

    fn number(&mut self, attribute: &str, value: f64) {
        if !value.is_finite() {
            return;
        }
        match attribute {
            "ppt_x" => self.place.x = value,
            "ppt_y" => self.place.y = value,
            "ppt_w" => self.place.width = value,
            "ppt_h" => self.place.height = value,
            "r" | "ppt_r" | "style.rotation" => self.turn = value,
            "style.opacity" => self.opacity = value.clamp(0.0, 1.0),
            _ => {}
        }
    }

    fn tint(&mut self, attribute: &str, color: Color, share: f64) {
        let tint = Some((color, share));
        match attribute {
            "fillcolor" | "fill.color" => self.fill = tint,
            "stroke.color" => self.line = tint,
            "style.color" => self.text = tint,
            // `ppt_c` — цвет всего объекта.
            "ppt_c" => {
                self.fill.clone_from(&tint);
                self.text = tint;
            }
            _ => {}
        }
    }

    fn filter(&mut self, name: &str, base: &Place, shown: f64) {
        if name.starts_with("fade") || name.starts_with("image") {
            self.opacity *= shown;
            return;
        }
        let Some(side) = name.strip_prefix("slide(") else {
            self.masks.push(mask(name, shown));
            return;
        };
        // Фигура выезжает из-за края собственной рамки.
        let hidden = 1.0 - shown;
        self.is_framed = true;
        match side.trim_end_matches(')') {
            "fromTop" => self.place.y -= base.height * hidden,
            "fromLeft" => self.place.x -= base.width * hidden,
            "fromRight" => self.place.x += base.width * hidden,
            _ => self.place.y += base.height * hidden,
        }
        if shown <= 0.0 {
            self.masks.push(Vec::new());
        }
    }

    /// Общая часть всех масок. `None` — фигура видна целиком.
    pub fn areas(&self) -> Option<Vec<Area>> {
        let mut masks = self.masks.iter();
        let mut output = masks.next()?.clone();
        for mask in masks {
            output = output
                .iter()
                .flat_map(|own| mask.iter().filter_map(|other| own.intersect(other)))
                .collect();
        }
        Some(output)
    }
}

/// Доля пройденного действия с учётом повторов, разгона и обратного хода.
/// `None` — действие ещё не началось или уже не влияет.
fn progress(action: &Action, time: f64) -> Option<f64> {
    let local = time - f64::from(action.begin);
    if local < 0.0 {
        return None;
    }
    let duration = f64::from(action.duration).max(1.0);
    let repeat = f64::from(action.repeat) / 1000.0;
    let is_over = match action.length() {
        Some(length) => local >= f64::from(length),
        None => local.is_infinite(),
    };
    let share = if is_over {
        if !action.holds {
            return None;
        }
        let rest = if action.length().is_some() {
            repeat.fract()
        } else {
            0.0
        };
        match (action.reverses, rest > 0.0) {
            (true, _) => 0.0,
            (false, true) => rest,
            (false, false) => 1.0,
        }
    } else if action.reverses {
        let cycle = (local / duration) % 2.0;
        if cycle > 1.0 { 2.0 - cycle } else { cycle }
    } else {
        (local / duration).fract()
    };
    let paced = pace(&action.pace, share);
    Some(eased(action, paced))
}

fn pace(points: &[(f64, f64)], share: f64) -> f64 {
    for pair in points.windows(2) {
        let ((from, a), (to, b)) = (pair[0], pair[1]);
        if (from..=to).contains(&share) && to > from {
            return a + (b - a) * (share - from) / (to - from);
        }
    }
    match (points.first(), points.last()) {
        (Some(first), _) if share < first.0 => first.1,
        (_, Some(last)) => last.1,
        _ => share,
    }
}

/// Плавный разгон и торможение по правилам SMIL.
fn eased(action: &Action, share: f64) -> f64 {
    let up = f64::from(action.accelerate) / 100_000.0;
    let down = (f64::from(action.decelerate) / 100_000.0).min(1.0 - up);
    if up <= 0.0 && down <= 0.0 {
        return share;
    }
    let rate = 1.0 / (1.0 - up / 2.0 - down / 2.0);
    if share < up {
        rate * share * share / (2.0 * up)
    } else if share > 1.0 - down {
        let left = 1.0 - share;
        1.0 - rate * left * left / (2.0 * down)
    } else {
        rate * (share - up / 2.0)
    }
}

fn known(base: &Place, key: f64) -> Known {
    Known {
        x: base.x,
        y: base.y,
        width: base.width,
        height: base.height,
        key,
    }
}

fn number(value: &Value, base: &Place) -> Option<f64> {
    match value {
        Value::Number(number) => Some(*number),
        Value::Text(text) => evaluate(text, &known(base, 0.0)),
        Value::Flag(_) | Value::Color(_) => None,
    }
}

/// Число между ключами. Формула ключа действует до следующего.
fn number_at(keys: &[Key], base: &Place, share: f64) -> Option<f64> {
    let place = share * 100_000.0;
    let next = keys.iter().position(|key| f64::from(key.at) > place);
    let (from, to) = match next {
        Some(0) => (&keys[0], &keys[0]),
        Some(next) => (&keys[next - 1], &keys[next]),
        None => {
            // У последнего ключа действует формула отрезка перед ним.
            let last = keys.last()?;
            let before = keys.len().checked_sub(2).map_or(last, |at| &keys[at]);
            (before, last)
        }
    };
    let (a, b) = (number(&from.value, base)?, number(&to.value, base)?);
    let span = f64::from(to.at) - f64::from(from.at);
    let part = match span > 0.0 {
        true => ((place - f64::from(from.at)) / span).clamp(0.0, 1.0),
        false => 1.0,
    };
    let value = a + (b - a) * part;
    match &from.formula {
        Some(formula) => evaluate(formula, &known(base, value)),
        None => Some(value),
    }
}

#[cfg(test)]
mod tests {
    use ro_slides::FOREVER;

    use super::*;

    const BASE: Place = Place {
        x: 0.5,
        y: 0.5,
        width: 0.2,
        height: 0.1,
    };

    fn after(actions: Vec<Action>, time: f64) -> State {
        let effect = Effect {
            actions,
            ..Effect::default()
        };
        let mut state = State::new(BASE, true);
        state.apply(&effect, &BASE, time);
        state
    }

    fn key(at: u32, value: &str) -> Key {
        Key {
            at,
            value: Value::Text(value.into()),
            formula: None,
        }
    }

    fn fly() -> Action {
        let change = Change::Animate {
            attribute: "ppt_y".into(),
            keys: vec![key(0, "1+#ppt_h/2"), key(100_000, "#ppt_y")],
        };
        Action::new(change, 100, 400)
    }

    #[test]
    fn number_travels_between_its_keys() {
        assert_eq!(after(vec![fly()], 50.0).place, BASE);
        assert!((after(vec![fly()], 100.0).place.y - 1.05).abs() < 1e-9);
        assert!((after(vec![fly()], 300.0).place.y - 0.775).abs() < 1e-9);
        assert_eq!(after(vec![fly()], 500.0).place, BASE);
        assert_eq!(after(vec![fly()], f64::INFINITY).place, BASE);
    }

    #[test]
    fn repeats_returns_and_easing_change_the_pace() {
        let turn = Change::Turn {
            from: 0,
            to: 90 * 60_000,
        };
        let there_and_back = Action {
            reverses: true,
            repeat: 2000,
            ..Action::new(turn.clone(), 0, 100)
        };
        assert_eq!(there_and_back.length(), Some(400));
        assert!((after(vec![there_and_back.clone()], 150.0).turn - 45.0).abs() < 1e-9);
        assert_eq!(after(vec![there_and_back], 900.0).turn, 0.0);
        let soft = Action {
            accelerate: 50_000,
            decelerate: 50_000,
            ..Action::new(turn, 0, 100)
        };
        let at = |time: f64| after(vec![soft.clone()], time).turn / 90.0;
        assert!((at(50.0) - 0.5).abs() < 1e-9);
        assert!(at(10.0) < 0.05 && at(90.0) > 0.95);
        assert!((at(100.0) - 1.0).abs() < 1e-9);
    }

    #[test]
    fn formula_of_a_key_uses_its_number() {
        let formula = |at: u32, value: f64, formula: Option<&str>| Key {
            at,
            value: Value::Number(value),
            formula: formula.map(str::to_owned),
        };
        let change = Change::Animate {
            attribute: "ppt_w".into(),
            keys: vec![
                formula(0, 0.0, Some("#ppt_w*sin(pi*$)")),
                formula(100_000, 0.5, None),
            ],
        };
        let action = Action::new(change, 0, 100);
        let wide = |time| after(vec![action.clone()], time).place.width;
        assert!((wide(50.0) - 0.2 * (std::f64::consts::PI / 4.0).sin()).abs() < 1e-9);
        assert!((wide(200.0) - 0.2).abs() < 1e-9);
    }

    #[test]
    fn extreme_numbers_stay_drawable() {
        let ends = [i32::MIN, i32::MAX];
        let scale = Change::Scale {
            from: (ends[0], ends[1]),
            to: (ends[1], ends[0]),
        };
        let turn = Change::Turn {
            from: i64::MIN,
            to: i64::MAX,
        };
        let wide = Change::Animate {
            attribute: "ppt_w".into(),
            keys: vec![key(0, "1e300*1e300"), key(100_000, "1e300")],
        };
        let long = Action {
            repeat: FOREVER - 1,
            reverses: true,
            ..Action::new(turn.clone(), 0, FOREVER - 1)
        };
        assert_eq!(long.length(), Some(FOREVER - 1));
        let action = |change: &Change| Action::new(change.clone(), 0, 100);
        let all = vec![
            action(&scale),
            action(&scale),
            action(&turn),
            action(&wide),
            long,
        ];
        for time in [0.0, 50.0, 100.0, f64::INFINITY] {
            let state = after(all.clone(), time);
            let sides = [state.place.width, state.place.height, state.turn];
            assert!(sides.iter().all(|side| side.is_finite()), "{sides:?}");
            assert!(state.place.width.abs() <= 1000.0);
        }
    }

    #[test]
    fn filters_fade_cover_and_slide() {
        let filter = |name: &str, is_out| {
            let name = name.to_owned();
            Action::new(Change::Filter { name, is_out }, 0, 100)
        };
        assert!((after(vec![filter("fade", false)], 25.0).opacity - 0.25).abs() < 1e-9);
        assert!((after(vec![filter("fade", true)], 25.0).opacity - 0.75).abs() < 1e-9);
        let wiped = after(vec![filter("wipe(left)", false)], 50.0);
        assert_eq!(wiped.areas(), Some(vec![Area::new(0.0, 0.0, 0.5, 1.0)]));
        let both = after(
            vec![filter("wipe(left)", false), filter("wipe(up)", false)],
            50.0,
        );
        assert_eq!(both.areas(), Some(vec![Area::new(0.0, 0.0, 0.5, 0.5)]));
        let slid = after(vec![filter("slide(fromTop)", false)], 50.0);
        assert!(slid.is_framed && (slid.place.y - 0.45).abs() < 1e-9);
    }
}
