//! Выравнивание по ширине. egui при растягивании сдвигает строку к нулю и
//! теряет отступ первой строки, выступ и табуляцию в начале. Здесь растут
//! только пробелы, а всё левее последней табуляции остаётся на месте.

use std::sync::Arc;

use egui::Galley;
use egui::epaint::text::{Glyph, PlacedRow, Row};

/// Растягивает строки абзаца до ширины, кроме последней и строк перед ручным
/// разрывом.
pub(crate) fn stretch(galley: &mut Galley, width: f32) {
    let pixels = galley.pixels_per_point.max(f32::EPSILON);
    let last = galley.rows.len().saturating_sub(1);
    for placed in &mut galley.rows[..last] {
        if !placed.ends_with_newline {
            stretch_row(placed, width, pixels);
        }
    }
}

fn stretch_row(placed: &mut PlacedRow, width: f32, pixels: f32) {
    let glyphs = &placed.row.glyphs;
    let after_tab = glyphs.iter().rposition(|glyph| glyph.chr == '\t');
    let from = after_tab.map_or(0, |tab| tab + 1);
    let is_ink = |glyph: &Glyph| glyph.chr != ' ';
    let Some(first) = glyphs[from..].iter().position(is_ink) else {
        return;
    };
    let Some(end) = glyphs.iter().rposition(is_ink) else {
        return;
    };
    let words = from + first..end;
    let count = glyphs[words.clone()]
        .iter()
        .filter(|glyph| glyph.chr == ' ')
        .count();
    let room = width - placed.pos.x - glyphs[end].max_x();
    if count == 0 || room <= 0.0 {
        return;
    }
    let extra = room / count as f32;
    // Где начинается сдвиг и на сколько: по этим границам двигаются и черты.
    let mut steps = vec![(f32::NEG_INFINITY, 0.0)];
    let mut passed = 0;
    let row: &mut Row = Arc::make_mut(&mut placed.row);
    for (index, glyph) in row.glyphs.iter_mut().enumerate() {
        let shift = (extra * passed as f32 * pixels).round() / pixels;
        if glyph.chr == ' ' && words.contains(&index) {
            passed += 1;
            steps.push((
                glyph.max_x() - 0.01,
                (extra * passed as f32 * pixels).round() / pixels,
            ));
        }
        if shift == 0.0 {
            continue;
        }
        glyph.pos.x += shift;
        if !glyph.uv_rect.is_nothing() {
            let start = glyph.first_vertex as usize;
            let corners = row.visuals.mesh.vertices.get_mut(start..start + 4);
            for vertex in corners.into_iter().flatten() {
                vertex.pos.x += shift;
            }
        }
    }
    let letters = row.visuals.glyph_vertex_range.clone();
    for (index, vertex) in row.visuals.mesh.vertices.iter_mut().enumerate() {
        if !letters.contains(&index) {
            let step = steps.iter().rev().find(|(from, _)| vertex.pos.x >= *from);
            vertex.pos.x += step.map_or(0.0, |(_, shift)| *shift);
        }
    }
    row.visuals.mesh_bounds = row.visuals.mesh.calc_bounds();
    row.size.x = row.glyphs[end].max_x();
}
