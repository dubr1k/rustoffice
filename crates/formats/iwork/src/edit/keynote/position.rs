//! Сдвиг таблицы или надписи. У растущей надписи исходная точка бывает в середине
//! или в конце текста. Сохраняем её привязку, меняя только координаты.

use ro_slides::Frame;

use crate::edit::Edits;
use crate::file::{Draft, Message};
use crate::paint::emu;
use crate::{IworkError, ids};

pub fn translate(edits: &mut Edits, id: u64, old: Frame, new: Frame) -> Result<(), IworkError> {
    let own = edits.file.object(id).ok_or(IworkError::Unverified)?;
    let depth = match own.kind {
        ids::TABLE_INFO => 3,
        ids::TEXT_SHAPE => 4,
        ids::PLACEHOLDER | 12 => 5,
        _ => return Err(IworkError::UnsupportedEdit),
    };
    let delta = |old: i64, new: i64| {
        new.checked_sub(old)
            .map(|d| d as f64 / emu(1.0) as f64)
            .ok_or(IworkError::UnsupportedEdit)
    };
    let by = (delta(old.x, new.x)?, delta(old.y, new.y)?);
    let bytes = moved(own.message, depth, by).ok_or(IworkError::UnsupportedEdit)?;
    edits.put(id, bytes);
    Ok(())
}

/// До точки ведут одиночные поля номер один. Повтор, чужой тип поля или
/// отсутствующие координаты не позволяют однозначно определить место.
fn moved(own: Message, depth: usize, by: (f64, f64)) -> Option<Vec<u8>> {
    if depth == 0 {
        return point(own, by);
    }
    let mut output = Draft::default();
    let mut seen = false;
    for (field, raw, inner) in own.fields()? {
        if field != 1 {
            output.raw(raw);
        } else if std::mem::replace(&mut seen, true) {
            return None;
        } else {
            output.bytes(field, &moved(inner?, depth - 1, by)?);
        }
    }
    seen.then(|| output.finish())
}

fn point(own: Message, by: (f64, f64)) -> Option<Vec<u8>> {
    let mut output = Draft::default();
    let mut seen = [false; 2];
    for (field, raw, _) in own.fields()? {
        let delta = match field {
            1 => by.0,
            2 => by.1,
            _ => {
                output.raw(raw);
                continue;
            }
        };
        if std::mem::replace(&mut seen[field as usize - 1], true) {
            return None;
        }
        let value = own.float(field)? + delta;
        if !value.is_finite() || value.abs() >= 1e6 {
            return None;
        }
        // Координаты хранятся как float или double. Оставляем исходный тип.
        let (tag, number) = raw.split_first()?;
        output.raw(&[*tag]);
        match (tag & 7, number.len()) {
            (1, 8) => output.raw(&value.to_le_bytes()),
            (5, 4) => output.raw(&(value as f32).to_le_bytes()),
            _ => return None,
        }
    }
    (seen == [true, true]).then(|| output.finish())
}
