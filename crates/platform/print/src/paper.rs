/// Стандартная бумага, под которую подошла страница.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Paper {
    /// Имя для CUPS.
    pub name: &'static str,
    /// Номер для Windows.
    pub code: i16,
    width: f32,
    height: f32,
}

impl Paper {
    const ALL: [Self; 8] = [
        Self::new("A4", 9, 595.28, 841.89),
        Self::new("A3", 8, 841.89, 1190.55),
        Self::new("A5", 11, 419.53, 595.28),
        Self::new("A6", 70, 297.64, 419.53),
        Self::new("Letter", 1, 612.0, 792.0),
        Self::new("Legal", 5, 612.0, 1008.0),
        Self::new("Executive", 7, 522.0, 756.0),
        Self::new("Tabloid", 3, 792.0, 1224.0),
    ];

    const fn new(name: &'static str, code: i16, width: f32, height: f32) -> Self {
        Self {
            name,
            code,
            width,
            height,
        }
    }

    /// Бумага страницы, стоящей вертикально или лежащей.
    pub fn of((width, height): (f32, f32)) -> Option<Self> {
        let (short, long) = (width.min(height), width.max(height));
        // Word и Excel округляют размер листа.
        let is_near = |one: f32, other: f32| (one - other).abs() <= 2.0;
        let mut all = Self::ALL.into_iter();
        all.find(|own| is_near(own.width, short) && is_near(own.height, long))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paper_is_found_in_both_orientations() {
        assert_eq!(Paper::of((595.0, 842.0)).unwrap().name, "A4");
        assert_eq!(Paper::of((792.0, 612.0)).unwrap().name, "Letter");
        assert_eq!(Paper::of((960.0, 540.0)), None);
    }
}
