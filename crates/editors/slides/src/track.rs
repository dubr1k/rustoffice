//! Звук и видео на слайде.

/// Запись, которую показывает изображение.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Track {
    pub is_video: bool,
    /// Часть файла, имя добавленной записи или внешний адрес.
    pub resource: String,
    /// Запись лежит вне презентации. Программа её не загружает.
    pub is_external: bool,
    /// Закадровый голос слайда. Его значок в показе не виден.
    pub is_narration: bool,
    pub playback: Playback,
}

/// Как запись играет в показе.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Playback {
    /// Громкость в стотысячных долях.
    pub volume: u32,
    /// Повторять до смены слайда.
    pub loops: bool,
    /// Пока запись не играет, фигуры не видно.
    pub hides: bool,
    /// Сколько миллисекунд пропустить в начале и в конце.
    pub trim: (u32, u32),
}

impl Default for Playback {
    fn default() -> Self {
        Self {
            volume: 80_000,
            loops: false,
            hides: false,
            trim: (0, 0),
        }
    }
}

/// Файл записи с тем, что удалось узнать без распаковки.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Recording {
    pub media: crate::Media,
    pub is_video: bool,
    /// Размер кадра в точках.
    pub size: Option<(u32, u32)>,
    /// Длительность в миллисекундах.
    pub duration: Option<u32>,
}

/// Заставки для записей без собственного кадра.
const VIDEO: &[u8] = include_bytes!("../assets/video.png");
const AUDIO: &[u8] = include_bytes!("../assets/audio.png");

impl Track {
    /// Заставка для записи без собственного кадра.
    pub fn poster(is_video: bool) -> crate::Media {
        crate::Media {
            extension: "png",
            bytes: if is_video { VIDEO } else { AUDIO }.into(),
        }
    }
}
