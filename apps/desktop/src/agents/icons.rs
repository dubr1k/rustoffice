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
    "omp",
    "hermes",
    "openclaw",
    "opencode",
    "mimo",
    "pi-bolt",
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
    // У одноцветных знаков прозрачный фон. Сохраняем контраст и при выделении строки.
    let (target, radius) = if matches!(id, "pi" | "copilot" | "vibe" | "qwen" | "goose" | "kilo") {
        ui.painter().rect_filled(rect, 6., Color32::WHITE);
        match id {
            "goose" | "kilo" => (rect, 6),
            "qwen" => (rect.shrink(3.), 0),
            _ => (rect.shrink(4.), 0),
        }
    } else {
        (rect, 6)
    };
    Image::new((texture.id(), target.size()))
        .corner_radius(radius)
        .paint_at(ui, target);
}

#[test]
fn bundled_agent_icons_are_distinct_square_pngs() {
    for (index, &(id, bytes)) in ICONS.iter().enumerate() {
        let png = eframe::icon_data::from_png_bytes(bytes).expect(id);
        assert_eq!((png.width, png.height), (96, 96), "{id}");
        assert!(png.rgba.as_chunks::<4>().0.iter().any(|p| p[3] > 0), "{id}");
        assert!(
            ICONS[..index]
                .iter()
                .all(|&(other, data)| id != other && data != bytes),
            "{id}"
        );
    }
}
