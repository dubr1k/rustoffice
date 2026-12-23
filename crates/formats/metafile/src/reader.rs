//! Числа записи. За концом данных чисел нет.

#[derive(Clone, Copy)]
pub(crate) struct Reader<'a>(pub &'a [u8]);

impl<'a> Reader<'a> {
    fn take<const N: usize>(self, at: usize) -> Option<[u8; N]> {
        self.0.get(at..at.checked_add(N)?)?.try_into().ok()
    }

    pub fn byte(self, at: usize) -> Option<u8> {
        self.0.get(at).copied()
    }

    pub fn u16(self, at: usize) -> Option<u16> {
        self.take(at).map(u16::from_le_bytes)
    }

    pub fn i16(self, at: usize) -> Option<i16> {
        self.take(at).map(i16::from_le_bytes)
    }

    pub fn u32(self, at: usize) -> Option<u32> {
        self.take(at).map(u32::from_le_bytes)
    }

    /// Смещение или длина.
    pub fn index(self, at: usize) -> Option<usize> {
        self.u32(at).and_then(|value| usize::try_from(value).ok())
    }

    pub fn long(self, at: usize) -> Option<f64> {
        self.take(at).map(i32::from_le_bytes).map(f64::from)
    }

    pub fn short(self, at: usize) -> Option<f64> {
        self.i16(at).map(f64::from)
    }

    pub fn float(self, at: usize) -> Option<f64> {
        let value = self.take(at).map(f32::from_le_bytes)?;
        value.is_finite().then(|| f64::from(value))
    }

    /// Цвет COLORREF.
    pub fn color(self, at: usize) -> Option<[u8; 3]> {
        let [red, green, blue, _] = self.take(at)?;
        Some([red, green, blue])
    }

    pub fn part(self, at: usize, length: usize) -> Option<&'a [u8]> {
        self.0.get(at..at.checked_add(length)?)
    }

    /// Точка из двух чисел по 32 бита.
    pub fn point(self, at: usize) -> Option<[f64; 2]> {
        Some([self.long(at)?, self.long(at + 4)?])
    }

    /// Точка из двух чисел по 16 бит.
    pub fn small_point(self, at: usize) -> Option<[f64; 2]> {
        Some([self.short(at)?, self.short(at + 2)?])
    }

    /// Прямоугольник: левый верхний и правый нижний углы.
    pub fn area(self, at: usize) -> Option<[[f64; 2]; 2]> {
        Some([self.point(at)?, self.point(at + 8)?])
    }
}
