//! Текст внутри фигуры.

use ro_shapes::Color;

/// Перенос строки внутри абзаца.
pub const BREAK: char = '\u{b}';

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
pub enum Side {
    #[default]
    Start,
    Center,
    End,
    Justify,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
pub enum Anchor {
    #[default]
    Top,
    Middle,
    Bottom,
}

/// Направление строк.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
pub enum Flow {
    #[default]
    Horizontal,
    Down,
    Up,
}

#[derive(Debug, Clone, PartialEq, Default, serde::Serialize, serde::Deserialize)]
pub struct Style {
    /// Кегль в сотых долях пункта.
    pub size: u32,
    pub bold: bool,
    pub italic: bool,
    pub underline: bool,
    pub strike: bool,
    /// Без указания текст чёрный.
    pub color: Option<Color>,
    /// Без указания берётся шрифт темы.
    pub font: Option<String>,
}

impl Style {
    pub fn sized(size: u32) -> Self {
        Self {
            size,
            ..Self::default()
        }
    }
}

#[derive(Debug, Clone, PartialEq, Default, serde::Serialize, serde::Deserialize)]
pub struct Run {
    pub text: String,
    pub style: Style,
}

#[derive(Debug, Clone, PartialEq, Default, serde::Serialize, serde::Deserialize)]
pub struct Paragraph {
    pub side: Side,
    pub runs: Vec<Run>,
    /// Оформление пустого абзаца. У непустого совпадает с последним участком.
    pub mark: Style,
}

impl Paragraph {
    pub fn new(side: Side, runs: Vec<Run>, mark: Style) -> Self {
        let mark = runs.last().map_or(mark, |run| run.style.clone());
        Self { side, runs, mark }
    }

    pub fn text(&self) -> String {
        self.runs.iter().map(|run| run.text.as_str()).collect()
    }

    /// Оформление, которое получит новый текст этого абзаца.
    pub fn style(&self) -> &Style {
        self.runs.first().map_or(&self.mark, |run| &run.style)
    }

    /// Абзац с другим текстом и прежним оформлением.
    pub fn with_text(&self, text: &str) -> Self {
        let style = self.style().clone();
        let run = (!text.is_empty()).then(|| Run {
            text: text.to_owned(),
            style: style.clone(),
        });
        Self::new(self.side, run.into_iter().collect(), style)
    }

    pub(crate) fn restyle(&mut self, change: impl Fn(&mut Style)) {
        for run in &mut self.runs {
            change(&mut run.style);
        }
        change(&mut self.mark);
    }
}

#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Body {
    pub paragraphs: Vec<Paragraph>,
    pub anchor: Anchor,
    /// Поля в EMU: слева, сверху, справа, снизу.
    pub insets: [i64; 4],
    pub wraps: bool,
    pub flow: Flow,
}

impl Default for Body {
    fn default() -> Self {
        Self {
            paragraphs: Vec::new(),
            anchor: Anchor::Top,
            insets: [91_440, 45_720, 91_440, 45_720],
            wraps: true,
            flow: Flow::Horizontal,
        }
    }
}

impl Body {
    /// Абзацы через перевод строки.
    pub fn text(&self) -> String {
        let all: Vec<String> = self.paragraphs.iter().map(Paragraph::text).collect();
        all.join("\n").replace(BREAK, "\n")
    }

    /// Оформление, которое показывает панель.
    pub fn style(&self) -> Style {
        let first = self.paragraphs.first();
        first.map_or_else(Style::default, |own| own.style().clone())
    }

    /// Заменяет текст. Неизменённые абзацы сохраняют своё оформление, новые
    /// получают его от абзаца на том же месте или от последнего.
    pub(crate) fn set_text(&mut self, text: &str) {
        if self.text() == text {
            return;
        }
        let known = std::mem::take(&mut self.paragraphs);
        let plain = Paragraph::default();
        let last = known.last().unwrap_or(&plain);
        let lines = text.split('\n').enumerate();
        self.paragraphs = lines
            .map(|(index, line)| {
                let own = known.get(index).unwrap_or(last);
                match own.text() == line {
                    true => own.clone(),
                    false => own.with_text(line),
                }
            })
            .collect();
    }
}
