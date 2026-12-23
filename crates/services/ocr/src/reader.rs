//! Распознавание многих областей документа, страницы которого взяты из
//! разных файлов.

use std::sync::Arc;

use ro_pdf::{OcrLayer, PagePlace, PageSource, Rect};
use ro_render_pdf::{Renderer, Sheet};
use ro_tasks::Cancel;

use crate::{Engine, OcrError, recognize_region};

/// Держит открытыми файлы, страницы которых уже рисовались.
pub struct Reader {
    engine: Engine,
    own: Arc<[u8]>,
    files: Vec<(Arc<[u8]>, Renderer)>,
}

impl Reader {
    /// `own` — файл самого документа.
    pub fn open(own: Arc<[u8]>) -> Result<Self, OcrError> {
        Ok(Self {
            engine: Engine::find()?,
            own,
            files: Vec::new(),
        })
    }

    /// Распознаёт область страницы. На пустой странице слов нет.
    pub fn read(
        &mut self,
        place: &PagePlace,
        region: Rect,
        languages: &str,
        cancel: &Cancel,
    ) -> Result<OcrLayer, OcrError> {
        let (bytes, index) = match &place.source {
            PageSource::File(index) => (&self.own, *index),
            PageSource::Import(import, index) => (&import.bytes, *index),
            PageSource::Blank => {
                return Ok(OcrLayer {
                    region,
                    language: languages.to_owned(),
                    words: Vec::new(),
                    turns: place.turns,
                });
            }
        };
        let mut files = self.files.iter();
        let known = files.position(|(known, _)| Arc::ptr_eq(known, bytes));
        let known = match known {
            Some(known) => known,
            None => {
                let renderer = Renderer::open(Arc::clone(bytes))?;
                self.files.push((Arc::clone(bytes), renderer));
                self.files.len() - 1
            }
        };
        let sheet = Sheet {
            index,
            turns: place.turns,
        };
        let renderer = &self.files[known].1;
        recognize_region(&self.engine, renderer, sheet, region, languages, cancel)
    }
}
