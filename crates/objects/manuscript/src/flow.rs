//! Поток абзацев: основной текст, сноска, колонтитул или надпись.

use crate::{Block, Grid, LineBuilder, Paragraph};

/// Абзацы, строка и таблицы, которые ещё читаются.
#[derive(Debug, Default)]
pub struct Flow {
    pub blocks: Vec<Block>,
    pub line: LineBuilder,
    /// Открытые таблицы, внешняя первой.
    pub tables: Vec<Grid>,
    /// Текст надписей, который встанет после абзаца.
    pub aside: Vec<Block>,
}

impl Flow {
    /// Закрывает таблицы глубже указанного уровня.
    pub fn close_tables(&mut self, level: usize) {
        while self.tables.len() > level {
            let table = self.tables.pop().and_then(Grid::finish);
            self.place().extend(table.map(Block::Table));
        }
    }

    fn place(&mut self) -> &mut Vec<Block> {
        match self.tables.last_mut() {
            Some(table) => &mut table.current,
            None => &mut self.blocks,
        }
    }

    pub fn open_tables(&mut self, level: usize) {
        while self.tables.len() < level.min(crate::MAX_DEPTH) {
            self.tables.push(Grid::default());
        }
    }

    /// Добавляет абзац на этом уровне таблиц.
    pub fn push(&mut self, level: usize, paragraph: Paragraph) {
        self.close_tables(level);
        self.open_tables(level);
        let mut aside = std::mem::take(&mut self.aside);
        let place = self.place();
        place.push(Block::Paragraph(paragraph));
        place.append(&mut aside);
    }
}
