//! Изменение размеров без перестройки сетки или замены ресурса.
use crate::picture::turned;
use crate::{Document, EditError, InlineObject, OBJECT, ObjectKind, Operation, Place, Selection};
use ro_i18n::Phrase;

pub(crate) fn invalid_column() -> EditError {
    EditError::Structure(Phrase::new(
        "Выберите простую таблицу. Оставьте обоим столбцам хотя бы по 10 пт",
        "Choose a simple table and leave at least 10 pt in each column",
    ))
}
pub(crate) fn invalid_image() -> EditError {
    EditError::Structure(Phrase::new(
        "Нужен один рисунок, одна диаграмма или одна фигура в абзаце и размеры от 1 до 1584 пт",
        "Use one picture, chart or shape per paragraph and dimensions between 1 and 1584 pt",
    ))
}

impl Document {
    fn column(&self, s: &Selection) -> Option<(usize, usize)> {
        let Place::Cell { table, row, column } = self.paragraph(s.head.paragraph).ok()?.place
        else {
            return None;
        };
        let t = self.tables.get(table as usize)?;
        (s.anchor.paragraph == s.head.paragraph
            && !t.protected_widths
            && t.columns >= 2
            && column < t.columns
            && t.area_at(row, column).columns == 1
            && t.columns as usize == t.widths.len()
            && t.widths.iter().all(|w| (1..=31680).contains(w)))
        .then_some((table as usize, column as usize))
    }
    pub fn column_width(&self, s: &Selection) -> Option<u32> {
        let (table, i) = self.column(s)?;
        Some(self.tables[table].widths[i])
    }
    pub(crate) fn resize_column(&self, s: &Selection, n: i32) -> Result<Operation, EditError> {
        let (table, i) = self.column(s).ok_or_else(invalid_column)?;
        let widths = &self.tables[table].widths;
        // Последняя колонка делит ширину с левой, остальные — с правой.
        let first = i.min(widths.len() - 2);
        let other = (widths[first] + widths[first + 1]) as i32 - n.clamp(0, 31680);
        if !(200..=31680).contains(&n) || !(200..=31680).contains(&other) {
            return Err(invalid_column());
        }
        let mut pair = [other as u32; 2];
        pair[i - first] = n as u32;
        Ok(Operation::ColumnPair(table, first, pair))
    }

    /// Выделенный или единственный рисунок, диаграмма или фигура абзаца и номер
    /// среди его объектов.
    pub(crate) fn framed(&self, s: &Selection) -> Option<(usize, &InlineObject)> {
        if s.anchor.paragraph != s.head.paragraph {
            return None;
        }
        let content = &self.paragraph(s.head.paragraph).ok()?.content;
        let objects = content.objects().iter().enumerate();
        let mut framed = objects.filter(|(_, object)| object.kind.is_framed());
        // Выделенный объект однозначен и среди соседей.
        let (from, to) = (
            s.anchor.offset.min(s.head.offset),
            s.anchor.offset.max(s.head.offset),
        );
        if content.text().get(from..to) == Some(OBJECT.encode_utf8(&mut [0; 4])) {
            let before = content.text()[..from].matches(OBJECT).count();
            return framed.find(|(index, _)| *index == before);
        }
        let found = framed.next()?;
        framed.next().is_none().then_some(found)
    }

    /// Номер объекта в абзаце, его размер на странице и поворот. Диаграмма и
    /// фигура меняют стороны независимо, рисунок сохраняет пропорции.
    fn image(&self, s: &Selection) -> Option<(usize, (f32, f32), &InlineObject)> {
        let (index, image) = self.framed(s)?;
        let (w, h) = image.size?;
        let is_seen = w > 0. && h > 0. || image.is_line() && w >= 0. && h >= 0.;
        let is_open = !image.protected_size && is_seen;
        is_open.then(|| (index, turned(image.look, (w, h)), image))
    }
    pub fn image_size(&self, s: &Selection) -> Option<(f32, f32)> {
        Some(self.image(s)?.1)
    }
    pub(crate) fn resize_image(
        &self,
        s: &Selection,
        n: i32,
        width: bool,
    ) -> Result<Operation, EditError> {
        let (index, (w, h), image) = self.image(s).ok_or_else(invalid_image)?;
        let value = n as f32 / 20.;
        let is_free = matches!(image.kind, ObjectKind::Chart | ObjectKind::Shape);
        let size = match (width, is_free) {
            (true, true) => (value, h),
            (false, true) => (w, value),
            (true, false) => (value, value * h / w),
            (false, false) => (value * w / h, value),
        };
        let least = if image.is_line() { 0.0 } else { 1.0 };
        if ![size.0, size.1]
            .iter()
            .all(|v| (least..=1584.0).contains(v))
        {
            return Err(invalid_image());
        }
        let size = turned(image.look, size);
        Ok(Operation::ImageSize(s.head.paragraph, index, size))
    }
}
