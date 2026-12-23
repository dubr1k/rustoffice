//! Часть строки, которая движется отдельно: слово или буква.

use std::ops::Range;
use std::sync::Arc;

use egui::emath::Rot2;
use egui::{Galley, Rect, Vec2};

use crate::pose::Pose;

/// Оставляет от абзаца символы `range` и ставит их в позу: размер и поворот
/// вокруг собственной середины. Возвращает и место части в абзаце. `None` —
/// рисовать нечего.
pub(crate) fn piece(
    galley: &Galley,
    range: &Range<usize>,
    pose: &Pose,
) -> Option<(Arc<Galley>, Rect)> {
    let mut own = galley.clone();
    let mut bounds = Rect::NOTHING;
    let mut at = 0;
    for placed in &mut own.rows {
        let first = at;
        let count = placed.row.glyphs.len();
        at += count + usize::from(placed.ends_with_newline);
        let inside = range.start.max(first)..range.end.min(first + count);
        let row = Arc::make_mut(&mut placed.row);
        if inside.is_empty() {
            row.visuals.mesh.clear();
            row.visuals.mesh_bounds = Rect::NOTHING;
            continue;
        }
        let kept = inside.start - first..inside.end - first;
        let (left, right) = (
            row.glyphs[kept.start].pos.x,
            row.glyphs[kept.end - 1].max_x(),
        );
        let letters = row.visuals.glyph_vertex_range.clone();
        let mut is_kept = vec![false; row.visuals.mesh.vertices.len()];
        for glyph in &row.glyphs[kept] {
            let start = glyph.first_vertex as usize;
            if !glyph.uv_rect.is_nothing()
                && let Some(corners) = is_kept.get_mut(start..start + 4)
            {
                corners.fill(true);
            }
        }
        for (index, vertex) in row.visuals.mesh.vertices.iter_mut().enumerate() {
            if !letters.contains(&index) {
                // Подчёркивание и фон делятся на части вместе с буквами.
                vertex.pos.x = vertex.pos.x.clamp(left, right.max(left));
                is_kept[index] = true;
            }
        }
        let mesh = &mut row.visuals.mesh;
        let triangles = mesh.indices.as_chunks::<3>().0.iter();
        let triangles = triangles.filter(|corners| {
            let mut corners = corners.iter();
            corners.all(|index| is_kept.get(*index as usize) == Some(&true))
        });
        mesh.indices = triangles.flatten().copied().collect();
        let line = Rect::from_x_y_ranges(left..=right.max(left), 0.0..=row.size.y);
        bounds = bounds.union(line.translate(placed.pos.to_vec2()));
    }
    if !bounds.is_finite() {
        return None;
    }
    let middle = bounds.center();
    let turn = Rot2::from_angle(pose.turn.to_radians());
    let is_plain = pose.scale == Vec2::splat(1.0) && pose.turn == 0.0;
    let mut drawn = Rect::NOTHING;
    for placed in &mut own.rows {
        let corner = placed.pos.to_vec2();
        let row = Arc::make_mut(&mut placed.row);
        if row.visuals.mesh.indices.is_empty() {
            continue;
        }
        if !is_plain {
            for vertex in &mut row.visuals.mesh.vertices {
                let away = vertex.pos + corner - middle;
                vertex.pos = middle + turn * (away * pose.scale) - corner;
            }
        }
        row.visuals.mesh_bounds = row.visuals.mesh.calc_bounds();
        drawn = drawn.union(row.visuals.mesh_bounds.translate(corner));
    }
    own.mesh_bounds = drawn;
    Some((Arc::new(own), bounds))
}
