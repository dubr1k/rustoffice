//! Горизонтальная линейка. Перетаскивание даёт одну правку при отпускании.
use egui::{Align2, Rect, Sense, Ui, pos2, vec2};
use ro_i18n::Language;
use ro_writer::{LayoutEdit as E, TabKind, TabLeader, TabStop, WriterSession};

pub fn show(
    ui: &mut Ui,
    session: &WriterSession,
    paper: crate::paper::Paper,
    left: f32,
    scale: f32,
    l: Language,
) -> Option<E> {
    let sheet = paper.sheet;
    let doc = session.model();
    let paragraph = doc.paragraph(session.selection().head.paragraph).ok()?;
    let f = doc.paragraph_format(paragraph);
    let visual = ui.visuals();
    let top = ui.clip_rect().top();
    let rect = Rect::from_min_size(
        pos2(left, top),
        vec2(sheet.width, crate::paper::RULER_HEIGHT),
    );
    let painter = ui.painter().with_clip_rect(rect.intersect(ui.clip_rect()));
    let start = left + sheet.left;
    let end = left + sheet.width - sheet.right;
    painter.rect_filled(rect, 0.0, visual.extreme_bg_color);
    painter.rect_filled(
        Rect::from_min_max(pos2(start, top), pos2(end, rect.bottom())),
        0.0,
        visual.panel_fill,
    );
    let ink = visual.text_color();
    let step = 72.0 / 2.54 * scale;
    for i in 0..=((end - start) / step * 2.0).clamp(0.0, 120.0) as usize {
        let x = start + step * i as f32 * 0.5;
        painter.line_segment([pos2(x, top + 23.0), pos2(x, top + 26.)], (1.0, ink));
        if i % 2 == 0 && step > 15.0 {
            painter.text(
                pos2(x, top + 17.0),
                Align2::CENTER_CENTER,
                (i / 2).to_string(),
                ro_view_kit::control_font(ui, 10.0),
                ink,
            );
        }
    }
    let track = ui
        .interact(rect, ui.scope_id().with("ruler"), Sense::click())
        .on_hover_text(l.pick(
            "Щелчок добавляет табуляцию. Сдвиньте маркер к нулю для удаления. Шкала в см",
            "Click to add a tab stop. Drag to zero to remove it. Scale in cm",
        ));
    let point = |px: f32| (px * 20.0 / scale).round() as i32;
    let offset = |n: Option<i32>| n.unwrap_or(0) as f32 * scale / 20.0;
    let indent = start + offset(f.indent_start);
    let right = start + paper.width(0);
    let stops: Vec<TabStop> = f.stops().collect();
    // Поля правятся у раздела с курсором, когда линейка показывает его.
    let page = doc.section_at(paragraph.id).page;
    let has_margins = doc.open_band().is_none() && paper.is_of(page, scale);
    let mut result = None;
    let mut drag = ro_view_kit::ruler_drag(ui).filter(|(a, b, _)| (a.x - b.x).abs() >= 2.);
    if drag.is_none()
        && track.clicked()
        && let Some(p) = track.interact_pointer_pos()
        && p.x >= start
        && p.x <= right
    {
        result = Some(E::MoveTab(0, point(p.x - start)));
    }
    for (i, (x, y, label)) in [
        (start - 10.0, 19.0, l.pick("Левое поле", "Left margin")),
        (end + 10.0, 19.0, l.pick("Правое поле", "Right margin")),
        (indent, 32.0, l.pick("Отступ слева", "Left indent")),
        (
            indent + offset(f.indent_first),
            6.0,
            l.pick("Первая строка", "First line"),
        ),
        (
            right - offset(f.indent_end),
            32.0,
            l.pick("Отступ справа", "Right indent"),
        ),
    ]
    .into_iter()
    .chain(stops.iter().map(|stop| {
        (
            start + offset(Some(stop.at)),
            19.0,
            l.pick(
                "Табуляция. Правая кнопка — вид и заполнитель",
                "Tab stop. Right-click to set its kind and leader",
            ),
        )
    }))
    .enumerate()
    {
        if i < 2 && !has_margins {
            continue;
        }
        let at = pos2(x, top + y);
        let hit = Rect::from_center_size(at, vec2(16.0, 12.0));
        let stop = i.checked_sub(5).map(|index| stops[index]);
        let sense = Sense::click_and_drag();
        let r = ui
            .interact(hit, ui.scope_id().with(("handle", i)), sense)
            .on_hover_cursor(egui::CursorIcon::ResizeHorizontal)
            .on_hover_text(label);
        let color = if r.hovered() || r.dragged() {
            visual.strong_text_color()
        } else if i < 2 {
            ink
        } else {
            visual.selection.stroke.color
        };
        match stop {
            Some(stop) => {
                crate::tabs::marker(&painter, at, stop.kind, color);
                r.context_menu(|ui| {
                    result = stop_menu(ui, stop, l).or(result.take());
                });
            }
            None if i >= 2 => {
                let d = if i == 3 { 5. } else { -5. };
                painter.add(egui::Shape::convex_polygon(
                    vec![at + vec2(-6., -d), at + vec2(6., -d), at + vec2(0., d)],
                    color,
                    egui::Stroke::NONE,
                ));
            }
            None => {
                painter.rect_filled(hit.shrink2(vec2(3., 1.)), 2., color);
            }
        }
        if let Some((from, p, released)) = drag.filter(|(from, _, _)| hit.contains(*from)) {
            drag = None;
            let anchor = match i {
                0 => start,
                1 => end,
                _ => x,
            };
            let x = (anchor + (p.x - from.x)).clamp(left, left + sheet.width);
            ui.painter()
                .vline(x, rect.top()..=ui.clip_rect().bottom(), (1.0, color));
            if released {
                let mut page = page;
                result = Some(match i {
                    0 => {
                        page.margin_left = point(x - left).max(0) as u32;
                        E::Paper(page)
                    }
                    1 => {
                        page.margin_right = point(left + sheet.width - x).max(0) as u32;
                        E::Paper(page)
                    }
                    2 => E::Left(point(x - start)),
                    3 => E::First(point(x - indent)),
                    4 => E::Right(point(right - x)),
                    _ => E::MoveTab(stops[i - 5].at, point(x - start).max(0)),
                });
            }
        }
    }
    result
}

/// Вид, заполнитель и удаление позиции.
fn stop_menu(ui: &mut Ui, stop: TabStop, l: Language) -> Option<E> {
    let mut result = None;
    for kind in TabKind::CHOICES {
        let title = kind.title();
        if ui.radio(stop.kind == kind, title.get(l)).clicked() {
            result = Some(E::SetTab(TabStop { kind, ..stop }));
        }
    }
    ui.separator();
    for leader in TabLeader::ALL {
        let title = leader.title();
        if ui.radio(stop.leader == leader, title.get(l)).clicked() {
            result = Some(E::SetTab(TabStop { leader, ..stop }));
        }
    }
    ui.separator();
    if ui.button(l.pick("Удалить", "Delete")).clicked() {
        result = Some(E::MoveTab(stop.at, 0));
    }
    if result.is_some() {
        ui.close();
    }
    result
}

pub fn vertical(
    ui: &mut Ui,
    session: &WriterSession,
    paper: crate::paper::Paper,
    corner: egui::Pos2,
    scale: f32,
    l: Language,
) -> Option<E> {
    let sheet = paper.sheet;
    let rect = Rect::from_min_size(corner - vec2(17.0, 0.0), vec2(16.0, sheet.height));
    let painter = ui.painter().with_clip_rect(rect.intersect(ui.clip_rect()));
    let ink = ui.visuals().text_color();
    painter.rect_filled(rect, 0.0, ui.visuals().panel_fill);
    let step = 72.0 / 2.54 * scale;
    for i in 0..=(sheet.body_height() / step).clamp(0.0, 60.0) as usize {
        let y = corner.y + sheet.top + i as f32 * step;
        painter.hline(rect.right() - 3.0..=rect.right(), y, (1.0, ink));
        if step > 14.0 {
            painter.text(
                pos2(rect.center().x - 1.0, y),
                Align2::CENTER_CENTER,
                i.to_string(),
                ro_view_kit::control_font(ui, 9.0),
                ink,
            );
        }
    }
    let page = session.selection().head.paragraph;
    let page = session.model().section_at(page).page;
    if session.model().open_band().is_some() || !paper.is_of(page, scale) {
        return None;
    }
    let mut result = None;
    let mut drag = ro_view_kit::ruler_drag(ui).filter(|(a, b, _)| (a.y - b.y).abs() >= 2.);
    for (top, y, label) in [
        (
            true,
            corner.y + sheet.top,
            l.pick("Верхнее поле", "Top margin"),
        ),
        (
            false,
            rect.bottom() - sheet.bottom,
            l.pick("Нижнее поле", "Bottom margin"),
        ),
    ] {
        let hit = Rect::from_center_size(pos2(rect.center().x, y), vec2(16.0, 16.0));
        let _r = ui
            .interact(
                hit,
                ui.scope_id().with(("vertical-margin", top)),
                Sense::drag(),
            )
            .on_hover_cursor(egui::CursorIcon::ResizeVertical)
            .on_hover_text(label);
        painter.hline(rect.x_range(), y, (2.0, ink));
        if let Some((from, p, released)) = drag.filter(|(from, _, _)| hit.contains(*from)) {
            drag = None;
            let y = y + (p.y - from.y);
            ui.painter()
                .hline(rect.left()..=ui.clip_rect().right(), y, (1.0, ink));
            if released {
                let mut page = page;
                let n = if top {
                    y - rect.top()
                } else {
                    rect.bottom() - y
                };
                let value = (n.max(0.0) * 20.0 / scale).round() as u32;
                if top {
                    page.margin_top = value;
                } else {
                    page.margin_bottom = value;
                }
                result = Some(E::Paper(page));
            }
        }
    }
    result
}
