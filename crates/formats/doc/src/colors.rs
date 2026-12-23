//! Палитра Word. Нулевой номер — обычный цвет.

const COLORS: [[u8; 3]; 16] = [
    [0x00, 0x00, 0x00],
    [0x00, 0x00, 0xFF],
    [0x00, 0xFF, 0xFF],
    [0x00, 0xFF, 0x00],
    [0xFF, 0x00, 0xFF],
    [0xFF, 0x00, 0x00],
    [0xFF, 0xFF, 0x00],
    [0xFF, 0xFF, 0xFF],
    [0x00, 0x00, 0x80],
    [0x00, 0x80, 0x80],
    [0x00, 0x80, 0x00],
    [0x80, 0x00, 0x80],
    [0x80, 0x00, 0x00],
    [0x80, 0x80, 0x00],
    [0x80, 0x80, 0x80],
    [0xC0, 0xC0, 0xC0],
];

pub fn palette(index: u8) -> Option<[u8; 3]> {
    COLORS.get(usize::from(index).checked_sub(1)?).copied()
}

/// Номер ближайшего цвета палитры и точно ли он совпал.
pub fn nearest(color: [u8; 3]) -> (u8, bool) {
    let far = |own: &[u8; 3]| -> u32 {
        let pairs = own.iter().zip(color);
        pairs.map(|(a, b)| u32::from(a.abs_diff(b)).pow(2)).sum()
    };
    let known = COLORS.iter().enumerate();
    let best = known.min_by_key(|(_, own)| far(own));
    best.map_or((0, false), |(index, own)| (index as u8 + 1, *own == color))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_nearest_color_is_found() {
        assert_eq!(nearest([0xFF, 0, 0]), (6, true));
        assert_eq!(nearest([0xC4, 0xBE, 0xC1]), (16, false));
        assert_eq!(palette(6), Some([0xFF, 0, 0]));
        assert_eq!(palette(0), None);
    }
}
