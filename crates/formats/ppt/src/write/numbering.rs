//! Нумерация абзацев отдельными данными, как её хранит PowerPoint 2000.

use ro_codecs::bytes::Put;
use ro_slides::{Bullet, Count, Digits};

use super::records::{atom, tagged};
use crate::ids;

/// Описания нумерации по порядку. Соседние абзацы с одним видом пользуются
/// одним описанием.
#[derive(Debug, Default)]
pub struct Numbering {
    data: Vec<u8>,
    count: u8,
    last: Option<Option<(u16, u16)>>,
}

/// Вид номера в файле.
fn scheme(own: &Count) -> u16 {
    // С точкой, с одной скобкой, с двумя.
    let kinds = match own.digits {
        Digits::Arabic => [3, 2, 12],
        Digits::SmallLetters => [0, 9, 8],
        Digits::Letters => [1, 11, 10],
        Digits::SmallRoman => [6, 5, 4],
        Digits::Roman => [7, 15, 14],
    };
    match own.sample.trim() {
        "%)" => kinds[1],
        "(%)" => kinds[2],
        // Без знаков бывают только числа.
        "%" if own.digits == Digits::Arabic => 13,
        _ => kinds[0],
    }
}

impl Numbering {
    /// Номер описания для абзаца.
    pub fn mark(&mut self, bullet: Option<&Bullet>) -> u8 {
        let own = match bullet {
            Some(Bullet::Number(own)) => Some((scheme(own), own.start.clamp(1, 32_767) as u16)),
            _ => None,
        };
        if self.last != Some(own) {
            if self.last.is_some() {
                self.count = (self.count + 1) % 16;
            }
            self.last = Some(own);
            match own {
                Some((scheme, start)) => {
                    self.data.put_u32(0x0300_0000);
                    self.data.put_u16(1);
                    self.data.put_u16(scheme);
                    self.data.put_u16(start);
                }
                None => self.data.put_u32(0),
            }
            // Символы и язык остаются прежними.
            self.data.put_u32(0);
            self.data.put_u32(0);
        }
        self.count
    }

    pub fn write(&self) -> Vec<u8> {
        tagged("___PPT9", &atom(ids::NUMBERING, 0, &self.data))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn neighbours_share_a_description() {
        let mut own = Numbering::default();
        let number = Bullet::Number("%.".into());
        let marks = [
            own.mark(None),
            own.mark(Some(&number)),
            own.mark(Some(&number)),
            own.mark(None),
        ];
        assert_eq!(marks, [0, 1, 1, 2]);
    }
}
