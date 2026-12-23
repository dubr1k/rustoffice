//! Круговая диаграмма с подписями справа.

use std::f32::consts::TAU;

use ro_diagrams::Pie;

use crate::Measure;
use crate::scene::{Anchor, Item, Outline, Paint, Rect, Scene};

const RADIUS: f32 = 95.0;
/// Долю меньше этой подпись не поместит.
const SMALL: f64 = 0.04;

pub fn layout(pie: &Pie, measure: Measure<'_>) -> Scene {
    let total: f64 = pie.parts.iter().map(|(_, value)| value).sum();
    let mut items = Vec::new();
    let title = match pie.title.is_empty() {
        true => 0.0,
        false => measure(&pie.title).1 + 14.0,
    };
    let center = (RADIUS, title + RADIUS);
    let mut from = 0.0_f32;
    let mut shares = Vec::new();
    for (index, (_, value)) in pie.parts.iter().enumerate() {
        let share = value / total;
        let to = from + share as f32 * TAU;
        items.push(Item::Sector {
            center,
            radius: RADIUS,
            from,
            to,
            index,
        });
        if share >= SMALL {
            let (sin, cos) = ((from + to) / 2.0).sin_cos();
            let at = (center.0 + sin * RADIUS * 0.7, center.1 - cos * RADIUS * 0.7);
            shares.push(Item::Text {
                text: format!("{:.0}%", share * 100.0),
                at,
                anchor: Anchor::Center,
                is_bold: true,
                is_covering: false,
            });
        }
        from = to;
    }
    items.append(&mut shares);
    let left = 2.0 * RADIUS + 28.0;
    let names: Vec<(String, f32, f32)> = pie
        .parts
        .iter()
        .map(|(name, value)| {
            let text = match pie.shows_values {
                true => format!("{name}: {value}"),
                false => name.clone(),
            };
            let (width, height) = measure(&text);
            (text, width, height.max(14.0) + 8.0)
        })
        .collect();
    let height: f32 = names.iter().map(|(.., height)| height).sum();
    let body = (2.0 * RADIUS).max(height);
    let mut y = title + (body - height) / 2.0;
    let mut right = 2.0 * RADIUS;
    for (index, (text, width, height)) in names.into_iter().enumerate() {
        let middle = y + height / 2.0;
        items.push(Item::Shape {
            outline: Outline::Note,
            rect: Rect::around((left + 6.0, middle), (12.0, 12.0)),
            paint: Paint::Series(index),
        });
        items.push(Item::Text {
            text,
            at: (left + 20.0, middle),
            anchor: Anchor::Left,
            is_bold: false,
            is_covering: false,
        });
        right = right.max(left + 20.0 + width);
        y += height;
    }
    if !pie.title.is_empty() {
        right = right.max(measure(&pie.title).0);
        items.push(Item::Text {
            text: pie.title.clone(),
            at: (right / 2.0, (title - 14.0) / 2.0),
            anchor: Anchor::Center,
            is_bold: true,
            is_covering: false,
        });
    }
    let area = Rect {
        left: 0.0,
        top: 0.0,
        width: right,
        height: title + body,
    };
    Scene::within(items, area.grown(4.0))
}
