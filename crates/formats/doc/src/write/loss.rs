//! Что в файл не попало.

use std::collections::BTreeSet;

use ro_i18n::Phrase;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Loss {
    Picture,
    Placement,
    Reference,
    Cells,
    Field,
}

/// Замечания без повторов.
#[derive(Debug, Default)]
pub struct Losses(BTreeSet<Loss>);

impl Losses {
    pub fn add(&mut self, loss: Loss) {
        self.0.insert(loss);
    }

    pub fn phrases(&self) -> Vec<Phrase> {
        self.0.iter().map(|loss| loss.phrase()).collect()
    }
}

impl Loss {
    fn phrase(self) -> Phrase {
        match self {
            Self::Picture => Phrase::new(
                "Рисунки неизвестного вида пропущены",
                "Pictures of an unknown kind were left out",
            ),
            Self::Placement => Phrase::new(
                "Рисунки поверх текста в сносках и примечаниях встали в строку",
                "Floating pictures in notes and comments were placed inline",
            ),
            Self::Reference => Phrase::new(
                "Сноски и примечания вне основного текста не перенесены",
                "Notes and comments outside the main text were not carried over",
            ),
            Self::Cells => Phrase::new(
                "В строке таблицы больше 63 ячеек: содержимое лишних собрано в последней",
                "A table row has more than 63 cells: the extra content was gathered in the last one",
            ),
            Self::Field => crate::lost::FIELD,
        }
    }
}
