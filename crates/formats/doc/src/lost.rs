//! Что из файла не перенесено.

use std::collections::BTreeSet;

use ro_i18n::Phrase;

pub(crate) const FIELD: Phrase = Phrase::new(
    "У полей с внешними данными или командами сохранены только показанные результаты",
    "Only the displayed results of fields with external data or commands were kept",
);

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Loss {
    /// Фигуры без текста и рисунка.
    Shape,
    TextBox,
    Picture,
    Object,
    Protection,
    Field,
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
            Self::Shape => Phrase::new(
                "Фигуры без текста не перенесены",
                "Shapes without text were not carried over",
            ),
            Self::TextBox => Phrase::new(
                "Текст надписей стоит после абзаца, к которому они привязаны",
                "Text of text boxes was placed after the paragraph they are anchored to",
            ),
            Self::Picture => Phrase::new(
                "Часть рисунков не перенесена: их данные повреждены или неизвестны",
                "Some pictures were not carried over: their data is damaged or unknown",
            ),
            Self::Object => Phrase::new(
                "Внедрённые объекты стали рисунками",
                "Embedded objects became pictures",
            ),
            Self::Protection => Phrase::new(
                "Ограничение правки не перенесено",
                "The editing restriction was not carried over",
            ),
            Self::Field => FIELD,
            Self::Damaged => Phrase::new(
                "Часть данных повреждена и пропущена",
                "Some data is damaged and was skipped",
            ),
        }
    }
}
