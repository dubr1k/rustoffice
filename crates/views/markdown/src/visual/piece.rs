//! Таблица, рисунок или формула вместо своих строк исходника.

use egui::{CursorIcon, Pos2, Rect, Sense, Stroke, Ui, UiBuilder, vec2};
use ro_view_kit::Kit;

use super::Piece;
use crate::editor::{Editor, Metrics};
use crate::figure::Figures;
use crate::tree::{Pressed, Tree};

/// Блок, нарисованный целиком.
pub(crate) struct Drawn {
    pub height: f32,
    /// Место в исходнике, которое открыли щелчком.
    pub picked: Option<usize>,
    pub link: Option<String>,
    pub cell: Option<crate::table::Cell>,
}

impl Editor {
    /// Рисует таблицу, рисунок или формулу. Щелчок открывает их исходник.
    #[expect(clippy::too_many_arguments, reason = "место блока и средства показа")]
    pub fn paint_piece(
        &self,
        ui: &mut Ui,
        kit: &mut Kit,
        figures: &mut Figures,
        piece: &Piece,
        (first, last): (usize, usize),
        at: Pos2,
        metrics: Metrics,
        editable: bool,
    ) -> Drawn {
        let left = piece.inset * metrics.zoom;
        let space = vec2((metrics.width - left).max(40.0), f32::INFINITY);
        let place = Rect::from_min_size(at + vec2(left, 0.0), space);
        let builder = UiBuilder::new().max_rect(place).id_salt(("piece", first));
        let mut child = ui.new_child(builder);
        child.spacing_mut().interact_size.y = 0.0;
        let mut tree = Tree {
            kit,
            figures,
            zoom: metrics.zoom,
            editable: editable && matches!(piece.block.kind, ro_markdown::BlockKind::Table(_)),
            pressed: Pressed::default(),
            links: Vec::new(),
        };
        tree.block(&mut child, &piece.block);
        let link = tree.pressed.link.take();
        let height = child.min_rect().height() + 4.0 * metrics.zoom;
        let area = Rect::from_min_size(at, vec2(metrics.width, height));
        if tree.editable {
            return Drawn {
                height,
                picked: None,
                link,
                cell: tree.pressed.cell,
            };
        }
        let cover = ui.interact(area, ui.scope_id().with(("cover", first)), Sense::click());
        let hint = kit.language.pick(
            "Нажмите, чтобы править исходник",
            "Click to edit the source",
        );
        cover.widget_info(|| egui::WidgetInfo::labeled(egui::accesskit::Role::Button, true, hint));
        let picked = cover.clicked().then(|| {
            // Строки таблицы идут в том же порядке, что и в исходнике. С
            // клавиатуры открывается первая.
            let y = cover
                .interact_pointer_pos()
                .map_or(area.top(), |point| point.y);
            let part = ((y - area.top()) / height.max(1.0)).clamp(0.0, 0.999);
            let line = first + (part * (last - first + 1) as f32) as usize;
            self.lines.range(line.min(last)).start
        });
        if cover.has_focus() {
            let ring = Stroke::new(2.0, kit.colors.focus);
            ui.painter()
                .rect_stroke(area, 2.0, ring, egui::StrokeKind::Outside);
        }
        cover.on_hover_cursor(CursorIcon::Text);
        Drawn {
            height,
            picked,
            link,
            cell: None,
        }
    }
}
