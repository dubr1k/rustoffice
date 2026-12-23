//! Элементы управления формы: текст, флажок, список и дата. Элемент отмечает
//! сам текст, как закладка, поэтому двигается и правится вместе с ним.

mod edit;
mod kind;

use std::ops::Range;
use std::sync::Arc;

use ro_i18n::Phrase;

use crate::{Document, EditError, ParagraphId, Position, Selection, TextFormat};

pub use edit::ControlEdit;
pub use kind::{CheckBox, Choice, ControlKind, ControlSort, DateField};

/// Чем связано значение элемента вне текста.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
pub enum Binding {
    #[default]
    None,
    /// Данные внутри файла. При записи они получают новое значение.
    Data,
    /// Свойства документа. Word берёт значение из них, а не из текста.
    Properties,
}

/// Элемент управления и его настройки.
#[derive(Debug, Clone, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
pub struct Control {
    /// Номер в открытом документе. В файл не попадает.
    pub id: u32,
    pub kind: ControlKind,
    /// Название, которое видит заполняющий.
    pub title: String,
    /// Имя для программ и шаблонов.
    pub tag: String,
    /// Подсказка в незаполненном элементе.
    pub prompt: Option<String>,
    /// Содержимое нельзя менять.
    pub is_locked: bool,
    /// Элемент нельзя удалить.
    pub is_fixed: bool,
    pub binding: Binding,
}

/// Новое значение элемента.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ControlValue {
    Text(String),
    Check(bool),
    /// Снова подсказка.
    Empty,
}

/// Элемент и его место в тексте.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlacedControl {
    pub control: Arc<Control>,
    pub paragraph: ParagraphId,
    pub range: Range<usize>,
    /// Текст без удалённого исправлениями.
    pub text: String,
}

impl PlacedControl {
    /// Показана ли подсказка вместо значения.
    pub fn is_empty(&self) -> bool {
        self.control.prompt.as_ref() == Some(&self.text)
    }

    pub fn selection(&self) -> Selection {
        Selection::within(self.paragraph, self.range.clone())
    }

    /// Имя для списка: название, тег или вид.
    pub fn name(&self, language: ro_i18n::Language) -> String {
        let control = &self.control;
        let names = [&control.title, &control.tag].into_iter();
        let name = names.map(|name| name.trim()).find(|name| !name.is_empty());
        let kind = control.kind.title().get(language);
        name.unwrap_or(kind).to_owned()
    }
}

const MAX_NAME: usize = 64;

impl Control {
    pub(crate) fn check(&self) -> Result<(), EditError> {
        let is_name =
            |text: &str| text.chars().count() <= MAX_NAME && !text.contains(char::is_control);
        if !is_name(&self.title) || !is_name(&self.tag) {
            return Err(EditError::Structure(Phrase::new(
                "название и тег элемента не длиннее 64 знаков",
                "a control title and tag have up to 64 characters",
            )));
        }
        self.kind.check()
    }
}

impl Document {
    /// Элементы управления в порядке документа.
    pub fn controls(&self) -> Vec<PlacedControl> {
        let mut output: Vec<PlacedControl> = Vec::new();
        for paragraph in self.paragraphs() {
            let mut at = 0;
            // Последний найденный элемент продолжается следующим участком.
            let mut is_open = false;
            for run in paragraph.content.runs() {
                let range = at..at + run.len;
                at = range.end;
                let Some(control) = &run.format.control else {
                    is_open = false;
                    continue;
                };
                let shown = match crate::review::is_deleted(&run.format) {
                    true => "",
                    false => &paragraph.text()[range.clone()],
                };
                match output.last_mut() {
                    Some(last) if is_open && last.control.id == control.id => {
                        last.range.end = range.end;
                        last.text.push_str(shown);
                    }
                    _ => output.push(PlacedControl {
                        control: control.clone(),
                        paragraph: paragraph.id,
                        range,
                        text: shown.to_owned(),
                    }),
                }
                is_open = true;
            }
        }
        output
    }

    /// Элемент у курсора или в начале выделения.
    pub fn control_at(&self, selection: &Selection) -> Option<PlacedControl> {
        let (start, _) = self.ordered(selection);
        let content = &self.paragraph(start.paragraph).ok()?.content;
        let after = content.format_after(start.offset).control;
        let control = match after {
            None if selection.is_caret() => content.format_before(start.offset).control,
            found => found,
        }?;
        self.controls().into_iter().find(|own| {
            let is_here = own.range.start <= start.offset && start.offset <= own.range.end;
            own.paragraph == start.paragraph && own.control.id == control.id && is_here
        })
    }

    /// Незаполненный элемент у курсора. Набранный текст заменяет подсказку.
    pub(crate) fn prompt_at(&self, start: Position, end: Position) -> Option<PlacedControl> {
        if start.paragraph != end.paragraph {
            return None;
        }
        let known = self.control_at(&Selection::caret(start))?;
        let is_inside = end.offset <= known.range.end;
        (is_inside && known.is_empty() && known.control.kind.is_text()).then_some(known)
    }
}

/// Оформление значения на месте подсказки: её серый вид значению не нужен.
pub(crate) fn wake(format: &mut TextFormat) {
    format.style = None;
    format.color = format.color.filter(|color| *color != PROMPT_COLOR);
}

/// Серый цвет подсказки новых элементов.
pub(crate) const PROMPT_COLOR: [u8; 3] = [0x76, 0x76, 0x76];
