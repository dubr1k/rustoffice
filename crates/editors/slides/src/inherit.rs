//! Макеты, образцы и то, что от них наследует фигура.

use ro_shapes::{Backdrop, Effects, Fill, Line, Solid, Theme};

use crate::{
    Align, Anchor, Bullet, Flow, Frame, HolderKey, LayoutId, LevelStyle, Marker, Presentation,
    Shape, Slide, Spacing, Tabs, TextStyle,
};

/// Поля текста по умолчанию: 0,1 и 0,05 дюйма.
pub const INSETS: [i64; 4] = [91_440, 45_720, 91_440, 45_720];
/// Уровней списка в формате.
const LEVELS: usize = 9;

/// Частично заданный уровень. Пустые свойства берутся из следующего источника.
#[derive(Debug, Clone, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Level {
    pub style: TextStyle,
    pub align: Option<Align>,
    pub bullet: Option<Option<Bullet>>,
    pub marker: Marker,
    pub margin: Option<i64>,
    pub indent: Option<i64>,
    pub tabs: Tabs,
    pub line: Option<Spacing>,
    pub before: Option<Spacing>,
    pub after: Option<Spacing>,
}

impl Level {
    pub fn over(&self, base: &Level) -> Level {
        Level {
            style: self.style.over(&base.style),
            align: self.align.or(base.align),
            bullet: self.bullet.clone().or_else(|| base.bullet.clone()),
            marker: self.marker.over(&base.marker),
            margin: self.margin.or(base.margin),
            indent: self.indent.or(base.indent),
            tabs: self.tabs.over(&base.tabs),
            line: self.line.or(base.line),
            before: self.before.or(base.before),
            after: self.after.or(base.after),
        }
    }
}

/// Накладывает уровни на базовые.
pub fn levels_over(own: &[Level], base: &[Level]) -> Vec<Level> {
    let empty = Level::default();
    (0..own.len().max(base.len()))
        .map(|at| {
            own.get(at)
                .unwrap_or(&empty)
                .over(base.get(at).unwrap_or(&empty))
        })
        .collect()
}

/// Готовое оформление всех уровней.
pub fn resolve_levels(levels: &[Level]) -> Vec<LevelStyle> {
    (0..LEVELS)
        .map(|at| {
            let level = levels.get(at).cloned().unwrap_or_default();
            LevelStyle {
                style: level.style,
                align: level.align.unwrap_or_default(),
                bullet: level.bullet.flatten(),
                marker: level.marker,
                margin: level.margin.unwrap_or(0),
                indent: level.indent.unwrap_or(0),
                tabs: level.tabs,
                line: level.line,
                before: level.before,
                after: level.after,
            }
        })
        .collect()
}

/// То, что фигура слайда наследует от одноимённого заполнителя.
#[derive(Debug, Default, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Inherited {
    pub frame: Option<Frame>,
    pub levels: Vec<Level>,
    pub anchor: Option<Anchor>,
    pub insets: [Option<i64>; 4],
    pub flow: Option<Flow>,
    pub wraps: Option<bool>,
    pub shrinks: Option<bool>,
    pub fill: Option<Fill>,
    pub line: Option<Line>,
    pub effects: Option<Effects>,
    pub solid: Option<Solid>,
}

impl Inherited {
    pub fn over(&self, base: &Inherited) -> Inherited {
        let mut insets = self.insets;
        for (own, base) in insets.iter_mut().zip(base.insets) {
            *own = own.or(base);
        }
        Inherited {
            frame: self.frame.or(base.frame),
            levels: levels_over(&self.levels, &base.levels),
            anchor: self.anchor.or(base.anchor),
            insets,
            flow: self.flow.or(base.flow),
            wraps: self.wraps.or(base.wraps),
            shrinks: self.shrinks.or(base.shrinks),
            fill: self.fill.clone().or_else(|| base.fill.clone()),
            line: self.line.clone().or_else(|| base.line.clone()),
            effects: self.effects.clone().or_else(|| base.effects.clone()),
            solid: self.solid.clone().or_else(|| base.solid.clone()),
        }
    }
}

/// Заполнитель макета или образца.
#[derive(Debug, Clone, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Holder {
    pub key: HolderKey,
    pub name: String,
    /// Подсказка, которую видно, пока заполнитель пуст.
    pub prompt: String,
    pub inherited: Inherited,
}

/// Образец: тема, стили текста и общие фигуры. `holders`, `shapes` и
/// `background` выводятся из страницы.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Master {
    /// Часть файла.
    pub part: String,
    pub theme: Theme,
    pub title: Vec<Level>,
    pub body: Vec<Level>,
    pub other: Vec<Level>,
    pub holders: Vec<Holder>,
    pub shapes: Vec<Shape>,
    pub background: Option<Backdrop>,
    /// Все фигуры образца вместе с заполнителями.
    pub page: Slide,
}

/// Макет. Всё, кроме части, названия, вида и образца, выводится из страницы.
#[derive(Debug, Clone, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Layout {
    /// Часть файла. У нового макета она пуста.
    pub part: String,
    pub name: String,
    /// Тип из файла: `title`, `obj`, `blank` и другие.
    pub kind: String,
    /// Номер образца.
    pub master: usize,
    pub holders: Vec<Holder>,
    pub shapes: Vec<Shape>,
    pub background: Option<Backdrop>,
    pub shows_master: bool,
    /// Собственная карта цветов вместо карты образца.
    pub map: Option<[u8; 12]>,
    /// Все фигуры макета вместе с заполнителями.
    pub page: Slide,
}

/// Свойства заполнителя слайда с учётом макета и образца.
pub fn inherited(master: &Master, layout: &Layout, key: Option<&HolderKey>) -> Inherited {
    collect(master, &master.holders, &layout.holders, key)
}

/// Свойства фигуры макета: он сам берёт их у образца.
pub fn by_layout(master: &Master, key: Option<&HolderKey>) -> Inherited {
    collect(master, &master.holders, &[], key)
}

/// Свойства фигуры образца: над ним только стили текста.
pub fn by_master(master: &Master, key: Option<&HolderKey>) -> Inherited {
    collect(master, &[], &[], key)
}

fn collect(
    master: &Master,
    bases: &[Holder],
    holders: &[Holder],
    key: Option<&HolderKey>,
) -> Inherited {
    let Some(key) = key else {
        return Inherited {
            levels: master.other.clone(),
            ..Inherited::default()
        };
    };
    let known = holders.iter().find(|known| known.key.matches(key));
    // Макет сообщает настоящий тип заполнителя, если на слайде только номер.
    let family = known.map_or(key.family(), |known| known.key.family());
    let base = bases.iter().find(|known| known.key.family() == family);
    let style = match family {
        "title" => &master.title,
        "body" => &master.body,
        _ => &master.other,
    };
    let mut output = Inherited {
        levels: style.clone(),
        ..Inherited::default()
    };
    if let Some(base) = base {
        output = base.inherited.over(&output);
    }
    if let Some(known) = known {
        output = known.inherited.over(&output);
    }
    output
}

impl Shape {
    /// Заполняет всё, что фигура берёт у макета и образца.
    pub fn inherit(&mut self, from: &Inherited) {
        if !self.own.frame {
            self.frame = from.frame.unwrap_or(self.frame);
        }
        if !self.own.fill
            && let Some(fill) = &from.fill
        {
            self.look.fill = fill.clone();
        }
        if !self.own.line
            && let Some(line) = &from.line
        {
            self.look.line = line.clone();
        }
        if !self.own.effects
            && let Some(effects) = &from.effects
        {
            self.look.effects = effects.clone();
        }
        if !self.own.solid
            && let Some(solid) = &from.solid
        {
            self.look.solid = Some(solid.clone());
        }
        let mut base = from.levels.clone();
        if let Some(color) = &self.body.color {
            // Цвет стиля фигуры важнее общего цвета текста презентации.
            let own = Level {
                style: TextStyle {
                    color: Some(color.clone()),
                    ..TextStyle::default()
                },
                ..Level::default()
            };
            base = levels_over(&vec![own; LEVELS], &base);
        }
        self.levels = resolve_levels(&levels_over(&self.body.levels, &base));
        self.anchor = self.body.anchor.or(from.anchor).unwrap_or_default();
        self.flow = self.body.flow.or(from.flow).unwrap_or_default();
        self.wraps = self.body.wraps.or(from.wraps).unwrap_or(true);
        self.shrinks = self.body.shrinks.or(from.shrinks).unwrap_or(false);
        for (at, own) in self.body.insets.iter().enumerate() {
            self.insets[at] = own.or(from.insets[at]).unwrap_or(INSETS[at]);
        }
    }
}

impl Presentation {
    /// Свойства заполнителя на макете.
    pub fn inherited(&self, layout: LayoutId, key: Option<&HolderKey>) -> Inherited {
        let Some(layout) = self.layouts.get(layout.0 as usize) else {
            return Inherited::default();
        };
        match self.masters.get(layout.master) {
            Some(master) => inherited(master, layout, key),
            None => Inherited::default(),
        }
    }
}
