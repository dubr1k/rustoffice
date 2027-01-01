//! Что из файла не перенесено.

use std::collections::BTreeSet;

use ro_i18n::Phrase;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Loss {
    Animation,
    Sound,
    Object,
    Picture,
    Table,
    Relief,
    Link,
    Date,
    Shows,
    Damaged,
}

/// Замечания без повторов.
#[derive(Debug, Default)]
pub struct Lost(BTreeSet<Loss>);

impl Lost {
    pub fn add(&mut self, loss: Loss) {
        self.0.insert(loss);
    }

    pub fn contains(&self, loss: Loss) -> bool {
        self.0.contains(&loss)
    }

    pub fn phrases(&self) -> Vec<Phrase> {
        self.0.iter().map(|loss| loss.phrase()).collect()
    }
}

impl Loss {
    fn phrase(self) -> Phrase {
        match self {
            Self::Animation => Phrase::new(
                "Анимация фигур не перенесена",
                "Shape animation was not carried over",
            ),
            Self::Sound => Phrase::new(
                "Звук при смене слайдов не перенесён",
                "Transition sounds were not carried over",
            ),
            Self::Object => Phrase::new(
                "Внедрённые объекты, диаграммы, звук и видео стали рисунками",
                "Embedded objects, charts, audio and video became pictures",
            ),
            Self::Picture => Phrase::new(
                "Часть рисунков не перенесена: их данные повреждены или неизвестны",
                "Some pictures were not carried over: their data is damaged or unknown",
            ),
            Self::Table => Phrase::new(
                "Таблицы со сложной или повреждённой сеткой перенесены как группы фигур",
                "Tables with complex or damaged grids were imported as groups of shapes",
            ),
            Self::Relief => Phrase::new(
                "Тень и рельеф текста не перенесены",
                "Text shadow and relief were not carried over",
            ),
            Self::Link => Phrase::new(
                "Ссылки на файлы, программы и макросы не перенесены",
                "Links to files, programs and macros were not carried over",
            ),
            Self::Date => Phrase::new(
                "Неизвестный формат обновляемой даты заменён короткой датой",
                "An unknown automatic date format was replaced by a short date",
            ),
            Self::Shows => Phrase::new(
                "Часть показов или настроек пропущена из-за повреждения, неоднозначных имён или превышения размера",
                "Some shows or settings were skipped due to damage, ambiguous names or size limits",
            ),
            Self::Damaged => Phrase::new(
                "Часть данных повреждена и пропущена",
                "Some data is damaged and was skipped",
            ),
        }
    }
}
