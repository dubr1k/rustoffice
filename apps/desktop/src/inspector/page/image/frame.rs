//! Схема пропорций выбранного растра без декодирования в потоке окна.
//! Рамка и поля используют одни целые проценты, как и операция обрезки.

use egui::{
    Align2, Color32, CursorIcon, Event, FontId, Key, Modifiers, PointerButton, Pos2, Rect, Sense,
    Stroke, StrokeKind, Ui, pos2, vec2,
};

#[derive(Clone, Copy, Default)]
pub(super) struct Draft {
    pub sides: [u8; 4],
    drag: Option<Drag>,
}

#[derive(Clone, Copy)]
struct Drag {
    mode: Mode,
    start: [i16; 2],
    before: [u8; 4],
}

#[derive(Clone, Copy)]
enum Mode {
    Draw,
    Move,
    Resize(i8, i8),
}

impl Draft {
    fn frame(&self, image: Rect) -> Rect {
        let [left, top, right, bottom] = self.sides.map(|v| f32::from(v) / 100.);
        Rect::from_min_max(
            image.min + image.size() * vec2(left, top),
            image.max - image.size() * vec2(right, bottom),
        )
    }

    fn mode(&self, image: Rect, at: Pos2) -> Mode {
        let crop = self.frame(image);
        if self.sides == [0; 4] {
            // До первого выделения за середину стороны можно потянуть сразу.
            // От любого угла по-прежнему начинается новая рамка.
            for (handle, x, y) in edges(image) {
                if handle.distance(at) <= 5. {
                    return Mode::Resize(x, y);
                }
            }
            return Mode::Draw;
        }
        if !crop.expand(5.).contains(at) {
            return Mode::Draw;
        }
        let side = |p: f32, a: f32, b: f32| {
            let distance = 5.0_f32.min((b - a) * 0.25);
            if p <= a + distance {
                -1
            } else if p >= b - distance {
                1
            } else {
                0
            }
        };
        let x = side(at.x, crop.left(), crop.right());
        let y = side(at.y, crop.top(), crop.bottom());
        if (x, y) == (0, 0) {
            Mode::Move
        } else {
            Mode::Resize(x, y)
        }
    }

    pub fn show(
        &mut self,
        ui: &mut Ui,
        rect: ro_pdf::Rect,
        preview: impl FnOnce(&mut Ui, Rect),
    ) -> Option<Rect> {
        let scale = (ui.available_width().min(252.) / rect.width).min(146. / rect.height);
        let size = vec2(rect.width, rect.height) * scale;
        if !size.is_finite() || size.min_elem() < 12. || scale <= 0. {
            self.drag = None;
            return None;
        }
        let (image, response) = ui.allocate_exact_size(size, Sense::click_and_drag());
        // Даже если весь жест пришёл за один кадр, учитываем именно точки
        // нажатия и отпускания, без последующего движения указателя.
        let (press, end, down) = ui.input(|input| {
            let mut start = None;
            let mut end = None;
            for event in &input.events {
                if let Event::PointerButton {
                    pos,
                    button: PointerButton::Primary,
                    pressed,
                    ..
                } = event
                {
                    if *pressed {
                        start = Some(*pos);
                        end = None;
                    } else {
                        end = Some(*pos);
                    }
                }
            }
            let down = input.pointer.primary_down();
            (
                start,
                if down {
                    input.pointer.interact_pos()
                } else {
                    end
                },
                down,
            )
        });
        let percent = |pos: Pos2| {
            let ratio = (image.clamp(pos) - image.min) / image.size();
            [
                (ratio.x * 100.).round() as i16,
                (ratio.y * 100.).round() as i16,
            ]
        };
        if let Some(at) = press {
            self.drag = None;
            if response.enabled()
                && response.interact_rect.contains(at)
                && ui.ctx().layer_id_at(at) == Some(ui.layer_id())
            {
                response.request_focus();
                self.drag = Some(Drag {
                    mode: self.mode(image, at),
                    start: percent(at),
                    before: self.sides,
                });
            }
        }
        if let Some(drag) = self.drag {
            if ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape)) {
                self.sides = drag.before;
                self.drag = None;
            } else if let Some(end) = end {
                self.sides = drag.margins(percent(end));
            }
        }
        if !down {
            self.drag = None;
        }
        let mode = self
            .drag
            .map(|drag| drag.mode)
            .or_else(|| response.hover_pos().map(|pos| self.mode(image, pos)));
        if let Some(mode) = mode {
            ui.ctx().set_cursor_icon(mode.cursor());
        }
        ui.painter_at(image)
            .rect_filled(image, 0., Color32::from_rgb(223, 232, 241));
        preview(ui, image);
        paint(ui, image, self.frame(image), self.sides);
        Some(image)
    }
}

impl Drag {
    fn margins(self, end: [i16; 2]) -> [u8; 4] {
        let [x, y] = self.start;
        let [u, v] = end;
        let [left, top, right, bottom] = self.before.map(i16::from);
        let resize = |a: i16, b: i16, side: i8, delta: i16| match side {
            -1 => ((a + delta).clamp(0, 99 - b), b),
            1 => (a, (b - delta).clamp(0, 99 - a)),
            _ => (a, b),
        };
        let sides = match self.mode {
            Mode::Draw if x == u || y == v => return self.before,
            Mode::Draw => [x.min(u), y.min(v), 100 - x.max(u), 100 - y.max(v)],
            Mode::Move => {
                let dx = (u - x).clamp(-left, right);
                let dy = (v - y).clamp(-top, bottom);
                [left + dx, top + dy, right - dx, bottom - dy]
            }
            Mode::Resize(sx, sy) => {
                let (left, right) = resize(left, right, sx, u - x);
                let (top, bottom) = resize(top, bottom, sy, v - y);
                [left, top, right, bottom]
            }
        };
        sides.map(|n| n as u8)
    }
}

impl Mode {
    fn cursor(self) -> CursorIcon {
        match self {
            Self::Draw => CursorIcon::Crosshair,
            Self::Move => CursorIcon::Move,
            Self::Resize(0, _) => CursorIcon::ResizeVertical,
            Self::Resize(_, 0) => CursorIcon::ResizeHorizontal,
            Self::Resize(x, y) if x == y => CursorIcon::ResizeNwSe,
            Self::Resize(..) => CursorIcon::ResizeNeSw,
        }
    }
}

fn edges(crop: Rect) -> [(Pos2, i8, i8); 4] {
    [
        (crop.left_center(), -1, 0),
        (crop.right_center(), 1, 0),
        (crop.center_top(), 0, -1),
        (crop.center_bottom(), 0, 1),
    ]
}

fn paint(ui: &Ui, image: Rect, crop: Rect, sides: [u8; 4]) {
    let painter = ui.painter_at(image);
    for shade in [
        Rect::from_min_max(image.min, pos2(image.right(), crop.top())),
        Rect::from_min_max(pos2(image.left(), crop.bottom()), image.max),
        Rect::from_min_max(pos2(image.left(), crop.top()), crop.left_bottom()),
        Rect::from_min_max(crop.right_top(), pos2(image.right(), crop.bottom())),
    ] {
        if shade.is_positive() {
            painter.rect_filled(shade, 0., Color32::from_black_alpha(135));
        }
    }
    let grid = Stroke::new(1., Color32::from_black_alpha(65));
    for at in [1. / 3., 2. / 3.] {
        painter.vline(crop.left() + crop.width() * at, crop.y_range(), grid);
        painter.hline(crop.x_range(), crop.top() + crop.height() * at, grid);
    }
    let ink = Color32::from_rgb(25, 82, 153);
    painter.rect_stroke(crop, 0., Stroke::new(2., ink), StrokeKind::Inside);
    if crop.width() >= 104. && crop.height() >= 32. {
        let [left, top, right, bottom] = sides;
        let (w, h) = (100 - left - right, 100 - top - bottom);
        painter.text(
            crop.center(),
            Align2::CENTER_CENTER,
            format!("{w}% × {h}%"),
            FontId::proportional(13.),
            ink,
        );
    }
    if crop.size().min_elem() > 12. {
        let handle = |pos| painter.circle(pos, 3., Color32::WHITE, Stroke::new(1.5, ink));
        for (pos, _, _) in edges(crop) {
            handle(pos);
        }
        if crop != image {
            for pos in [
                crop.left_top(),
                crop.right_top(),
                crop.left_bottom(),
                crop.right_bottom(),
            ] {
                handle(pos);
            }
        }
    }
}
