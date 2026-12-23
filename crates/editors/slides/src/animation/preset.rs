//! Галерея эффектов. Каждый собран из тех же действий, что записывает
//! PowerPoint, поэтому он показывает их под своими названиями.

use ro_i18n::Phrase;
use ro_shapes::{Color, Slot};

use super::paths::{CUSTOM, PATHS};
use super::{Action, Change, Effect, EffectClass, Key, Value};
use crate::ShapeId;

/// Эффект галереи. Варианты — номера PowerPoint и их названия.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Preset {
    pub class: EffectClass,
    pub id: u32,
    /// Имя для запросов.
    pub code: &'static str,
    pub name: Phrase,
    /// Обычная длительность в миллисекундах.
    pub duration: u32,
    pub variants: &'static [(u32, Phrase)],
}

const SIDES: &[(u32, Phrase)] = &[
    (4, Phrase::new("Снизу", "From bottom")),
    (8, Phrase::new("Слева", "From left")),
    (2, Phrase::new("Справа", "From right")),
    (1, Phrase::new("Сверху", "From top")),
];
const AWAY: &[(u32, Phrase)] = &[
    (4, Phrase::new("Вниз", "To bottom")),
    (8, Phrase::new("Влево", "To left")),
    (2, Phrase::new("Вправо", "To right")),
    (1, Phrase::new("Вверх", "To top")),
];
const SPLITS: &[(u32, Phrase)] = &[
    (21, Phrase::new("По вертикали внутрь", "Vertical in")),
    (37, Phrase::new("По вертикали наружу", "Vertical out")),
    (26, Phrase::new("По горизонтали внутрь", "Horizontal in")),
    (42, Phrase::new("По горизонтали наружу", "Horizontal out")),
];
const SPOKES: &[(u32, Phrase)] = &[
    (1, Phrase::new("1 сектор", "1 spoke")),
    (2, Phrase::new("2 сектора", "2 spokes")),
    (4, Phrase::new("4 сектора", "4 spokes")),
    (8, Phrase::new("8 секторов", "8 spokes")),
];
const BARS: &[(u32, Phrase)] = &[
    (10, Phrase::new("Горизонтальные", "Horizontal")),
    (5, Phrase::new("Вертикальные", "Vertical")),
];
const GROWTH: &[(u32, Phrase)] = &[
    (16, Phrase::new("Внутрь", "In")),
    (32, Phrase::new("Наружу", "Out")),
];
const NONE: &[(u32, Phrase)] = &[];

const fn preset(
    class: EffectClass,
    id: u32,
    code: &'static str,
    name: Phrase,
    duration: u32,
    variants: &'static [(u32, Phrase)],
) -> Preset {
    Preset {
        class,
        id,
        code,
        name,
        duration,
        variants,
    }
}

use EffectClass::{Emphasis, Entrance, Exit};

const fn p(russian: &'static str, english: &'static str) -> Phrase {
    Phrase::new(russian, english)
}

const FIGURES: [Preset; 30] = [
    preset(Entrance, 1, "appear", p("Возникновение", "Appear"), 0, NONE),
    preset(Entrance, 10, "fade", p("Выцветание", "Fade"), 500, NONE),
    preset(Entrance, 2, "fly_in", p("Вылет", "Fly In"), 500, SIDES),
    preset(
        Entrance,
        42,
        "float_in",
        p("Всплывание", "Float In"),
        1000,
        NONE,
    ),
    preset(Entrance, 22, "wipe", p("Появление", "Wipe"), 500, SIDES),
    preset(Entrance, 16, "split", p("Панорама", "Split"), 500, SPLITS),
    preset(Entrance, 6, "circle", p("Круг", "Circle"), 2000, GROWTH),
    preset(Entrance, 21, "wheel", p("Колесо", "Wheel"), 2000, SPOKES),
    preset(
        Entrance,
        14,
        "random_bars",
        p("Случайные полосы", "Random Bars"),
        500,
        BARS,
    ),
    preset(Entrance, 3, "blinds", p("Жалюзи", "Blinds"), 500, BARS),
    preset(
        Entrance,
        9,
        "dissolve",
        p("Растворение", "Dissolve In"),
        500,
        NONE,
    ),
    preset(
        Entrance,
        31,
        "grow_turn",
        p("Рост с поворотом", "Grow & Turn"),
        1000,
        NONE,
    ),
    preset(
        Entrance,
        53,
        "zoom",
        p("Масштабирование", "Zoom"),
        500,
        NONE,
    ),
    preset(Emphasis, 26, "pulse", p("Пульсация", "Pulse"), 500, NONE),
    preset(Emphasis, 32, "teeter", p("Качание", "Teeter"), 1000, NONE),
    preset(Emphasis, 8, "spin", p("Вращение", "Spin"), 2000, NONE),
    preset(
        Emphasis,
        6,
        "grow",
        p("Изменение размера", "Grow/Shrink"),
        2000,
        NONE,
    ),
    preset(
        Emphasis,
        1,
        "fill_color",
        p("Цвет заливки", "Fill Color"),
        2000,
        NONE,
    ),
    preset(
        Exit,
        1,
        "disappear",
        p("Исчезновение", "Disappear"),
        0,
        NONE,
    ),
    preset(Exit, 10, "fade_out", p("Выцветание", "Fade"), 500, NONE),
    preset(Exit, 2, "fly_out", p("Вылет за край", "Fly Out"), 500, AWAY),
    preset(
        Exit,
        42,
        "float_out",
        p("Погружение", "Float Out"),
        1000,
        NONE,
    ),
    preset(Exit, 22, "wipe_out", p("Стирание", "Wipe"), 500, SIDES),
    preset(Exit, 16, "split_out", p("Панорама", "Split"), 500, SPLITS),
    preset(Exit, 6, "circle_out", p("Круг", "Circle"), 2000, GROWTH),
    preset(Exit, 21, "wheel_out", p("Колесо", "Wheel"), 2000, SPOKES),
    preset(
        Exit,
        14,
        "random_bars_out",
        p("Случайные полосы", "Random Bars"),
        500,
        BARS,
    ),
    preset(
        Exit,
        9,
        "dissolve_out",
        p("Растворение", "Dissolve Out"),
        500,
        NONE,
    ),
    preset(
        Exit,
        31,
        "shrink_turn",
        p("Уменьшение с поворотом", "Shrink & Turn"),
        1000,
        NONE,
    ),
    preset(
        Exit,
        53,
        "zoom_out",
        p("Масштабирование", "Zoom"),
        500,
        NONE,
    ),
];

/// Эффекты фигур, а за ними пути движения.
const PRESETS: [Preset; FIGURES.len() + PATHS.len()] = {
    let mut all = [FIGURES[0]; FIGURES.len() + PATHS.len()];
    let mut at = 0;
    while at < all.len() {
        all[at] = match at < FIGURES.len() {
            true => FIGURES[at],
            false => PATHS[at - FIGURES.len()].preset(),
        };
        at += 1;
    }
    all
};

/// Все эффекты галереи.
pub fn presets() -> &'static [Preset] {
    &PRESETS
}

/// Имя варианта для запросов: `from_left`, `vertical_in`.
pub fn variant_code(name: Phrase) -> String {
    name.english.to_lowercase().replace(' ', "_")
}

impl Preset {
    /// Вариант по имени из запроса.
    pub fn variant(&self, code: &str) -> Option<u32> {
        let mut all = self.variants.iter();
        all.find(|(_, name)| variant_code(*name) == code)
            .map(|(own, _)| *own)
    }

    pub fn find(class: EffectClass, id: u32) -> Option<&'static Self> {
        let mut all = PRESETS.iter();
        all.find(|known| known.class == class && known.id == id)
    }

    /// Заготовка пути, который рисует пользователь.
    pub fn custom() -> &'static Self {
        let custom = Self::find(EffectClass::Path, CUSTOM);
        custom.unwrap_or(&PRESETS[FIGURES.len()])
    }

    /// Путь задаёт пользователь, а не галерея.
    pub fn is_custom(&self) -> bool {
        self.class == EffectClass::Path && self.id == CUSTOM
    }

    pub fn by_code(code: &str) -> Option<&'static Self> {
        PRESETS.iter().find(|known| known.code == code)
    }

    /// Новый эффект для фигуры. Незнакомый вариант заменяется первым.
    pub fn build(&self, shape: ShapeId, variant: Option<u32>) -> Effect {
        let known = |wanted: &u32| self.variants.iter().any(|(own, _)| own == wanted);
        let first = self.variants.first().map_or(0, |(own, _)| *own);
        let variant = variant.filter(known).unwrap_or(first);
        Effect {
            shape,
            class: self.class,
            preset: self.id,
            variant,
            actions: self.actions(variant),
            ..Effect::default()
        }
    }

    fn actions(&self, variant: u32) -> Vec<Action> {
        let time = self.duration;
        let is_out = self.class == Exit;
        let mut actions = match (self.class, self.id) {
            (Entrance | Exit, 1) => Vec::new(),
            (Entrance | Exit, 10) => vec![filter("fade", is_out, time)],
            (Entrance | Exit, 2) => fly(variant, is_out, time),
            (Entrance | Exit, 42) => vec![
                filter("fade", is_out, time),
                travel("ppt_x", "#ppt_x", "#ppt_x", false, time),
                travel("ppt_y", "#ppt_y+.1", "#ppt_y", is_out, time),
            ],
            (Entrance | Exit, 22) => {
                let side = match variant {
                    1 => "up",
                    2 => "right",
                    8 => "left",
                    _ => "down",
                };
                vec![filter(&format!("wipe({side})"), is_out, time)]
            }
            (Entrance | Exit, 16) => {
                let way = match variant {
                    26 => "inHorizontal",
                    37 => "outVertical",
                    42 => "outHorizontal",
                    _ => "inVertical",
                };
                vec![filter(&format!("barn({way})"), is_out, time)]
            }
            (Entrance | Exit, 6) => {
                let way = if variant == 32 { "out" } else { "in" };
                vec![filter(&format!("circle({way})"), is_out, time)]
            }
            (Entrance | Exit, 21) => vec![filter(&format!("wheel({variant})"), is_out, time)],
            (Entrance | Exit, 14) => {
                vec![filter(
                    &format!("randombar({})", bars(variant)),
                    is_out,
                    time,
                )]
            }
            (Entrance | Exit, 3) => {
                vec![filter(&format!("blinds({})", bars(variant)), is_out, time)]
            }
            (Entrance | Exit, 9) => vec![filter("dissolve", is_out, time)],
            (Entrance | Exit, 31) => vec![
                size("ppt_w", "#ppt_w", is_out, time),
                size("ppt_h", "#ppt_h", is_out, time),
                spin(is_out, time),
                filter("fade", is_out, time),
            ],
            (Entrance | Exit, 53) => vec![
                size("ppt_w", "#ppt_w", is_out, time),
                size("ppt_h", "#ppt_h", is_out, time),
                filter("fade", is_out, time),
            ],
            (Emphasis, 26) => {
                let dimmed = Action {
                    pace: vec![(0.0, 0.0), (0.2, 0.5), (0.8, 0.5), (1.0, 0.0)],
                    holds: false,
                    ..filter("fade", true, time)
                };
                let grown = Change::Scale {
                    from: (100_000, 100_000),
                    to: (105_000, 105_000),
                };
                let grown = Action {
                    reverses: true,
                    ..Action::new(grown, 0, time / 2)
                };
                vec![dimmed, grown]
            }
            (Emphasis, 32) => {
                let swings = [120_000, -240_000, 240_000, -240_000, 120_000];
                let step = time / 5;
                let turn = |(at, by): (u32, i64)| {
                    Action::new(Change::Turn { from: 0, to: by }, step * at, step)
                };
                (0..).zip(swings).map(turn).collect()
            }
            (Emphasis, 8) => {
                let turn = Change::Turn {
                    from: 0,
                    to: 21_600_000,
                };
                vec![Action::new(turn, 0, time)]
            }
            (Emphasis, 6) => {
                let grown = Change::Scale {
                    from: (100_000, 100_000),
                    to: (150_000, 150_000),
                };
                vec![Action::new(grown, 0, time)]
            }
            (Emphasis, _) => {
                let tint = Change::Tint {
                    attribute: "fillcolor".into(),
                    to: Color::theme(Slot::Accent2),
                };
                vec![
                    Action::new(tint, 0, time),
                    set("fill.type", "solid", 0, time),
                    set("fill.on", "true", 0, time),
                ]
            }
            (_, id) => {
                let known = PATHS.iter().find(|known| known.id == id);
                let path = known.map_or("M 0 0 E", |known| known.path);
                vec![Action {
                    accelerate: 50_000,
                    decelerate: 50_000,
                    ..Action::new(Change::Move { path: path.into() }, 0, time)
                }]
            }
        };
        match self.class {
            // Фигура показывается раньше, чем начинается движение.
            Entrance => actions.insert(0, set("style.visibility", "visible", 0, 1)),
            Exit => {
                let end = time.saturating_sub(1);
                actions.push(set("style.visibility", "hidden", end, 1));
            }
            _ => {}
        }
        actions
    }
}

impl Effect {
    /// Запись галереи, по которой собран эффект.
    pub fn preset(&self) -> Option<&'static Preset> {
        Preset::find(self.class, self.preset)
    }

    /// Другой вариант того же эффекта. Время и запуск сохраняются.
    pub fn set_variant(&mut self, variant: u32) {
        let Some(preset) = self.preset() else {
            return;
        };
        let duration = self.duration();
        let mut fresh = preset.build(self.shape, Some(variant));
        fresh.set_duration(duration);
        self.variant = fresh.variant;
        self.actions = fresh.actions;
    }
}

fn bars(variant: u32) -> &'static str {
    if variant == 5 {
        "vertical"
    } else {
        "horizontal"
    }
}

fn set(attribute: &str, value: &str, begin: u32, duration: u32) -> Action {
    let change = Change::Set {
        attribute: attribute.into(),
        value: Value::Text(value.into()),
    };
    Action::new(change, begin, duration)
}

fn filter(name: &str, is_out: bool, duration: u32) -> Action {
    let change = Change::Filter {
        name: name.into(),
        is_out,
    };
    // Маска нужна только на время движения: после неё фигура видна целиком.
    Action {
        holds: false,
        ..Action::new(change, 0, duration)
    }
}

fn key(at: u32, value: Value) -> Key {
    Key {
        at,
        value,
        formula: None,
    }
}

/// Движение от места `from` к месту `to`, при исчезновении — обратно.
fn travel(attribute: &str, from: &str, to: &str, is_out: bool, duration: u32) -> Action {
    let ends = if is_out { [to, from] } else { [from, to] };
    let [first, last] = ends.map(|text| Value::Text(text.into()));
    let change = Change::Animate {
        attribute: attribute.into(),
        keys: vec![key(0, first), key(100_000, last)],
    };
    Action::new(change, 0, duration)
}

fn fly(variant: u32, is_out: bool, duration: u32) -> Vec<Action> {
    let (x, y) = match variant {
        1 => ("#ppt_x", "0-#ppt_h/2"),
        2 => ("1+#ppt_w/2", "#ppt_y"),
        8 => ("0-#ppt_w/2", "#ppt_y"),
        _ => ("#ppt_x", "1+#ppt_h/2"),
    };
    vec![
        travel("ppt_x", x, "#ppt_x", is_out, duration),
        travel("ppt_y", y, "#ppt_y", is_out, duration),
    ]
}

fn numbers(attribute: &str, from: Value, to: Value, is_out: bool, duration: u32) -> Action {
    let (first, last) = if is_out { (to, from) } else { (from, to) };
    let change = Change::Animate {
        attribute: attribute.into(),
        keys: vec![key(0, first), key(100_000, last)],
    };
    Action::new(change, 0, duration)
}

fn size(attribute: &str, whole: &str, is_out: bool, duration: u32) -> Action {
    let whole = Value::Text(whole.into());
    numbers(attribute, Value::Number(0.0), whole, is_out, duration)
}

fn spin(is_out: bool, duration: u32) -> Action {
    let (from, to) = (Value::Number(90.0), Value::Number(0.0));
    numbers("style.rotation", from, to, is_out, duration)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_preset_builds_with_every_variant() {
        for preset in presets() {
            assert_eq!(Preset::by_code(preset.code), Some(preset));
            assert_eq!(Preset::find(preset.class, preset.id), Some(preset));
            let variants = preset.variants.iter().map(|(own, _)| *own).chain([0, 999]);
            for variant in variants {
                let mut effect = preset.build(ShapeId(2), Some(variant));
                assert!(!effect.actions.is_empty(), "{}", preset.code);
                assert_eq!(effect.preset(), Some(preset));
                assert_eq!(effect.duration(), preset.duration, "{}", preset.code);
                assert_eq!(effect.reveals(), preset.class == Entrance);
                assert_eq!(effect.hides(), preset.class == Exit);
                effect.set_duration(3000);
                if preset.duration > 0 {
                    assert_eq!(effect.duration(), 3000, "{}", preset.code);
                    assert_eq!(effect.length(), Some(3000), "{}", preset.code);
                }
            }
        }
    }

    #[test]
    fn variant_changes_the_way_but_not_the_time() {
        let mut effect = Preset::by_code("wipe").unwrap().build(ShapeId(2), None);
        assert_eq!(effect.variant, 4);
        effect.set_duration(1200);
        effect.set_variant(8);
        let names = effect
            .actions
            .iter()
            .filter_map(|action| match &action.change {
                Change::Filter { name, .. } => Some(name.as_str()),
                _ => None,
            });
        assert_eq!(names.collect::<Vec<_>>(), ["wipe(left)"]);
        assert_eq!((effect.variant, effect.duration()), (8, 1200));
    }
}
