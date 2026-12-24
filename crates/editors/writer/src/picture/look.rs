//! Поворот, отражение и обрезка рисунка. Само изображение не меняется.

use ro_i18n::Phrase;

use crate::{Document, EditError, ObjectKind, Operation, ParagraphId, Selection};

/// Четверть оборота в шестидесятитысячных долях градуса.
const QUARTER: i64 = 5_400_000;
/// Целое изображение в долях обрезки.
const WHOLE: i32 = 100_000;
/// Наименьшая видимая часть по каждой стороне.
const LEAST: i32 = 5_000;

/// Как изображение стоит в рамке.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
pub struct PictureLook {
    /// Обрезанная часть слева, сверху, справа и снизу в стотысячных долях.
    /// Отрицательное значение добавляет поле.
    pub crop: [i32; 4],
    /// Поворот по часовой стрелке в шестидесятитысячных долях градуса.
    pub rotation: i64,
    /// Отражение слева направо и сверху вниз. Оно идёт до поворота.
    pub flips: (bool, bool),
    #[serde(default)]
    pub correction: ro_shapes::Correction,
}

impl PictureLook {
    /// Положение снимка по отметке EXIF. `None` — такой отметки не бывает.
    pub fn upright(orientation: u8) -> Option<Self> {
        let (quarters, is_mirrored) = match orientation {
            0 | 1 => (0, false),
            2 => (0, true),
            3 => (2, false),
            4 => (2, true),
            5 => (3, true),
            6 => (1, false),
            7 => (1, true),
            8 => (3, false),
            _ => return None,
        };
        Some(Self {
            rotation: quarters * QUARTER,
            flips: (is_mirrored, false),
            ..Self::default()
        })
    }

    /// Ближайшее число четвертей оборота по часовой стрелке.
    fn quarters(self) -> usize {
        let turn = self.rotation.rem_euclid(4 * QUARTER);
        ((turn + QUARTER / 2) / QUARTER % 4) as usize
    }

    pub fn is_sideways(self) -> bool {
        self.quarters() % 2 == 1
    }

    /// Стороны рамки на странице вместо записанных в файле и обратно.
    fn swapped(self, (width, height): (f32, f32)) -> (f32, f32) {
        match self.is_sideways() {
            true => (height, width),
            false => (width, height),
        }
    }

    /// Место, которое занимает повёрнутая рамка.
    pub fn bounds(self, (width, height): (f32, f32)) -> (f32, f32) {
        if self.rotation % QUARTER == 0 {
            return self.swapped((width, height));
        }
        let angle = (self.rotation as f32 / 60_000.0).to_radians();
        let (sin, cos) = (angle.sin().abs(), angle.cos().abs());
        (width * cos + height * sin, width * sin + height * cos)
    }

    /// Стороны изображения, которые видны слева, сверху, справа и снизу.
    fn sides(self) -> [usize; 4] {
        let mut sides = [0, 1, 2, 3];
        if self.flips.0 {
            sides.swap(0, 2);
        }
        if self.flips.1 {
            sides.swap(1, 3);
        }
        sides.rotate_right(self.quarters());
        sides
    }

    /// Обрезка по сторонам, как их видно на странице.
    pub fn shown_crop(self) -> [i32; 4] {
        self.sides().map(|side| self.crop[side])
    }

    fn with_shown_crop(mut self, crop: [i32; 4]) -> Self {
        for (side, value) in self.sides().into_iter().zip(crop) {
            self.crop[side] = value;
        }
        self
    }

    /// Видимая часть изображения по ширине и высоте.
    fn visible(self) -> (i32, i32) {
        let [left, top, right, bottom] = self.crop;
        let part = |first: i32, last: i32| WHOLE.saturating_sub(first).saturating_sub(last);
        (part(left, right), part(top, bottom))
    }
}

/// Рисунок, вид которого меняет команда.
struct Spot {
    paragraph: ParagraphId,
    index: usize,
    size: (f32, f32),
    look: PictureLook,
}

fn invalid_crop() -> EditError {
    EditError::Structure(Phrase::new(
        "Обрезка каждой стороны от −100 до 95 %, а видимой должна остаться хотя бы двадцатая часть",
        "Crop each side by -100 to 95% and leave at least one twentieth visible",
    ))
}

impl Document {
    fn picture_spot(&self, selection: &Selection) -> Option<Spot> {
        let (index, image) = self.framed(selection)?;
        if image.kind != ObjectKind::Image || image.protected_size {
            return None;
        }
        let size = image
            .size
            .filter(|(width, height)| *width > 0.0 && *height > 0.0)?;
        Some(Spot {
            paragraph: selection.head.paragraph,
            index,
            size,
            look: image.look,
        })
    }

    /// Вид рисунка в абзаце, если его можно менять.
    pub fn picture_look(&self, selection: &Selection) -> Option<PictureLook> {
        self.picture_spot(selection).map(|spot| spot.look)
    }

    /// Обрезает рисунок по сторонам, видимым на странице. Масштаб
    /// сохраняется, поэтому рамка уменьшается вместе с видимой частью.
    pub(crate) fn crop_picture(
        &self,
        selection: &Selection,
        crop: [i32; 4],
    ) -> Result<Vec<Operation>, EditError> {
        let spot = self.picture_spot(selection);
        let spot = spot.ok_or_else(crate::sizing::invalid_image)?;
        if !crop
            .iter()
            .all(|side| (-WHOLE..=WHOLE - LEAST).contains(side))
        {
            return Err(invalid_crop());
        }
        let look = spot.look.with_shown_crop(crop);
        let (old, new) = (spot.look.visible(), look.visible());
        if new.0 < LEAST || new.1 < LEAST {
            return Err(invalid_crop());
        }
        if look == spot.look {
            return Ok(Vec::new());
        }
        let part = |size: f32, new: i32, old: i32| size * new as f32 / old.max(1) as f32;
        let size = (
            part(spot.size.0, new.0, old.0),
            part(spot.size.1, new.1, old.1),
        );
        if ![size.0, size.1]
            .iter()
            .all(|side| (0.5..=1584.0).contains(side))
        {
            return Err(crate::sizing::invalid_image());
        }
        Ok(vec![
            Operation::PictureLook(spot.paragraph, spot.index, look),
            Operation::ImageSize(spot.paragraph, spot.index, size),
        ])
    }

    /// Ставит рисунок под углом, кратным четверти оборота.
    pub(crate) fn turn_picture(
        &self,
        selection: &Selection,
        degrees: i32,
    ) -> Result<Vec<Operation>, EditError> {
        let spot = self.picture_spot(selection);
        let spot = spot.ok_or_else(crate::sizing::invalid_image)?;
        if degrees % 90 != 0 {
            return Err(EditError::Structure(Phrase::new(
                "Поворот задаётся с шагом 90 градусов",
                "Rotation is set in steps of 90 degrees",
            )));
        }
        let look = PictureLook {
            rotation: i64::from(degrees.rem_euclid(360)) * 60_000,
            ..spot.look
        };
        Ok(match look == spot.look {
            true => Vec::new(),
            false => vec![Operation::PictureLook(spot.paragraph, spot.index, look)],
        })
    }

    pub(crate) fn correct_picture(
        &self,
        selection: &Selection,
        correction: ro_shapes::Correction,
    ) -> Result<Vec<Operation>, EditError> {
        let spot = self
            .picture_spot(selection)
            .filter(|_| correction.valid())
            .ok_or_else(crate::sizing::invalid_image)?;
        if spot.look.correction == correction {
            return Ok(Vec::new());
        }
        let look = PictureLook {
            correction,
            ..spot.look
        };
        Ok(vec![Operation::PictureLook(
            spot.paragraph,
            spot.index,
            look,
        )])
    }

    pub(crate) fn swap_look(
        &mut self,
        id: ParagraphId,
        index: usize,
        look: PictureLook,
    ) -> Result<Operation, EditError> {
        if !look.correction.valid() {
            return Err(crate::sizing::invalid_image());
        }
        let at = self.index_of(id)?;
        let object = self.paragraphs[at].content.object_mut(index);
        let object = object.filter(|object| object.kind == ObjectKind::Image);
        let object = object.ok_or_else(crate::sizing::invalid_image)?;
        let old = std::mem::replace(&mut object.look, look);
        Ok(Operation::PictureLook(id, index, old))
    }
}

/// Размер на странице по записанному и обратно.
pub(crate) fn turned(look: PictureLook, size: (f32, f32)) -> (f32, f32) {
    look.swapped(size)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn crop_follows_the_sides_seen_on_the_page() {
        let turned = PictureLook {
            crop: [1, 2, 3, 4],
            rotation: QUARTER,
            ..PictureLook::default()
        };
        // Верх изображения смотрит вправо, левый край — вверх.
        assert_eq!(turned.shown_crop(), [4, 1, 2, 3]);
        let mirrored = PictureLook {
            flips: (true, false),
            ..turned
        };
        assert_eq!(mirrored.shown_crop(), [4, 3, 2, 1]);
        for look in [turned, mirrored] {
            assert_eq!(
                look.with_shown_crop([5, 6, 7, 8]).shown_crop(),
                [5, 6, 7, 8]
            );
        }
    }

    #[test]
    fn camera_marks_turn_the_frame() {
        let look = PictureLook::upright(6).unwrap();
        assert_eq!(look.bounds((40.0, 30.0)), (30.0, 40.0));
        assert_eq!(PictureLook::upright(1), Some(PictureLook::default()));
        assert_eq!(PictureLook::upright(9), None);
    }
}
