use std::sync::Arc;

use crate::Rect;

/// Углы изображения в его собственных долях: слева направо, сверху вниз.
const CORNERS: [(u8, u8); 4] = [(0, 0), (1, 0), (1, 1), (0, 1)];

/// Изображение новой пометки: исходные байты PNG или JPEG и размер в точках.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Picture {
    pub data: Arc<[u8]>,
    /// Ширина и высота на экране, с учётом `orientation`.
    pub width: u32,
    pub height: u32,
    /// Поворот и отражение из EXIF, от 1 до 8. Камера хранит снимок так, как
    /// его видела матрица.
    pub orientation: u8,
}

impl Picture {
    /// Какие углы хранимого изображения видны в левом верхнем, правом верхнем,
    /// правом нижнем и левом нижнем углах страницы.
    pub fn corners(&self) -> [(u8, u8); 4] {
        // Номера углов `CORNERS` для каждого значения EXIF.
        let order: [usize; 4] = match self.orientation {
            2 => [1, 0, 3, 2],
            3 => [2, 3, 0, 1],
            4 => [3, 2, 1, 0],
            5 => [0, 3, 2, 1],
            6 => [3, 0, 1, 2],
            7 => [2, 1, 0, 3],
            8 => [1, 2, 3, 0],
            _ => [0, 1, 2, 3],
        };
        order.map(|index| CORNERS[index])
    }

    /// Поворачивает по часовой стрелке вместе со страницей.
    pub(crate) fn turn(&mut self) {
        self.orientation = match self.orientation {
            2 => 7,
            3 => 8,
            4 => 5,
            5 => 2,
            6 => 3,
            7 => 4,
            8 => 1,
            _ => 6,
        };
        (self.width, self.height) = (self.height, self.width);
    }

    /// Вписывает изображение в середину области без искажения.
    pub(crate) fn fitted(&self, area: &Rect) -> Rect {
        area.fitted(self.width.max(1) as f32, self.height.max(1) as f32)
    }

    /// Место без указанной области: середина страницы, естественный размер
    /// при 96 точках на дюйм, но не больше половины страницы.
    pub(crate) fn placed(&self, page: &Rect) -> Rect {
        let natural = |side: u32| side as f32 * 0.75;
        let (width, height) = (
            natural(self.width).min(page.width / 2.0),
            natural(self.height).min(page.height / 2.0),
        );
        self.fitted(&Rect::new(
            page.x + (page.width - width) / 2.0,
            page.y + (page.height - height) / 2.0,
            width,
            height,
        ))
    }
}
