use std::collections::BTreeMap;

use crate::Scheme;

#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Hash, Default, serde::Serialize, serde::Deserialize,
)]
pub enum ChartKind {
    #[default]
    Column,
    Bar,
    Line,
    Area,
    /// Круговая, а с отверстием — кольцевая.
    Pie,
    Scatter,
    Bubble,
    Radar,
    /// Биржевая: наибольшая, наименьшая цена и цена закрытия, перед ними
    /// может стоять цена открытия.
    Stock,
}

impl ChartKind {
    pub const ALL: [Self; 9] = [
        Self::Column,
        Self::Bar,
        Self::Line,
        Self::Area,
        Self::Pie,
        Self::Scatter,
        Self::Bubble,
        Self::Radar,
        Self::Stock,
    ];

    /// Есть ли у диаграммы накопление и доли.
    pub fn stacks(self) -> bool {
        matches!(self, Self::Column | Self::Bar | Self::Line | Self::Area)
    }

    /// Есть ли у диаграммы оси с названиями.
    pub fn has_axes(self) -> bool {
        !matches!(self, Self::Pie | Self::Radar)
    }

    /// Рисуется ли ряд линией и маркерами.
    pub fn is_traced(self) -> bool {
        matches!(self, Self::Line | Self::Scatter | Self::Radar)
    }

    /// Положение точек задают числа, а не порядок категорий.
    pub fn is_numeric(self) -> bool {
        matches!(self, Self::Scatter | Self::Bubble)
    }

    /// Можно ли показать ряд этого вида поверх диаграммы вида `base`.
    pub fn overlays(self, base: Self) -> bool {
        let is_upright = |kind| matches!(kind, Self::Column | Self::Line | Self::Area);
        is_upright(self) && is_upright(base)
    }
}

#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Hash, Default, serde::Serialize, serde::Deserialize,
)]
pub enum Grouping {
    #[default]
    Clustered,
    Stacked,
    /// Доли от суммы в каждой категории.
    Percent,
}

/// Сторона, у которой стоит легенда.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Hash, Default, serde::Serialize, serde::Deserialize,
)]
pub enum Side {
    #[default]
    Right,
    Left,
    Top,
    Bottom,
}

/// Диапазон исходных ячеек и значения, прочитанные из него последними.
#[derive(Debug, Clone, PartialEq, Default, serde::Serialize, serde::Deserialize)]
pub struct DataRange<T> {
    /// Ссылка в английской записи без знака равенства: `Итоги!$B$2:$B$4`.
    pub formula: Option<String>,
    pub points: Vec<T>,
}

/// Что подписано у каждой точки.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
pub struct Labels {
    pub value: bool,
    pub percent: bool,
    pub category: bool,
}

impl Labels {
    pub fn is_empty(self) -> bool {
        self == Self::default()
    }
}

/// Как проведён ряд графика и точечной диаграммы.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Trace {
    pub line: bool,
    pub marker: bool,
    pub smooth: bool,
}

impl Default for Trace {
    fn default() -> Self {
        Self {
            line: true,
            marker: true,
            smooth: false,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Default, serde::Serialize, serde::Deserialize)]
pub struct Series {
    pub name: DataRange<String>,
    pub categories: DataRange<String>,
    /// Числовые координаты X у точечной диаграммы.
    pub positions: DataRange<Option<f64>>,
    pub values: DataRange<Option<f64>>,
    /// Площади кругов пузырьковой диаграммы.
    pub sizes: DataRange<Option<f64>>,
    pub color: Option<[u8; 3]>,
    /// Собственные цвета отдельных точек по их номерам.
    pub colors: BTreeMap<usize, [u8; 3]>,
    /// Подписи точек, если у ряда они свои.
    pub labels: Option<Labels>,
    pub trace: Trace,
    /// Вид ряда, если он не такой, как у всей диаграммы.
    pub overlay: Option<ChartKind>,
    /// Ряд отложен по второй оси значений, справа.
    pub is_secondary: bool,
    /// Номер ряда в исходном файле.
    pub origin: Option<usize>,
    /// Номер цвета в палитре: файл хранит его отдельно от порядка рядов. Без
    /// него берётся место ряда.
    pub accent: Option<usize>,
}

impl Series {
    pub fn title(&self) -> String {
        self.name.points.join(" ")
    }
}

/// Ось значений и её подписи.
#[derive(Debug, Clone, PartialEq, Default, serde::Serialize, serde::Deserialize)]
pub struct AxisLook {
    pub title: Option<String>,
    /// Заданные границы. Без них ось подбирается по данным.
    pub low: Option<f64>,
    pub high: Option<f64>,
    /// Линии сетки от делений этой оси.
    pub grid: bool,
    /// Ось убрана с диаграммы.
    pub is_hidden: bool,
}

#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Chart {
    pub kind: ChartKind,
    pub grouping: Grouping,
    pub title: Option<String>,
    pub series: Vec<Series>,
    pub legend: Option<Side>,
    /// Подписи точек всех рядов.
    pub labels: Labels,
    /// Точки единственного ряда разного цвета.
    pub varies: bool,
    /// Радиус отверстия кольца в долях радиуса.
    pub hole: f64,
    /// Значения показываются в процентах.
    pub is_percent: bool,
    /// Ось категорий или X.
    pub across: AxisLook,
    /// Ось значений или Y.
    pub up: AxisLook,
    /// Вторая ось значений, если ею пользуются ряды.
    pub second: AxisLook,
    /// Промежуток между группами столбцов в долях ширины столбца.
    pub gap: f64,
    /// Нахлёст соседних столбцов в долях их ширины.
    pub overlap: f64,
    pub scheme: Scheme,
    /// Цвета рядов из темы документа. Без них берётся палитра программы.
    pub accents: Vec<[u8; 3]>,
    /// Фон диаграммы и поле графика. `None` — прозрачные.
    pub background: Option<[u8; 3]>,
    pub field: Option<[u8; 3]>,
    /// Цвет надписей.
    pub ink: Option<[u8; 3]>,
}

impl Default for Chart {
    fn default() -> Self {
        Self {
            kind: ChartKind::default(),
            grouping: Grouping::default(),
            title: None,
            series: Vec::new(),
            legend: None,
            labels: Labels::default(),
            varies: false,
            hole: 0.0,
            is_percent: false,
            across: AxisLook::default(),
            up: AxisLook {
                grid: true,
                ..AxisLook::default()
            },
            second: AxisLook::default(),
            gap: 1.5,
            overlap: 0.0,
            scheme: Scheme::default(),
            accents: Vec::new(),
            background: None,
            field: None,
            ink: None,
        }
    }
}

impl Chart {
    /// Подписи категорий берутся из первого ряда, где они заданы.
    pub fn categories(&self) -> Vec<String> {
        let count = self
            .series
            .iter()
            .map(|series| series.values.points.len())
            .max()
            .unwrap_or(0);
        let named = self
            .series
            .iter()
            .find(|series| !series.categories.points.is_empty());
        (0..count)
            .map(|index| {
                named
                    .and_then(|series| series.categories.points.get(index).cloned())
                    .unwrap_or_else(|| (index + 1).to_string())
            })
            .collect()
    }

    /// Каждая точка единственного ряда окрашена по-своему.
    pub fn is_varied(&self) -> bool {
        self.kind == ChartKind::Pie || self.varies && self.series.len() == 1
    }

    /// Сколько разных цветов нужно диаграмме.
    pub fn shades(&self) -> usize {
        match self.is_varied() {
            true => self
                .series
                .first()
                .map_or(1, |series| series.values.points.len()),
            false => self.series.len(),
        }
    }

    /// Вид ряда с учётом наложения.
    pub fn kind_of(&self, series: usize) -> ChartKind {
        let own = self.series.get(series).and_then(|own| own.overlay);
        own.filter(|kind| kind.overlays(self.kind))
            .unwrap_or(self.kind)
    }
}
