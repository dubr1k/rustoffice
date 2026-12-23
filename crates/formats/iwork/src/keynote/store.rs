//! Рисунки и записи, которые переходят в презентацию.

use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;

use ro_codecs::raster;
use ro_slides::{Media, Track};

use crate::file::File;
use crate::lost::{Loss, Lost};
use crate::paint::Keeper;

/// Записи, которые знает PowerPoint, и видео ли это.
const RECORDINGS: [(&str, bool); 8] = [
    ("mp4", true),
    ("m4v", true),
    ("mov", true),
    ("avi", true),
    ("webm", true),
    ("mp3", false),
    ("wav", false),
    ("m4a", false),
];

pub struct Store<'a> {
    file: &'a File,
    pub media: BTreeMap<String, Media>,
    /// Имена уже сохранённых файлов по номерам.
    names: HashMap<u64, String>,
    pub lost: Lost,
}

impl<'a> Store<'a> {
    pub fn new(file: &'a File) -> Self {
        Self {
            file,
            media: BTreeMap::new(),
            names: HashMap::new(),
            lost: Lost::default(),
        }
    }

    fn put(&mut self, media: Media) -> String {
        let name = format!("?{}.{}", self.media.len() + 1, media.extension);
        self.media.insert(name.clone(), media);
        name
    }

    fn save(&mut self, id: u64, extension: &'static str) -> Option<String> {
        if let Some(name) = self.names.get(&id) {
            return Some(name.clone());
        }
        let bytes = Arc::from(self.file.data(id)?);
        let name = self.put(Media { extension, bytes });
        self.names.insert(id, name.clone());
        Some(name)
    }

    /// Звук или видео внутри файла: имя и видео ли это.
    pub fn recording(&mut self, id: u64) -> Option<(String, bool)> {
        let name = self.file.data_name(id)?;
        let extension = name.rsplit_once('.')?.1.to_ascii_lowercase();
        let known = RECORDINGS.iter().find(|(name, _)| *name == extension)?;
        Some((self.save(id, known.0)?, known.1))
    }

    /// Заставка записи, у которой нет своего кадра.
    pub fn poster(&mut self, is_video: bool) -> String {
        self.put(Track::poster(is_video))
    }
}

impl Keeper for Store<'_> {
    fn keep(&mut self, data: u64) -> Option<String> {
        let extension = raster::sniff(self.file.data(data)?)?;
        self.save(data, extension)
    }

    fn lose(&mut self, loss: Loss) {
        self.lost.add(loss);
    }
}
