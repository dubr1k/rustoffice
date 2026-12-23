//! Пункты списков. Соседние пункты одного вида делят список, а вложенный
//! нумерованный начинается заново под каждым внешним пунктом.

use ro_excerpt::Item;
use ro_writer::{
    Document, EditError, ListMark, ListPreset, Operation, ParagraphId, Position, Selection,
};

use crate::steps::Steps;

/// Самый глубокий уровень списка Word.
const DEEPEST: u8 = 8;

#[derive(Default)]
pub(super) struct Lists {
    /// Открытые списки: маркированный и нумерованный, и уровень их пункта.
    open: [Option<(String, u8)>; 2],
    waiting: Vec<Operation>,
}

impl Lists {
    pub fn item(
        &mut self,
        steps: &mut Steps<Document>,
        paragraph: ParagraphId,
        item: Item,
    ) -> Result<(), EditError> {
        let own = usize::from(item.is_numbered);
        let level = item.level.min(DEEPEST);
        if self.open[1 - own]
            .as_ref()
            .is_some_and(|(_, known)| *known > level)
        {
            self.open[1 - own] = None;
        }
        let list = match &self.open[own] {
            Some((list, _)) => list.clone(),
            None => {
                self.flush(steps)?;
                let preset = match item.is_numbered {
                    true => ListPreset::Numbers,
                    false => ListPreset::Bullets,
                };
                let place = Selection::caret(Position::new(paragraph, 0));
                let edit = steps.model().make_list(&place, preset)?;
                steps.run(edit)?;
                let mark = &steps.model().paragraph(paragraph)?.list;
                mark.as_ref().ok_or(EditError::NoList)?.list.clone()
            }
        };
        self.open[own] = Some((list.clone(), level));
        self.waiting.push(Operation::SetList {
            paragraph,
            list: Some(ListMark {
                list,
                level,
                label: String::new(),
                number: 0,
            }),
        });
        Ok(())
    }

    /// Абзац без маркера заканчивает списки.
    pub fn end(&mut self) {
        self.open = [None, None];
    }

    pub fn flush(&mut self, steps: &mut Steps<Document>) -> Result<(), EditError> {
        match self.waiting.is_empty() {
            true => Ok(()),
            false => steps.apply(std::mem::take(&mut self.waiting)),
        }
    }
}
