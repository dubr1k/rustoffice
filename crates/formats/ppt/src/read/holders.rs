//! Заполнители: заголовок, текст и колонтитулы.

use ro_odraw::Shape;
use ro_slides::HolderKey;

use crate::ids;

/// Вид заполнителя у фигуры.
pub(super) fn kind(shape: &Shape) -> Option<u8> {
    let data = shape.data.as_ref()?;
    if let Some(own) = data.child(ids::HOLDER) {
        let mut input = own.input();
        let place = input.u32()?;
        let kind = input.u8()?;
        // Такое место стоит у фигуры, которая заполнителем не является.
        if place != u32::MAX && kind != 0 {
            return Some(kind);
        }
    }
    data.child(ids::NEW_HOLDER)?.input().u8()
}

/// Ключ, по которому фигура находит образец. Номера те же, что у обычных
/// макетов PowerPoint.
pub(super) fn key(kind: u8) -> Option<HolderKey> {
    let (kind, index) = match kind {
        0x01 | 0x0D | 0x11 => ("title", None),
        0x03 | 0x0F => ("ctrTitle", None),
        0x04 | 0x10 => ("subTitle", Some(1)),
        0x02 | 0x0E | 0x12 => ("body", Some(1)),
        0x07 => ("dt", Some(10)),
        0x09 => ("ftr", Some(11)),
        0x08 => ("sldNum", Some(12)),
        _ => return None,
    };
    Some(HolderKey {
        kind: Some(kind.to_owned()),
        index,
    })
}

/// Текст заметок.
pub(super) fn is_notes(kind: u8) -> bool {
    matches!(kind, 0x06 | 0x0C)
}
