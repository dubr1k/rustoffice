//! Виды условий и формулы, которыми их записывает Excel.

use ro_calc::Cell;

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Comparison {
    Greater,
    Less,
    GreaterOrEqual,
    LessOrEqual,
    Equal,
    NotEqual,
    Between,
    NotBetween,
}

impl Comparison {
    /// Нужна ли вторая граница.
    pub fn is_pair(self) -> bool {
        matches!(self, Self::Between | Self::NotBetween)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum TextMatch {
    Contains,
    Lacks,
    Begins,
    Ends,
}

/// Период, в который попадает дата ячейки.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Period {
    Yesterday,
    Today,
    Tomorrow,
    LastSevenDays,
    LastWeek,
    ThisWeek,
    NextWeek,
    LastMonth,
    ThisMonth,
    NextMonth,
}

/// Как задана граница шкалы, гистограммы или значка.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum BoundKind {
    /// Наименьшее или наибольшее значение, но не дальше нуля.
    Automatic,
    Least,
    Greatest,
    Number,
    Percent,
    Percentile,
    Formula,
}

#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Bound {
    pub kind: BoundKind,
    /// Число или формула. У наименьшего, наибольшего и автоматической пусто.
    pub value: String,
}

impl Bound {
    pub fn new(kind: BoundKind, value: impl Into<String>) -> Self {
        Self {
            kind,
            value: value.into(),
        }
    }

    pub fn of(kind: BoundKind) -> Self {
        Self::new(kind, "")
    }

    pub fn has_value(&self) -> bool {
        !matches!(
            self.kind,
            BoundKind::Automatic | BoundKind::Least | BoundKind::Greatest
        )
    }
}

/// Точка цветовой шкалы.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct ScaleStop {
    pub bound: Bound,
    pub color: [u8; 3],
}

/// Полоса в ячейке, длина которой соответствует числу.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct DataBar {
    pub low: Bound,
    pub high: Bound,
    pub color: [u8; 3],
    /// Цвет отрицательных чисел. `None` — тот же, что у остальных.
    pub negative: Option<[u8; 3]>,
    pub is_solid: bool,
    pub hides_value: bool,
    /// Длина полосы у нижней и верхней границы, проценты ширины ячейки.
    pub lengths: (u32, u32),
}

impl DataBar {
    pub fn new(color: [u8; 3]) -> Self {
        Self {
            low: Bound::of(BoundKind::Automatic),
            high: Bound::of(BoundKind::Automatic),
            color,
            negative: Some([255, 0, 0]),
            is_solid: false,
            hides_value: false,
            lengths: (0, 100),
        }
    }
}

macro_rules! icon_sets {
    ($($name:ident $file:literal $count:literal,)*) => {
        /// Наборы значков Excel 2007. Более новые хранятся в расширении файла.
        #[derive(Debug, Clone, Copy, PartialEq, Eq)]
        #[derive(serde::Serialize, serde::Deserialize)]
        pub enum IconSet { $($name,)* }

        impl IconSet {
            pub const ALL: &[Self] = &[$(Self::$name,)*];

            /// Название в файле.
            pub fn name(self) -> &'static str {
                match self { $(Self::$name => $file,)* }
            }

            /// Сколько значков в наборе.
            pub fn count(self) -> usize {
                match self { $(Self::$name => $count,)* }
            }
        }
    };
}

icon_sets! {
    Arrows3 "3Arrows" 3,
    GrayArrows3 "3ArrowsGray" 3,
    Flags3 "3Flags" 3,
    Lights3 "3TrafficLights1" 3,
    FramedLights3 "3TrafficLights2" 3,
    Signs3 "3Signs" 3,
    RoundSymbols3 "3Symbols" 3,
    Symbols3 "3Symbols2" 3,
    Arrows4 "4Arrows" 4,
    GrayArrows4 "4ArrowsGray" 4,
    RedToBlack4 "4RedToBlack" 4,
    Rating4 "4Rating" 4,
    Lights4 "4TrafficLights" 4,
    Arrows5 "5Arrows" 5,
    GrayArrows5 "5ArrowsGray" 5,
    Rating5 "5Rating" 5,
    Quarters5 "5Quarters" 5,
}

impl IconSet {
    pub fn parse(name: &str) -> Option<Self> {
        let mut all = Self::ALL.iter().copied();
        all.find(|set| set.name() == name)
    }
}

#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct IconRule {
    pub set: IconSet,
    /// Нижняя граница каждого значка, начиная с наименьшего. `true` — само
    /// значение границы уже относится к нему.
    pub bounds: Vec<(Bound, bool)>,
    pub is_reversed: bool,
    pub hides_value: bool,
}

impl IconRule {
    /// Равные доли размаха значений, как предлагает Excel.
    pub fn new(set: IconSet) -> Self {
        let count = set.count();
        let bound = |index: usize| {
            let share = (index * 100).div_ceil(count);
            // Excel округляет трети вниз: 33 и 67.
            let share = match (count, index) {
                (3, 1) => 33,
                _ => share,
            };
            (Bound::new(BoundKind::Percent, share.to_string()), true)
        };
        Self {
            set,
            bounds: (0..count).map(bound).collect(),
            is_reversed: false,
            hides_value: false,
        }
    }
}

#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub enum Condition {
    /// Значение ячейки против одной или двух границ.
    Compare {
        comparison: Comparison,
        first: String,
        second: Option<String>,
    },
    Formula(String),
    Text {
        kind: TextMatch,
        text: String,
    },
    Blank(bool),
    Error(bool),
    /// Повторяющиеся или, наоборот, единственные значения.
    Repeated {
        is_unique: bool,
    },
    /// Первые или последние по величине.
    Top {
        count: u32,
        is_percent: bool,
        is_bottom: bool,
    },
    Average {
        is_below: bool,
        includes_equal: bool,
        /// На сколько стандартных отклонений дальше среднего.
        deviations: u32,
    },
    Period(Period),
    Scale(Vec<ScaleStop>),
    Bar(DataBar),
    Icons(IconRule),
    /// Вид правила, которого модель не знает.
    Foreign(String),
}

fn quoted(text: &str) -> String {
    format!("\"{}\"", text.replace('"', "\"\""))
}

impl Condition {
    /// Меняет ли правило шрифт, заливку и границы. Шкала, полоса и значки
    /// рисуют своё.
    pub fn has_format(&self) -> bool {
        !matches!(
            self,
            Self::Scale(_) | Self::Bar(_) | Self::Icons(_) | Self::Foreign(_)
        )
    }

    /// Формула, которую Excel хранит рядом с условием. Относится к ячейке
    /// `corner`.
    pub fn file_formula(&self, corner: Cell) -> Option<String> {
        let cell = corner.to_string();
        Some(match self {
            Self::Formula(text) => text.clone(),
            Self::Text { kind, text } => {
                let text = quoted(text);
                match kind {
                    TextMatch::Contains => format!("NOT(ISERROR(SEARCH({text},{cell})))"),
                    TextMatch::Lacks => format!("ISERROR(SEARCH({text},{cell}))"),
                    TextMatch::Begins => format!("LEFT({cell},LEN({text}))={text}"),
                    TextMatch::Ends => format!("RIGHT({cell},LEN({text}))={text}"),
                }
            }
            Self::Blank(true) => format!("LEN(TRIM({cell}))=0"),
            Self::Blank(false) => format!("LEN(TRIM({cell}))>0"),
            Self::Error(true) => format!("ISERROR({cell})"),
            Self::Error(false) => format!("NOT(ISERROR({cell}))"),
            Self::Period(period) => period.formula(&cell),
            _ => return None,
        })
    }

    /// Формула проверки: истина означает, что ячейка подходит. `None`, если
    /// условие сравнивает ячейку с остальными в области.
    pub(crate) fn test(&self, corner: Cell) -> Option<String> {
        let Self::Compare {
            comparison,
            first,
            second,
        } = self
        else {
            return self.file_formula(corner);
        };
        let second = second.as_deref().unwrap_or(first);
        let sign = match comparison {
            Comparison::Greater => ">",
            Comparison::Less => "<",
            Comparison::GreaterOrEqual => ">=",
            Comparison::LessOrEqual => "<=",
            Comparison::Equal => "=",
            Comparison::NotEqual => "<>",
            // Границы могут стоять в любом порядке.
            Comparison::Between | Comparison::NotBetween => {
                let inside = format!(
                    "OR(AND({corner}>=({first}),{corner}<=({second})),\
                     AND({corner}>=({second}),{corner}<=({first})))"
                );
                return Some(match comparison {
                    Comparison::Between => inside,
                    _ => format!("NOT({inside})"),
                });
            }
        };
        Some(format!("{corner}{sign}({first})"))
    }

    /// Границы шкалы, гистограммы или значков.
    pub fn bounds(&self) -> Vec<&Bound> {
        match self {
            Self::Scale(stops) => stops.iter().map(|stop| &stop.bound).collect(),
            Self::Bar(bar) => vec![&bar.low, &bar.high],
            Self::Icons(icons) => icons.bounds.iter().map(|(bound, _)| bound).collect(),
            _ => Vec::new(),
        }
    }

    /// Формулы, ссылки которых идут за ячейками.
    pub(crate) fn formulas(&self) -> impl Iterator<Item = &String> {
        let own: Vec<&String> = match self {
            Self::Compare { first, second, .. } => [first].into_iter().chain(second).collect(),
            Self::Formula(text) => vec![text],
            _ => {
                let bounds = self.bounds().into_iter();
                bounds
                    .filter(|bound| bound.has_value())
                    .map(|bound| &bound.value)
                    .collect()
            }
        };
        own.into_iter()
    }

    pub(crate) fn formulas_mut(&mut self) -> Vec<&mut String> {
        match self {
            Self::Compare { first, second, .. } => [first].into_iter().chain(second).collect(),
            Self::Formula(text) => vec![text],
            _ => {
                let bounds = self.bounds_mut().into_iter();
                let filled = bounds.filter(|bound| bound.has_value());
                filled.map(|bound| &mut bound.value).collect()
            }
        }
    }

    pub fn bounds_mut(&mut self) -> Vec<&mut Bound> {
        match self {
            Self::Scale(stops) => stops.iter_mut().map(|stop| &mut stop.bound).collect(),
            Self::Bar(bar) => vec![&mut bar.low, &mut bar.high],
            Self::Icons(icons) => icons.bounds.iter_mut().map(|(bound, _)| bound).collect(),
            _ => Vec::new(),
        }
    }
}

impl Period {
    fn formula(self, cell: &str) -> String {
        let month = |shift: &str| {
            format!(
                "AND(MONTH({cell})=MONTH(EDATE(TODAY(),{shift})),YEAR({cell})=YEAR(EDATE(TODAY(),{shift})))"
            )
        };
        match self {
            Self::Yesterday => format!("FLOOR({cell},1)=TODAY()-1"),
            Self::Today => format!("FLOOR({cell},1)=TODAY()"),
            Self::Tomorrow => format!("FLOOR({cell},1)=TODAY()+1"),
            Self::LastSevenDays => {
                format!("AND(TODAY()-FLOOR({cell},1)<=6,FLOOR({cell},1)<=TODAY())")
            }
            Self::LastWeek => format!(
                "AND(TODAY()-ROUNDDOWN({cell},0)>=(WEEKDAY(TODAY())),TODAY()-ROUNDDOWN({cell},0)<(WEEKDAY(TODAY())+7))"
            ),
            Self::ThisWeek => format!(
                "AND(TODAY()-ROUNDDOWN({cell},0)<=WEEKDAY(TODAY())-1,ROUNDDOWN({cell},0)-TODAY()<=7-WEEKDAY(TODAY()))"
            ),
            Self::NextWeek => format!(
                "AND(ROUNDDOWN({cell},0)-TODAY()>(7-WEEKDAY(TODAY())),ROUNDDOWN({cell},0)-TODAY()<=(14-WEEKDAY(TODAY())))"
            ),
            Self::LastMonth => month("0-1"),
            Self::ThisMonth => {
                format!("AND(MONTH({cell})=MONTH(TODAY()),YEAR({cell})=YEAR(TODAY()))")
            }
            Self::NextMonth => month("0+1"),
        }
    }
}
