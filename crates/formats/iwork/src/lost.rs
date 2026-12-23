//! Что из файла не перенесено.

use std::collections::BTreeSet;

use ro_i18n::Phrase;

use crate::paint::Keeper;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Loss {
    Preview,
    Shapes,
    TextBoxes,
    Charts,
    Mixed,
    Media,
    Picture,
    Effect,
    Objects,
    Formula,
    Format,
    Rules,
    Pivot,
    Animation,
    Transition,
    Links,
    Damaged,
}

/// Замечания без повторов.
#[derive(Debug, Default)]
pub struct Lost(BTreeSet<Loss>);

impl Lost {
    pub fn add(&mut self, loss: Loss) {
        self.0.insert(loss);
    }

    pub fn phrases(&self) -> Vec<Phrase> {
        self.0.iter().map(|loss| loss.phrase()).collect()
    }
}

/// Там, где заливка-картинка не переносится, остаётся только отметка о ней.
impl Keeper for Lost {
    fn keep(&mut self, _: u64) -> Option<String> {
        None
    }

    fn lose(&mut self, loss: Loss) {
        self.add(loss);
    }
}

impl Loss {
    fn phrase(self) -> Phrase {
        match self {
            Self::Preview => Phrase::new(
                "Содержимое не прочитано, показан снимок страниц из файла",
                "The content could not be read, the page preview from the file is shown",
            ),
            Self::Shapes => Phrase::new(
                "Фигуры и линии поверх страниц не перенесены",
                "Shapes and lines over the pages were not carried over",
            ),
            Self::TextBoxes => Phrase::new(
                "Текст надписей поставлен в общий текст",
                "Text from text boxes was placed into the main text",
            ),
            Self::Charts => Phrase::new(
                "Диаграммы стали таблицами с их данными",
                "Charts became tables with their data",
            ),
            Self::Mixed => Phrase::new(
                "У смешанных диаграмм первый ряд показан столбцами, остальные линиями",
                "In mixed charts the first series is shown as columns and the rest as lines",
            ),
            Self::Media => Phrase::new(
                "Звук и видео не перенесены, остались только их картинки",
                "Audio and video were not carried over, only their pictures remain",
            ),
            Self::Picture => Phrase::new(
                "Часть рисунков не перенесена: их формат не поддержан или данные повреждены",
                "Some pictures were not carried over: their format is not supported or the data is damaged",
            ),
            Self::Effect => Phrase::new(
                "Отражения, рамки-картинки и сложные заливки упрощены",
                "Reflections, picture frames and complex fills were simplified",
            ),
            Self::Objects => Phrase::new(
                "Часть объектов неизвестного вида не перенесена",
                "Some objects of unknown kinds were not carried over",
            ),
            Self::Formula => Phrase::new(
                "Часть формул не имеет соответствия в Excel, в ячейках остались значения",
                "Some formulas have no counterpart in Excel, the cells keep their values",
            ),
            Self::Format => Phrase::new(
                "Флажки, рейтинги, ползунки и списки в ячейках стали обычными значениями",
                "Checkboxes, ratings, sliders and menus in cells became plain values",
            ),
            Self::Rules => Phrase::new(
                "Условное оформление, фильтры и группировка строк не перенесены",
                "Conditional highlighting, filters and row categories were not carried over",
            ),
            Self::Pivot => Phrase::new(
                "Сводные таблицы перенесены значениями",
                "Pivot tables were carried over as values",
            ),
            Self::Animation => Phrase::new(
                "Анимация объектов не перенесена",
                "Object animation was not carried over",
            ),
            Self::Transition => Phrase::new(
                "Часть переходов заменена похожими",
                "Some transitions were replaced with similar ones",
            ),
            Self::Links => Phrase::new(
                "Ссылки внутри документа не перенесены",
                "Links inside the document were not carried over",
            ),
            Self::Damaged => Phrase::new(
                "Часть данных повреждена и пропущена",
                "Some data is damaged and was skipped",
            ),
        }
    }
}
