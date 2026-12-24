//! Значки из комплекта приложения. Идентификатор берём из каталога, не из пути запуска.
use egui::{Color32, Id, Image, Pos2, Rect, Ui, Vec2};

macro_rules! icons {
    ($($id:literal),+ $(,)?) => {
        &[$(($id, include_bytes!(concat!("../../assets/agents/", $id, ".png")) as &[u8])),+]
    };
}

const ICONS: &[(&str, &[u8])] = icons![
    "codex",
    "claude",
    "pi",
    "pi-bolt",
    "omp",
    "hermes",
    "openclaw",
    "opencode",
    "mimo",
    "agy",
    "dsh",
    "gemini",
    "copilot",
    "cursor-agent",
    "qwen",
    "kimi",
    "amp",
    "goose",
    "aider",
    "vibe",
    "kilo",
];

/// У части исходных значков уже есть поля внутри прозрачного PNG.
fn tile_inset(id: &str) -> Option<f32> {
    match id {
        "pi-bolt" | "agy" | "goose" | "kilo" => Some(0.),
        "openclaw" | "qwen" => Some(3.),
        "pi" | "copilot" | "vibe" => Some(4.),
        _ => None,
    }
}

pub(super) fn paint(ui: &Ui, id: &str, center: Pos2) {
    let rect = Rect::from_center_size(center, Vec2::splat(28.));
    if !ui.is_rect_visible(rect) {
        return;
    }
    let Some((_, png)) = ICONS.iter().find(|(name, _)| *name == id) else {
        return;
    };
    let key = Id::unique(("agent-icon", id));
    let Some(texture) = crate::brand::texture(ui, key, id, png) else {
        return;
    };
    let inset = tile_inset(id);
    if inset.is_some() {
        ui.painter().rect_filled(rect, 6., Color32::WHITE);
    }
    let target = rect.shrink(inset.unwrap_or_default());
    let radius = if target == rect { 6 } else { 0 };
    Image::new((texture.id(), target.size()))
        .corner_radius(radius)
        .paint_at(ui, target);
    // В светлой теме белые плитки сливаются с фоном меню.
    if !ui.visuals().dark_mode {
        ui.painter().rect_stroke(
            rect,
            6.,
            (1., Color32::from_black_alpha(42)),
            egui::StrokeKind::Inside,
        );
    }
}

#[test]
fn bundled_agent_icons_are_distinct_square_pngs() {
    for (index, &(id, bytes)) in ICONS.iter().enumerate() {
        let png = eframe::icon_data::from_png_bytes(bytes).expect(id);
        assert_eq!((png.width, png.height), (96, 96), "{id}");
        let pixels = png.rgba.as_chunks::<4>().0;
        assert!(pixels.iter().any(|p| p[3] > 0), "{id}");
        // У значков со своим квадратным фоном непрозрачны все четыре угла
        // внутри скругления. Остальным нужна подложка в обоих состояниях списка.
        let has_background = [8, 87]
            .into_iter()
            .all(|y| [8, 87].into_iter().all(|x| pixels[y * 96 + x][3] == 255));
        assert!(has_background || tile_inset(id).is_some(), "{id}");
        assert!(
            ICONS[..index]
                .iter()
                .all(|&(other, data)| id != other && data != bytes),
            "{id}"
        );
    }
}
