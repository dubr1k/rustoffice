use std::path::PathBuf;

use ro_documents::OpenDocument;
use ro_session::{DocumentId, Revision};
use ro_storage::Fingerprint;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct TabId(pub(crate) u64);

impl TabId {
    pub fn value(self) -> u64 {
        self.0
    }
}

/// Файл, из которого открыт или в который сохранён документ.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Source {
    pub path: PathBuf,
    /// Содержимое файла при последнем чтении или записи.
    pub revision: Fingerprint,
}

/// Открытый документ. Выделение и история хранятся в его сеансе, масштаб —
/// здесь, поэтому вкладки не влияют друг на друга.
pub struct Tab {
    pub(crate) id: TabId,
    pub name: String,
    pub source: Option<Source>,
    /// Файл другого формата, из которого прочитан ещё не сохранённый документ.
    pub(crate) imported: Option<Source>,
    pub document: OpenDocument,
    zoom: f32,
    /// Состояние, которое уже лежит в черновике.
    pub(crate) drafted: Option<Revision>,
    /// Имя черновика. Постоянно, пока вкладка открыта.
    pub(crate) draft: Option<std::sync::Arc<crate::files::DraftSlot>>,
}

impl Tab {
    const ZOOM: std::ops::RangeInclusive<f32> = 0.25..=4.0;

    pub(crate) fn new(
        id: TabId,
        name: String,
        source: Option<Source>,
        document: OpenDocument,
    ) -> Self {
        // Запись поверх чужого формата невозможна: это другой файл.
        let (source, imported) = match document.origin() {
            Some(_) => (None, source),
            None => (source, None),
        };
        Self {
            id,
            name,
            source,
            imported,
            document,
            zoom: 1.0,
            drafted: None,
            draft: None,
        }
    }

    pub fn id(&self) -> TabId {
        self.id
    }

    /// Файл, рядом с которым живёт документ: свой или прочитанный.
    pub fn home(&self) -> Option<&Source> {
        self.source.as_ref().or(self.imported.as_ref())
    }

    /// Файл другого формата, из которого прочитан документ.
    pub fn imported(&self) -> Option<&Source> {
        self.imported.as_ref()
    }

    /// Тот же чужой файл, прочитанный по-другому.
    pub fn reread(&mut self, source: Source, document: OpenDocument) {
        self.imported = Some(source);
        self.document = document;
    }

    /// Ставит во вкладку тот же документ, прочитанный заново, и возвращает
    /// прежний. Черновик к новым ревизиям не относится.
    pub fn swap(&mut self, document: OpenDocument) -> OpenDocument {
        self.drafted = None;
        std::mem::replace(&mut self.document, document)
    }

    pub fn zoom(&self) -> f32 {
        self.zoom
    }

    pub fn set_zoom(&mut self, zoom: f32) {
        if zoom.is_finite() {
            // После серии обратных шагов у 100% остаётся погрешность f32.
            // Даже она может изменить округление высоты текстового блока.
            self.zoom = if (zoom - 1.).abs() <= 8. * f32::EPSILON {
                1.
            } else {
                zoom.clamp(*Self::ZOOM.start(), *Self::ZOOM.end())
            };
        }
    }

    pub fn target(&self) -> Target {
        Target {
            tab: self.id,
            document: self.document.id(),
            revision: self.document.revision(),
        }
    }
}

/// Кому предназначен результат фоновой работы: документ и его ревизия.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Target {
    pub tab: TabId,
    pub document: DocumentId,
    pub revision: Revision,
}
