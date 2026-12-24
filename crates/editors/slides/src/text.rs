use std::ops::Range;

use ro_shapes::Color;

use crate::{EditError, Link};

/// Перевод строки внутри абзаца.
pub const LINE_BREAK: char = '\u{B}';

#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Hash, Default, serde::Serialize, serde::Deserialize,
)]
pub enum Align {
    #[default]
    Start,
    Center,
    End,
    Justify,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Bullet {
    Text(String),
    Number(Count),
}

/// Порядковый номер абзаца.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Count {
    /// Образец, в котором `%` заменяется номером.
    pub sample: String,
    pub digits: Digits,
    /// Номер первого абзаца подряд.
    pub start: u32,
}

/// Чем записан номер.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Digits {
    #[default]
    Arabic,
    SmallLetters,
    Letters,
    SmallRoman,
    Roman,
}

impl From<&str> for Count {
    /// Обычные числа с единицы.
    fn from(sample: &str) -> Self {
        Self {
            sample: sample.to_owned(),
            digits: Digits::Arabic,
            start: 1,
        }
    }
}

impl Count {
    /// Номер на слайде.
    pub fn label(&self, number: u32) -> String {
        let number = match self.digits {
            Digits::Arabic => number.to_string(),
            Digits::SmallLetters => letters(number).to_lowercase(),
            Digits::Letters => letters(number),
            Digits::SmallRoman => roman(number).to_lowercase(),
            Digits::Roman => roman(number),
        };
        self.sample.replace('%', &number)
    }
}

/// A…Z, AA…AZ и дальше.
fn letters(mut number: u32) -> String {
    let mut output = Vec::new();
    while number > 0 {
        number -= 1;
        output.push(char::from(b'A' + (number % 26) as u8));
        number /= 26;
    }
    output.iter().rev().collect()
}

fn roman(number: u32) -> String {
    const SIGNS: [(u32, &str); 13] = [
        (1000, "M"),
        (900, "CM"),
        (500, "D"),
        (400, "CD"),
        (100, "C"),
        (90, "XC"),
        (50, "L"),
        (40, "XL"),
        (10, "X"),
        (9, "IX"),
        (5, "V"),
        (4, "IV"),
        (1, "I"),
    ];
    // Начало счёта ограничено, поэтому тысяч немного.
    let mut left = number.min(39_999);
    let mut output = String::new();
    for (value, sign) in SIGNS {
        while left >= value {
            output.push_str(sign);
            left -= value;
        }
    }
    output
}

/// Прописные буквы, которыми показывают строчный текст.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub enum Caps {
    None,
    Small,
    All,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum MarkerSize {
    /// Доля кегля текста в тысячных процента.
    Percent(u32),
    /// Сотые доли пункта.
    Exact(u32),
}

/// Вид маркера. Внутреннее `None` означает «как у текста».
#[derive(Debug, Clone, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Marker {
    pub color: Option<Option<Color>>,
    pub size: Option<Option<MarkerSize>>,
    pub font: Option<Option<String>>,
}

impl Marker {
    pub fn over(&self, base: &Self) -> Self {
        Self {
            color: self.color.clone().or_else(|| base.color.clone()),
            size: self.size.or(base.size),
            font: self.font.clone().or_else(|| base.font.clone()),
        }
    }
}

/// Что встаёт на позицию табуляции.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum TabKind {
    #[default]
    Start,
    Center,
    End,
    /// Разделитель дробной части.
    Decimal,
}

/// Позиция табуляции в EMU от края текста фигуры.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct TabStop {
    pub at: i64,
    pub kind: TabKind,
}

/// Табуляция абзаца или уровня.
#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Tabs {
    /// Шаг после последней позиции. Без него — дюйм.
    pub step: Option<i64>,
    /// Позиции слева направо. Пустой список отменяет позиции уровня.
    pub stops: Option<Vec<TabStop>>,
}

impl Tabs {
    pub fn over(&self, base: &Self) -> Self {
        Self {
            step: self.step.or(base.step),
            stops: self.stops.clone().or_else(|| base.stops.clone()),
        }
    }
}

/// Межстрочный интервал или отступ между абзацами.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Spacing {
    /// Доля высоты строки в тысячных процента.
    Percent(u32),
    /// Сотые доли пункта.
    Exact(u32),
}

/// Оформление уровня списка, унаследованное от образца, макета и фигуры.
#[derive(Debug, Clone, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct LevelStyle {
    pub style: TextStyle,
    pub align: Align,
    pub bullet: Option<Bullet>,
    pub marker: Marker,
    /// Отступ текста и выступ первой строки в EMU.
    pub margin: i64,
    pub indent: i64,
    pub tabs: Tabs,
    pub line: Option<Spacing>,
    /// Отступ перед абзацем.
    pub before: Option<Spacing>,
    pub after: Option<Spacing>,
}

#[derive(Debug, Clone, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct TextStyle {
    pub bold: Option<bool>,
    pub italic: Option<bool>,
    pub underline: Option<bool>,
    /// Кегль в сотых долях пункта, как в DrawingML.
    pub centipoints: Option<u32>,
    pub strike: Option<bool>,
    /// Сдвиг над строкой или под неё в стотысячных долях кегля.
    pub baseline: Option<i32>,
    pub color: Option<Color>,
    /// Имя шрифта или ссылка на тему вроде `+mn-lt`.
    pub font: Option<String>,
    pub caps: Option<Caps>,
}

impl TextStyle {
    /// Накладывает стиль на базовый: заданные здесь свойства важнее.
    pub fn over(&self, base: &TextStyle) -> TextStyle {
        TextStyle {
            bold: self.bold.or(base.bold),
            italic: self.italic.or(base.italic),
            underline: self.underline.or(base.underline),
            centipoints: self.centipoints.or(base.centipoints),
            strike: self.strike.or(base.strike),
            baseline: self.baseline.or(base.baseline),
            color: self.color.clone().or_else(|| base.color.clone()),
            font: self.font.clone().or_else(|| base.font.clone()),
            caps: self.caps.or(base.caps),
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct TextRun {
    pub text: String,
    pub style: TextStyle,
    /// Номер участка в исходной фигуре.
    pub origin: Option<u32>,
    /// Поле или формула: текст вычисляет PowerPoint, менять его нельзя.
    pub locked: bool,
    /// Поле с номером слайда. Обновляется при перестановке.
    pub is_number: bool,
    /// Переход по щелчку во время показа.
    pub link: Option<Link>,
    /// Обновляемая дата или время PowerPoint, индекс от 0 до 12.
    /// Обычная надпись с датой остаётся текстом.
    #[serde(default)]
    pub date_format: Option<u8>,
}

#[derive(Debug, Clone, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct TextParagraph {
    pub runs: Vec<TextRun>,
    pub level: u8,
    /// Прямое выравнивание. `None` означает «как в уровне».
    pub align: Option<Align>,
    /// `Some(None)` отключает маркер уровня.
    pub bullet: Option<Option<Bullet>>,
    pub marker: Marker,
    pub line: Option<Spacing>,
    pub before: Option<Spacing>,
    pub after: Option<Spacing>,
    /// Собственные отступ и выступ первой строки в EMU.
    pub margin: Option<i64>,
    pub indent: Option<i64>,
    pub tabs: Tabs,
    /// Номер абзаца в исходной фигуре. У новых абзацев его нет.
    pub origin: Option<u32>,
}

impl TextParagraph {
    pub fn plain(text: &str) -> Self {
        Self {
            runs: vec![TextRun {
                text: text.into(),
                ..TextRun::default()
            }],
            ..Self::default()
        }
    }

    /// Ставит маркер или номер и отступ под него. `None` убирает список.
    pub fn set_bullet(&mut self, bullet: Option<Bullet>) {
        const STEP: i64 = 342_900;
        let left = STEP * (i64::from(self.level) + 1);
        (self.margin, self.indent) = match bullet {
            Some(_) => (Some(left), Some(-STEP)),
            None => (Some(0), Some(0)),
        };
        // Знак набран обычным шрифтом, даже если у уровня был Wingdings.
        self.marker.font = bullet.as_ref().map(|bullet| match bullet {
            Bullet::Text(_) => Some("Arial".to_owned()),
            Bullet::Number(_) => None,
        });
        self.bullet = Some(bullet);
    }

    /// Новый текст в прежнем оформлении: строка на абзац.
    pub fn rewrite(source: &[Self], text: &str) -> Result<Vec<Self>, EditError> {
        let mut lines: Vec<&str> = text.lines().collect();
        if lines.is_empty() {
            lines.push("");
        }
        let last = source.last();
        let lines = lines.iter().enumerate();
        lines
            .map(|(index, line)| match source.get(index) {
                Some(paragraph) => paragraph.replace(0..paragraph.len(), line),
                None => {
                    let template = last.cloned().unwrap_or_default();
                    Ok(Self {
                        origin: None,
                        ..template.replace(0..template.len(), line)?
                    })
                }
            })
            .collect()
    }

    pub fn text(&self) -> String {
        self.runs.iter().map(|run| run.text.as_str()).collect()
    }

    pub fn len(&self) -> usize {
        self.runs.iter().map(|run| run.text.len()).sum()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Заменяет диапазон. Новый текст получает стиль первого затронутого участка.
    pub(crate) fn replace(&self, range: Range<usize>, with: &str) -> Result<Self, EditError> {
        if self.text().get(range.clone()).is_none() {
            return Err(EditError::InvalidRange {
                start: range.start,
                end: range.end,
            });
        }
        let fresh = |text: &str, style: &TextStyle| TextRun {
            text: text.into(),
            style: style.clone(),
            ..TextRun::default()
        };
        let mut runs: Vec<TextRun> = Vec::with_capacity(self.runs.len());
        let mut pending = Some(with).filter(|with| !with.is_empty());
        let mut start = 0;
        let last = self.runs.len().saturating_sub(1);
        for (index, run) in self.runs.iter().enumerate() {
            let end = start + run.text.len();
            let mut run = run.clone();
            if run.locked {
                if range.start < end && range.end > start {
                    return Err(EditError::Locked(run.text));
                }
                // Текст перед полем становится отдельным участком.
                if range.end <= start
                    && let Some(text) = pending.take()
                {
                    runs.push(fresh(text, &run.style));
                }
            } else {
                let from = range.start.clamp(start, end) - start;
                let to = range.end.clamp(start, end) - start;
                let touches = range.start < end
                    || (range.start == end && (range.is_empty() || index == last));
                let insert = if touches {
                    pending.take().unwrap_or("")
                } else {
                    ""
                };
                run.text.replace_range(from..to, insert);
            }
            runs.push(run);
            start = end;
        }
        if let Some(text) = pending {
            let style = runs.last().map(|run| run.style.clone());
            runs.push(fresh(text, &style.unwrap_or_default()));
        }
        Ok(Self {
            runs,
            ..self.clone()
        })
    }

    /// Делит участки на границах диапазона и меняет их стиль.
    pub(crate) fn restyle(
        &self,
        range: Range<usize>,
        change: impl Fn(&mut TextStyle),
    ) -> Result<Self, EditError> {
        self.change_runs(range, |run| change(&mut run.style))
    }

    /// Ставит ссылку на диапазон. Поля и формулы её не получают.
    pub(crate) fn relink(&self, range: Range<usize>, link: &Link) -> Result<Self, EditError> {
        self.change_runs(range, |run| {
            if !run.locked {
                run.link = Some(link.clone());
                // Прежняя запись участка несла бы прежнюю ссылку.
                run.origin = None;
            }
        })
    }

    fn change_runs(
        &self,
        range: Range<usize>,
        change: impl Fn(&mut TextRun),
    ) -> Result<Self, EditError> {
        if self.text().get(range.clone()).is_none() {
            return Err(EditError::InvalidRange {
                start: range.start,
                end: range.end,
            });
        }
        let mut runs = Vec::with_capacity(self.runs.len() + 2);
        let mut start = 0;
        for run in &self.runs {
            let end = start + run.text.len();
            let from = range.start.clamp(start, end) - start;
            let to = range.end.clamp(start, end) - start;
            let cuts = if run.locked && from < to {
                [0, 0, run.text.len(), run.text.len()]
            } else {
                [0, from, to, run.text.len()]
            };
            for (part, cut) in cuts.windows(2).enumerate() {
                if cut[0] == cut[1] && !run.text.is_empty() {
                    continue;
                }
                let mut piece = run.clone();
                piece.text = run.text[cut[0]..cut[1]].to_owned();
                if part == 1 {
                    change(&mut piece);
                }
                runs.push(piece);
                if run.text.is_empty() {
                    break;
                }
            }
            start = end;
        }
        Ok(Self {
            runs,
            ..self.clone()
        })
    }

    /// Делит абзац. Поля и формулы целиком переходят в одну из частей.
    pub(crate) fn split(&self, offset: usize) -> Result<(Self, Self), EditError> {
        if !self.text().is_char_boundary(offset) || offset > self.len() {
            return Err(EditError::InvalidRange {
                start: offset,
                end: offset,
            });
        }
        let (mut head, mut tail) = (Vec::new(), Vec::new());
        let mut start = 0;
        for run in &self.runs {
            let end = start + run.text.len();
            if end <= offset {
                head.push(run.clone());
            } else if start >= offset {
                tail.push(run.clone());
            } else if run.locked {
                return Err(EditError::Locked(run.text.clone()));
            } else {
                let (left, right) = run.text.split_at(offset - start);
                let piece = |text: &str| TextRun {
                    text: text.into(),
                    ..run.clone()
                };
                head.push(piece(left));
                tail.push(piece(right));
            }
            start = end;
        }
        // Пустая часть помнит оформление соседнего участка.
        let empty = |run: Option<&TextRun>| {
            run.map(|run| TextRun {
                text: String::new(),
                link: run.link.clone(),
                locked: false,
                is_number: false,
                date_format: None,
                origin: run.origin.filter(|_| !run.locked),
                style: run.style.clone(),
            })
        };
        if head.is_empty() {
            head.extend(empty(tail.first()));
        }
        if tail.is_empty() {
            tail.extend(empty(head.last()));
        }
        let head = Self {
            runs: head,
            ..self.clone()
        };
        let tail = Self {
            runs: tail,
            origin: None,
            ..self.clone()
        };
        Ok((head, tail))
    }
}
