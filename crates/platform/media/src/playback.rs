//! Проигрывание одного файла.

use std::path::Path;

use crate::{MediaError, player};

/// Кадр крупнее не нужен: его всё равно сожмёт экран.
const LARGEST: (u32, u32) = (1920, 1080);

/// Кадр видео: строки сверху вниз, четыре байта на точку.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Frame {
    pub size: [usize; 2],
    pub rgba: Vec<u8>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum State {
    /// Система ещё открывает файл.
    Opening,
    Running,
    Paused,
    /// Файл доигран.
    Over,
    /// Система не умеет читать этот файл.
    Failed,
}

/// Открытый файл. Если его бросить, звук прекратится.
pub struct Player(player::Player);

impl Player {
    /// Готовит файл, но не запускает. `size` — размер кадра, если он известен.
    /// Вызывается в потоке окна.
    pub fn open(path: &Path, is_video: bool, size: Option<(u32, u32)>) -> Result<Self, MediaError> {
        player::Player::open(path, is_video, size.map(fitted)).map(Self)
    }

    /// Запускает или продолжает. Доигранный файл сначала возвращают к началу.
    pub fn play(&mut self) -> Result<(), MediaError> {
        self.0.play()
    }

    pub fn pause(&mut self) {
        self.0.pause();
    }

    /// Переходит к времени в секундах.
    pub fn seek(&mut self, time: f64) -> Result<(), MediaError> {
        self.0.seek(time.max(0.0))
    }

    /// Громкость от нуля до единицы.
    pub fn set_volume(&mut self, volume: f32) {
        self.0.set_volume(volume.clamp(0.0, 1.0));
    }

    pub fn state(&mut self) -> State {
        self.0.state()
    }

    /// Пройденное время в секундах.
    pub fn position(&self) -> f64 {
        self.0.position()
    }

    /// Длительность в секундах, если она уже известна.
    pub fn duration(&self) -> Option<f64> {
        let own = self.0.duration();
        own.filter(|own| own.is_finite() && *own > 0.0)
    }

    /// Новый кадр. `None` — картинка не изменилась.
    pub fn frame(&mut self) -> Option<Frame> {
        self.0.frame()
    }
}

/// Уменьшает кадр до наибольшего, пропорции сохраняются.
pub(crate) fn fitted((width, height): (u32, u32)) -> (u32, u32) {
    let (width, height) = (width.max(1), height.max(1));
    let wide = f64::from(LARGEST.0) / f64::from(width);
    let high = f64::from(LARGEST.1) / f64::from(height);
    let scale = wide.min(high).min(1.0);
    let side = |value: u32| ((f64::from(value) * scale).round() as u32).max(1);
    (side(width), side(height))
}

/// Точки BGRA со строками длиной `stride` байт.
#[cfg_attr(not(any(target_os = "macos", windows)), allow(dead_code))]
pub(crate) fn frame(bytes: &[u8], stride: usize, (width, height): (usize, usize)) -> Frame {
    let mut rgba = Vec::with_capacity(width * height * 4);
    for line in bytes.chunks(stride.max(1)).take(height) {
        let (points, _) = line[..line.len().min(width * 4)].as_chunks::<4>();
        rgba.extend(points.iter().flat_map(|&[b, g, r, _]| [r, g, b, 255]));
    }
    rgba.resize(width * height * 4, 255);
    Frame {
        size: [width, height],
        rgba,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn large_frame_is_reduced_and_small_one_is_not() {
        assert_eq!(fitted((3840, 2160)), (1920, 1080));
        assert_eq!(fitted((1080, 1920)), (608, 1080));
        assert_eq!(fitted((640, 0)), (640, 1));
    }

    #[test]
    fn rows_lose_their_tails() {
        let bytes = [1, 2, 3, 0, 9, 9, 4, 5, 6, 0, 9, 9];
        let own = frame(&bytes, 6, (1, 2));
        assert_eq!(own.rgba, [3, 2, 1, 255, 6, 5, 4, 255]);
    }
}
