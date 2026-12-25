//! Ластик удаляет рисунок целиком. Его рамка нужна лишь для быстрого отсева.

use egui::Pos2;
use ro_pdf::{AnnotationId, AnnotationKind, Body, Page};

use crate::marks::{Sheet, stroke_path};

/// Допуск в экранных точках по обе стороны от линии.
const EXTRA: f32 = 2.0;

pub(crate) fn hit(page: &Page, sheet: Sheet, at: Pos2) -> Option<AnnotationId> {
    if !sheet.area.contains(at) {
        return None;
    }
    for mark in page.annotations.iter().rev() {
        let (AnnotationKind::Ink, Body::Ink(ink)) = (mark.kind, &mark.body) else {
            continue;
        };
        if !sheet.rect(&mark.rect).expand(EXTRA).contains(at) {
            continue;
        }
        let radius = ink.width * sheet.scale * 0.5 + EXTRA;
        for stroke in &ink.strokes {
            let Some(first) = stroke.first() else {
                continue;
            };
            if at.distance(sheet.point(*first)) <= radius {
                return Some(mark.id);
            }
            let path = stroke_path(*first, stroke, sheet);
            if path
                .windows(2)
                .any(|pair| distance(at, pair[0], pair[1]) <= radius)
            {
                return Some(mark.id);
            }
        }
    }
    None
}

fn distance(at: Pos2, from: Pos2, to: Pos2) -> f32 {
    let line = to - from;
    let length = line.length_sq();
    if length == 0.0 {
        return at.distance(from);
    }
    let fraction = (at - from).dot(line) / length;
    at.distance(from + line * fraction.clamp(0.0, 1.0))
}
