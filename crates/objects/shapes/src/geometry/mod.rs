//! Контур фигуры: готовая фигура стандарта или собственный.

mod evaluate;
mod presets;

use std::sync::Arc;

pub use evaluate::{Figure, Outline, Segment};
pub use presets::names as preset_names;

const EMU_PER_POINT: f64 = 12_700.0;

/// Формула `name = fmla`. Первое слово — действие, остальные — его величины.
#[derive(Debug, Clone, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub struct Guide {
    pub name: String,
    pub formula: Vec<String>,
}

/// Точка, за которую меняют форму.
#[derive(Debug, Clone, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub struct Handle {
    pub x: String,
    pub y: String,
    pub axes: [Option<HandleAxis>; 2],
    /// Первая ось — радиус, вторая — угол.
    pub is_polar: bool,
}

/// Какую величину меняет ось и в каких пределах.
#[derive(Debug, Clone, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub struct HandleAxis {
    pub guide: String,
    pub min: String,
    pub max: String,
}

/// Поправка к заливке части фигуры: грани куба светлее и темнее.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Hash, Default, serde::Serialize, serde::Deserialize,
)]
pub enum Shade {
    #[default]
    Normal,
    None,
    Lighten,
    LightenLess,
    Darken,
    DarkenLess,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub enum Step {
    Move([String; 2]),
    Line([String; 2]),
    Quadratic([String; 4]),
    Cubic([String; 6]),
    /// Радиусы, начальный угол и поворот.
    Arc([String; 4]),
    Close,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub struct PathDefinition {
    /// Собственный размер контура. Без него координаты совпадают с фигурой.
    pub width: Option<i64>,
    pub height: Option<i64>,
    pub shade: Shade,
    pub is_stroked: bool,
    pub steps: Vec<Step>,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, Default, serde::Serialize, serde::Deserialize)]
pub struct Definition {
    pub adjust: Vec<Guide>,
    pub guides: Vec<Guide>,
    pub handles: Vec<Handle>,
    /// Область текста: левый, верхний, правый и нижний край.
    pub text: Option<[String; 4]>,
    pub paths: Vec<PathDefinition>,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub enum Geometry {
    /// Имя из стандарта и изменённые величины.
    Preset {
        name: String,
        adjust: Vec<(String, i64)>,
    },
    Custom(Arc<Definition>),
}

impl Default for Geometry {
    fn default() -> Self {
        Self::preset("rect")
    }
}

impl Geometry {
    pub fn preset(name: &str) -> Self {
        Self::Preset {
            name: name.to_owned(),
            adjust: Vec::new(),
        }
    }

    /// Имя готовой фигуры.
    pub fn name(&self) -> Option<&str> {
        match self {
            Self::Preset { name, .. } => Some(name),
            Self::Custom(_) => None,
        }
    }

    pub fn is_rectangle(&self) -> bool {
        self.name() == Some("rect")
    }

    /// Линия или соединитель: внутри контура ничего нет.
    pub fn is_open(&self) -> bool {
        self.name()
            .is_some_and(|name| matches!(name, "line" | "lineInv") || name.contains("Connector"))
    }

    /// Все величины готовой фигуры по порядку стандарта, вместе с обычными.
    pub fn adjustments(&self) -> Vec<(String, i64)> {
        let Self::Preset { name, adjust } = self else {
            return Vec::new();
        };
        let Some(definition) = presets::find(name) else {
            return adjust.clone();
        };
        let known = definition.adjust.iter().map(|guide| {
            let own = adjust.iter().find(|(name, _)| *name == guide.name);
            let usual = guide.formula.last().and_then(|word| word.parse().ok());
            let value = own.map(|(_, value)| *value).or(usual);
            (guide.name.clone(), value.unwrap_or_default())
        });
        known.collect()
    }

    /// Контур под размер фигуры в пунктах. Незнакомое имя рисуется
    /// прямоугольником.
    pub fn outline(&self, width: f64, height: f64) -> Outline {
        self.outline_in((width, height), EMU_PER_POINT)
    }

    /// То же в других единицах: `unit` — сколько в единице EMU.
    pub fn outline_in(&self, size: (f64, f64), unit: f64) -> Outline {
        match self {
            Self::Preset { name, adjust } => {
                let definition = presets::find(name).or_else(|| presets::find("rect"));
                definition.map_or_else(Outline::default, |definition| {
                    evaluate::outline(&definition, adjust, size, unit)
                })
            }
            Self::Custom(definition) => evaluate::outline(definition, &[], size, unit),
        }
    }

    /// Точки изменения формы на фигуре этого размера.
    pub fn handles(&self, width: f64, height: f64) -> Vec<(f64, f64)> {
        let Self::Preset { name, adjust } = self else {
            return Vec::new();
        };
        presets::find(name).map_or(Vec::new(), |definition| {
            evaluate::handles(&definition, adjust, width, height)
        })
    }

    /// Форма после перетаскивания точки `index` в новое место.
    pub fn adjusted(&self, index: usize, to: (f64, f64), width: f64, height: f64) -> Self {
        let Self::Preset { name, adjust } = self else {
            return self.clone();
        };
        let Some(definition) = presets::find(name) else {
            return self.clone();
        };
        Self::Preset {
            name: name.clone(),
            adjust: evaluate::adjusted(&definition, adjust, index, to, width, height),
        }
    }
}
