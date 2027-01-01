//! Внешний измеритель читает номер кадра из полосы в тестовом окне.
//! Не снимаем экран из приложения и не записываем содержимое документа.
use egui::{Color32, Context, Id, LayerId, Order, Rect, pos2, vec2};
use ro_documents::DocumentKind;

use crate::steps::Probe;

#[derive(Default)]
pub struct Marker {
    samples: Vec<(u64, Probe, usize)>,
}

impl Marker {
    pub fn begin(&mut self, probe: Probe, events: usize) {
        self.samples.push((ticks(), probe, events));
    }

    /// Повторный проход egui и кадры без новых событий сохраняют номер.
    pub fn paint(&self, ctx: &Context) {
        let painter = ctx.layer_painter(LayerId::new(Order::Debug, Id::unique("bench-marker")));
        let code = barcode(self.samples.len());
        let origin = ctx.content_rect().min + vec2(12., 12.);
        for bit in 0..32 {
            let at = pos2(origin.x + 6. * bit as f32, origin.y);
            let white = code & (1 << bit) != 0;
            let color = if white {
                Color32::WHITE
            } else {
                Color32::BLACK
            };
            painter.rect_filled(Rect::from_min_size(at, vec2(6., 12.)), 0., color);
        }
    }

    pub fn report(&self, kinds: &[DocumentKind]) -> bool {
        let mut valid = true;
        for (i, (time, probe, count)) in self.samples.iter().enumerate() {
            eprintln!("mark {} {time} {probe:?} {count}", i + 1);
        }
        // Каждая серия движения должна дойти целиком даже при пропуске кадров.
        for &kind in kinds {
            for probe in [Probe::Paced(kind), Probe::Pinch(kind)] {
                let total: usize = self
                    .samples
                    .iter()
                    .filter(|(_, key, _)| *key == probe)
                    .map(|(_, _, count)| count)
                    .sum();
                eprintln!("delivered {probe:?} {total}");
                valid &= total == crate::motion::EVENTS;
            }
        }
        valid
    }
}

fn barcode(id: usize) -> u32 {
    let n = u16::try_from(id).expect("слишком много кадров в одном прогоне");
    let [lo, hi] = n.to_le_bytes();
    u32::from_le_bytes([0xA7, lo, hi, lo ^ hi ^ 0x5C])
}

#[cfg(target_os = "macos")]
#[allow(unsafe_code)]
unsafe extern "C" {
    fn mach_absolute_time() -> u64;
}

#[cfg(target_os = "macos")]
#[allow(unsafe_code)]
fn ticks() -> u64 {
    // SAFETY: чтение монотонного счётчика Mach, параметры и буферы не требуются.
    unsafe { mach_absolute_time() }
}

#[cfg(not(target_os = "macos"))]
fn ticks() -> u64 {
    use std::sync::OnceLock;
    use std::time::Instant;
    static START: OnceLock<Instant> = OnceLock::new();
    START.get_or_init(Instant::now).elapsed().as_nanos() as u64
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn marker_survives_byte_boundary_and_detects_one_flipped_bit() {
        let read = |code: u32| {
            let [header, lo, hi, check] = code.to_le_bytes();
            (header == 0xA7 && lo ^ hi ^ 0x5C == check).then_some(u16::from_le_bytes([lo, hi]))
        };
        for id in [0, 1, 255, 256, 3000, 65535] {
            let code = barcode(id);
            assert_eq!(read(code), Some(id as u16));
            for bit in 0..32 {
                assert_eq!(read(code ^ (1 << bit)), None);
            }
        }
    }
}
