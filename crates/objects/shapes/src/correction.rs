//! Яркость и контраст в стотысячных долях DrawingML.
//! Меняем только представление, значения альфа-канала остаются прежними.

#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Default, Hash, serde::Serialize, serde::Deserialize,
)]
pub struct Correction {
    pub brightness: i32,
    pub contrast: i32,
}

impl Correction {
    pub fn valid(self) -> bool {
        [self.brightness, self.contrast]
            .into_iter()
            .all(|n| (-100_000..=100_000).contains(&n))
    }

    pub fn percent(self) -> [f64; 2] {
        [self.brightness, self.contrast].map(|n| f64::from(n) / 1000.)
    }

    /// Таблица для каналов до умножения на прозрачность.
    pub fn channels(self) -> [u8; 256] {
        let c = self.contrast.clamp(-100000, 100000) as f64 / 100000.;
        let b = self.brightness.clamp(-100000, 100000) as f64 / 100000.;
        let slope = if c < 0. {
            1. + c
        } else {
            1. / (1. - c).max(1. / 255.)
        };
        std::array::from_fn(|i| {
            let value = ((i as f64 / 255. - 0.5) * slope + 0.5).clamp(0., 1.);
            let value = if b >= 0. {
                value + (1. - value) * b
            } else {
                value * (1. + b)
            };
            (255. * value).round() as u8
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn neutral_and_extremes() {
        let identity = Correction::default().channels();
        assert_eq!(identity, std::array::from_fn(|i| i as u8));
        for (brightness, expected) in [(-100000, 0), (100000, 255)] {
            assert_eq!(
                Correction {
                    brightness,
                    contrast: 0
                }
                .channels(),
                [expected; 256]
            );
        }
        let high = Correction {
            brightness: 0,
            contrast: 100000,
        }
        .channels();
        assert_eq!((high[40], high[180]), (0, 255));
        assert_eq!(
            Correction {
                brightness: 0,
                contrast: -100000
            }
            .channels(),
            [128; 256]
        );
    }
}
