//! Поля операции `format` и их смысл для каждого вида документов.

use ro_documents::DocumentKind::{self, Sheets, Slides, Writer};
use ro_i18n::{Language, Phrase, tr};
use serde::{Deserialize, Serialize};

use crate::{CommandError, ErrorCode};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TextAlign {
    Start,
    Center,
    End,
    Justify,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ListStyle {
    None,
    Bullets,
    Numbers,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CellAlign {
    Top,
    Center,
    Bottom,
}

/// Не указанные свойства сохраняются.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Formatting {
    pub at: String,
    /// Часть текста, к которой относится оформление символов.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub find: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bold: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub italic: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub underline: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub strike: Option<bool>,
    /// Кегль в пунктах.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub size: Option<f64>,
    /// Имя шрифта.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub font: Option<String>,
    /// `#RRGGBB`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color: Option<String>,
    /// Заливка ячеек: `#RRGGBB` или `none`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fill: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub align: Option<TextAlign>,
    /// Положение текста по высоте ячейки.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub vertical: Option<CellAlign>,
    /// Перенос текста в ячейке.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub wrap: Option<bool>,
    /// Отступ текста от края ячейки, от 0 до 250.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub indent: Option<u8>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub list: Option<ListStyle>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub keep_next: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub keep_lines: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub page_break_before: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub widow_control: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub layout: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub layout_value: Option<String>,
    /// Числовой формат ячеек.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub number_format: Option<String>,
    /// Закрыта ли ячейка на защищённом листе.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub locked: Option<bool>,
    /// Прячет ли защищённый лист формулу ячейки.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hide_formula: Option<bool>,
}

impl Formatting {
    /// Отклоняет свойства, которых у этого вида документов нет: молча
    /// пропущенное поле выглядело бы выполненной правкой.
    pub(crate) fn check(&self, kind: DocumentKind) -> Result<(), CommandError> {
        let limited: [(&str, bool, &[DocumentKind]); 17] = [
            ("find", self.find.is_some(), &[Writer, Slides]),
            ("strike", self.strike.is_some(), &[Writer, Sheets, Slides]),
            ("align", self.align.is_some(), &[Writer, Sheets, Slides]),
            ("list", self.list.is_some(), &[Writer, Slides]),
            ("font", self.font.is_some(), &[Writer, Sheets, Slides]),
            ("vertical", self.vertical.is_some(), &[Sheets]),
            ("wrap", self.wrap.is_some(), &[Sheets]),
            ("indent", self.indent.is_some(), &[Sheets]),
            ("fill", self.fill.is_some(), &[Sheets]),
            (
                "layout",
                self.layout.is_some() || self.layout_value.is_some(),
                &[Writer, Slides],
            ),
            ("keep_next", self.keep_next.is_some(), &[Writer]),
            ("keep_lines", self.keep_lines.is_some(), &[Writer]),
            (
                "page_break_before",
                self.page_break_before.is_some(),
                &[Writer],
            ),
            ("widow_control", self.widow_control.is_some(), &[Writer]),
            ("number_format", self.number_format.is_some(), &[Sheets]),
            ("locked", self.locked.is_some(), &[Sheets]),
            ("hide_formula", self.hide_formula.is_some(), &[Sheets]),
        ];
        let wrong = limited
            .into_iter()
            .find(|(_, is_set, kinds)| *is_set && !kinds.contains(&kind));
        let Some((name, ..)) = wrong else {
            return Ok(());
        };
        Err(CommandError::with(ErrorCode::Unsupported, |language| {
            let kind = kind.name().get(language);
            tr!(
                language,
                "свойство {name} не применяется к этому виду: {kind}",
                "property {name} does not apply to this kind: {kind}"
            )
        }))
    }

    /// Кегль в допустимых пределах.
    pub(crate) fn size(&self, limit: f64) -> Result<Option<f64>, CommandError> {
        match self.size {
            Some(size) if !(1.0..=limit).contains(&size) => {
                Err(CommandError::with(ErrorCode::InvalidRequest, |language| {
                    tr!(
                        language,
                        "кегль от 1 до {limit} пунктов",
                        "font size must be between 1 and {limit} points"
                    )
                }))
            }
            size => Ok(size),
        }
    }

    pub(crate) fn color(&self) -> Result<Option<[u8; 3]>, CommandError> {
        self.color.as_deref().map(parse_color).transpose()
    }

    /// Внешний `None` означает, что заливку не меняют.
    pub(crate) fn fill(&self) -> Result<Option<Option<[u8; 3]>>, CommandError> {
        match self.fill.as_deref() {
            None => Ok(None),
            Some("none") => Ok(Some(None)),
            Some(color) => Ok(Some(Some(parse_color(color)?))),
        }
    }

    /// Перечень заданных свойств для списка изменений.
    pub(crate) fn summary(&self, language: Language) -> String {
        let flag = |value: Option<bool>, name: Phrase| {
            let value = language.pick(["нет", "да"], ["no", "yes"])[usize::from(value?)];
            Some(format!("{}: {value}", name.get(language)))
        };
        let named =
            |value: Option<&str>, name: Phrase| Some(format!("{}: {}", name.get(language), value?));
        let align = self.align.map(|align| match align {
            TextAlign::Start => language.pick("по левому краю", "left"),
            TextAlign::Center => language.pick("по центру", "center"),
            TextAlign::End => language.pick("по правому краю", "right"),
            TextAlign::Justify => language.pick("по ширине", "justify"),
        });
        let vertical = self.vertical.map(|align| match align {
            CellAlign::Top => language.pick("сверху", "top"),
            CellAlign::Center => language.pick("по середине", "center"),
            CellAlign::Bottom => language.pick("снизу", "bottom"),
        });
        let list = self.list.map(|list| match list {
            ListStyle::None => language.pick("нет", "none"),
            ListStyle::Bullets => language.pick("маркеры", "bullets"),
            ListStyle::Numbers => language.pick("номера", "numbers"),
        });
        let fill = self.fill.as_deref().map(|fill| match fill {
            "none" => language.pick("нет", "none"),
            color => color,
        });
        let parts = [
            self.layout
                .as_ref()
                .zip(self.layout_value.as_ref())
                .map(|(key, value)| format!("{key}: {value}")),
            flag(
                self.keep_next,
                Phrase::new("не отрывать от следующего", "keep with next"),
            ),
            flag(
                self.keep_lines,
                Phrase::new("не разрывать абзац", "keep lines together"),
            ),
            flag(
                self.page_break_before,
                Phrase::new("с новой страницы", "page break before"),
            ),
            flag(
                self.widow_control,
                Phrase::new("запрет висячих строк", "widow/orphan control"),
            ),
            flag(self.bold, Phrase::new("полужирный", "bold")),
            flag(self.italic, Phrase::new("курсив", "italic")),
            flag(self.underline, Phrase::new("подчёркивание", "underline")),
            flag(self.strike, Phrase::new("зачёркивание", "strikethrough")),
            self.size
                .map(|size| tr!(language, "кегль: {size}", "size: {size}")),
            named(self.font.as_deref(), Phrase::new("шрифт", "font")),
            named(self.color.as_deref(), Phrase::new("цвет", "color")),
            named(fill, Phrase::new("заливка", "fill")),
            named(align, Phrase::new("выравнивание", "alignment")),
            named(vertical, Phrase::new("по высоте", "vertical")),
            flag(self.wrap, Phrase::new("перенос текста", "wrap text")),
            self.indent
                .map(|indent| tr!(language, "отступ: {indent}", "indent: {indent}")),
            named(list, Phrase::new("список", "list")),
            named(
                self.number_format.as_deref(),
                Phrase::new("формат", "format"),
            ),
            flag(self.locked, Phrase::new("закрыта от правки", "locked")),
            flag(
                self.hide_formula,
                Phrase::new("формула скрыта", "formula hidden"),
            ),
        ];
        let parts: Vec<String> = parts.into_iter().flatten().collect();
        parts.join(", ")
    }
}

pub(crate) fn parse_color(text: &str) -> Result<[u8; 3], CommandError> {
    let digits = text.strip_prefix('#').filter(|digits| digits.len() == 6);
    let value = digits.and_then(|digits| u32::from_str_radix(digits, 16).ok());
    let [_, r, g, b] = value
        .ok_or_else(|| {
            CommandError::invalid(&Phrase::new(
                "цвет записывается как #RRGGBB",
                "write a color as #RRGGBB",
            ))
        })?
        .to_be_bytes();
    Ok([r, g, b])
}

/// Проценты по краям в порядке DrawingML.
pub(crate) fn image_crop(value: &str) -> Option<[i32; 4]> {
    percentages(value)
}

pub(crate) fn image_correction(value: &str) -> Option<ro_writer::shapes::Correction> {
    let [brightness, contrast] = percentages(value)?;
    Some(ro_writer::shapes::Correction {
        brightness,
        contrast,
    })
}

fn percentages<const N: usize>(value: &str) -> Option<[i32; N]> {
    if value == "none" {
        return Some([0; N]);
    }
    let mut parts = value.split_whitespace();
    let mut sides = [0; N];
    for side in &mut sides {
        let percent = parts.next()?.replace(',', ".").parse::<f64>().ok()?;
        if !(-100.0..=100.0).contains(&percent) {
            return None;
        }
        *side = (percent * 1000.).round() as i32;
    }
    parts.next().is_none().then_some(sides)
}
