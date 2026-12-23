//! Свободное место объекта: перед текстом или за ним, в стороне от строк.

use crate::{Document, EditError, ImageWrap, Operation, ParagraphId};
use ro_i18n::Phrase;

/// Английских метрических единиц в пункте.
pub const EMU: f32 = 12_700.0;
/// Дальше объект не увидеть ни на одной странице.
const FARTHEST: i64 = 1_584 * 12_700;

/// От чего отсчитывается место.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
pub enum Base {
    Page,
    Margin,
    /// Колонка по горизонтали, начало абзаца по вертикали.
    #[default]
    Text,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Shift {
    /// Отступ в EMU.
    At(i64),
    Start,
    Center,
    End,
}

impl Default for Shift {
    fn default() -> Self {
        Self::At(0)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
pub struct Float {
    pub across: (Base, Shift),
    pub down: (Base, Shift),
    pub is_behind: bool,
    /// Объект с большим номером лежит выше.
    pub layer: u32,
}

impl Float {
    /// То же место отсчёта, другие отступы.
    pub fn moved(self, x: i64, y: i64) -> Self {
        let near = |value: i64| Shift::At(value.clamp(-FARTHEST, FARTHEST));
        Self {
            across: (self.across.0, near(x)),
            down: (self.down.0, near(y)),
            ..self
        }
    }
}

fn no_object() -> EditError {
    EditError::Structure(Phrase::new(
        "Выберите один рисунок, диаграмму или фигуру с простым расположением",
        "Select one picture, chart or shape with a simple position",
    ))
}

impl Document {
    /// Меняет место объекта с этим номером в абзаце.
    pub(crate) fn swap_wrap(
        &mut self,
        id: ParagraphId,
        index: usize,
        wrap: ImageWrap,
    ) -> Result<Operation, EditError> {
        let at = self.index_of(id)?;
        let object = self.paragraphs[at].content.object_mut(index);
        let known = object.and_then(|object| object.image_wrap.as_mut());
        let old = std::mem::replace(known.ok_or_else(no_object)?, wrap);
        Ok(Operation::ImageWrap(id, index, old))
    }

    /// Самый верхний номер слоя среди свободных объектов.
    pub(crate) fn top_layer(&self) -> u32 {
        let objects = self.paragraphs().iter();
        let objects = objects.flat_map(|own| own.content.objects());
        let layers = objects.filter_map(|own| match own.image_wrap? {
            ImageWrap::Free(float) => Some(float.layer),
            _ => None,
        });
        layers.max().unwrap_or(0)
    }
}
