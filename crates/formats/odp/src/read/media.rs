//! Рисунки, звук и видео презентации.

use std::sync::Arc;

use ro_codecs::xml::NodeId;
use ro_codecs::{base64, raster};
use ro_odf::Part;
use ro_slides::Media;

use super::Reader;

/// Записи, которые знает PowerPoint.
const RECORDINGS: [(&str, bool); 10] = [
    ("mp4", true),
    ("m4v", true),
    ("mov", true),
    ("avi", true),
    ("wmv", true),
    ("webm", true),
    ("mp3", false),
    ("wav", false),
    ("m4a", false),
    ("wma", false),
];

impl Reader<'_> {
    /// Кладёт рисунок элемента в презентацию и возвращает его имя.
    pub(super) fn picture(&mut self, part: &Part, node: NodeId) -> Option<String> {
        let data: Arc<[u8]> = match part.child(node, "office:binary-data") {
            Some(inner) => base64::decode(&part.text(inner))?.into(),
            None => {
                let address = part.attribute(node, "xlink:href")?;
                self.file.resource(&address)?.into()
            }
        };
        let extension = raster::sniff(&data)?;
        Some(self.store(data, extension))
    }

    /// Запись внутри файла: имя и видео ли это. Соседние файлы и адреса в сети
    /// не открываются.
    pub(super) fn recording(&mut self, part: &Part, node: NodeId) -> Option<(String, bool)> {
        let address = part.attribute(node, "xlink:href")?;
        let extension = address.rsplit_once('.')?.1.to_ascii_lowercase();
        let known = RECORDINGS.iter().find(|(name, _)| *name == extension)?;
        let data: Arc<[u8]> = self.file.resource(&address)?.into();
        Some((self.store(data, known.0), known.1))
    }

    pub(super) fn store(&mut self, data: Arc<[u8]>, extension: &'static str) -> String {
        if let Some(known) = self.media.get(&data) {
            return known.clone();
        }
        let name = format!("?{}.{extension}", self.media.len() + 1);
        self.media.insert(Arc::clone(&data), name.clone());
        let media = Media {
            extension,
            bytes: data,
        };
        self.deck.media.insert(name.clone(), media);
        name
    }
}
