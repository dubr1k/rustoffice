//! Расшифровка потока рисунков.

use ro_encryption::Keystream;

/// Рисунки, у которых перед данными стоит описание метафайла.
const METAFILES: std::ops::RangeInclusive<u16> = 0xF01A..=0xF01C;
const ENTRY: u16 = 0xF007;
/// Поля описания рисунка в списке.
const ENTRY_FIELDS: [usize; 11] = [1, 1, 16, 2, 4, 4, 4, 1, 1, 1, 1];

/// Каждое поле рисунка зашифровано отдельно одним и тем же ключом.
pub fn reveal(stream: &mut [u8], key: &Keystream) {
    let mut at = 0;
    while let Some(own) = stream.get_mut(at..).filter(|own| own.len() >= 8) {
        let mut field = Fields { data: own, at: 0 };
        field.next(8, key);
        let head = &field.data[..8];
        let instance = u16::from_le_bytes([head[0], head[1]]) >> 4;
        let kind = u16::from_le_bytes([head[2], head[3]]);
        let size = u32::from_le_bytes([head[4], head[5], head[6], head[7]]) as usize;
        let end = size.saturating_add(8).min(field.data.len());
        if kind == ENTRY {
            for size in ENTRY_FIELDS {
                field.next(size, key);
            }
            // За описанием в том же порядке стоит сам рисунок.
            at += field.at;
            continue;
        }
        let marks = if instance & 1 == 1 { 2 } else { 1 };
        for _ in 0..marks {
            field.next(16, key);
        }
        field.next(if METAFILES.contains(&kind) { 34 } else { 1 }, key);
        field.next(end.saturating_sub(field.at), key);
        at += end.max(8);
    }
}

struct Fields<'a> {
    data: &'a mut [u8],
    at: usize,
}

impl Fields<'_> {
    fn next(&mut self, size: usize, key: &Keystream) {
        let end = self.at.saturating_add(size).min(self.data.len());
        key.apply(0, &mut self.data[self.at..end]);
        self.at = end;
    }
}
