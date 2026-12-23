//! Рисунки, которые лежат рядом с заметкой.

use ro_markdown::local_picture;

use crate::Source;

/// Сколько байтов рисунков входит в один файл. Заметка из одной строки может
/// назвать большой снимок тысячи раз.
const BUDGET: usize = 256 << 20;

pub(crate) struct Beside<'a> {
    source: &'a Source,
    left: usize,
}

impl<'a> Beside<'a> {
    pub fn new(source: &'a Source) -> Self {
        Self {
            source,
            left: BUDGET,
        }
    }

    /// Содержимое файла. Из сети рисунки не загружаются.
    pub fn read(&mut self, target: &str) -> Option<Vec<u8>> {
        let address = local_picture(target)?;
        let bytes = (self.source.read)(self.source.path.as_deref()?, &address)?;
        self.left = self.left.checked_sub(bytes.len())?;
        Some(bytes)
    }
}
