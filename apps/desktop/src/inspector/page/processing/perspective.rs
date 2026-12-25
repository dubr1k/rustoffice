//! Четыре угла на исходном листе, в процентах ширины и высоты.
//! После нажатия за указателем следует один угол, даже если он прошёл мимо другого.
use egui::{Color32, DragValue, Pos2, Rect, Stroke, Ui, vec2};
use ro_export::PdfProcess;
use ro_i18n::Language;

const FULL: [f32; 8] = [0., 0., 100., 0., 100., 100., 0., 100.];

pub(super) struct Corners {
    xy: [f32; 8],
    moving: Option<usize>,
}

impl Default for Corners {
    fn default() -> Self {
        Self {
            xy: FULL,
            moving: None,
        }
    }
}

impl Corners {
    pub(super) fn changed(&self) -> bool {
        self.xy != FULL
    }

    fn points(&self, paper: Rect) -> [Pos2; 4] {
        std::array::from_fn(|i| {
            paper.min
                + vec2(
                    paper.width() * self.xy[i * 2],
                    paper.height() * self.xy[i * 2 + 1],
                ) / 100.
        })
    }

    pub(super) fn show(
        &mut self,
        ui: &Ui,
        paper: Rect,
        press: Option<Pos2>,
        end: Option<Pos2>,
        down: bool,
    ) {
        if let (Some(anchor), Some(cursor)) = (press, end) {
            let at = self.points(paper);
            let nearest = self.moving.get_or_insert_with(|| {
                let distance = |i: usize| (at[i] - anchor).length_sq();
                (0..4)
                    .min_by(|a, b| distance(*a).total_cmp(&distance(*b)))
                    .unwrap_or(0)
            });
            let delta = paper.clamp(cursor) - paper.min;
            self.xy[*nearest * 2] = (delta.x / paper.width() * 100.).clamp(0., 100.);
            self.xy[*nearest * 2 + 1] = (delta.y / paper.height() * 100.).clamp(0., 100.);
        }
        if !down || press.is_none() {
            self.moving = None;
        }
        let pen = ui.painter();
        let color = if PdfProcess::Perspective(self.xy).validate().is_ok() {
            ui.visuals().selection.stroke.color
        } else {
            ui.visuals().error_fg_color
        };
        let points = self.points(paper);
        for (i, &point) in points.iter().enumerate() {
            let edge = [point, points[(i + 1) % 4]];
            pen.line_segment(edge, Stroke::new(4., Color32::BLACK));
            pen.line_segment(edge, Stroke::new(2., color));
        }
        for point in points {
            pen.circle_filled(point, 5., color);
            pen.circle_stroke(point, 5., Stroke::new(1.5, Color32::WHITE));
        }
    }

    pub(super) fn edit(&mut self, ui: &mut Ui, l: Language) -> PdfProcess {
        ui.weak(l.pick(
            "Перетащите углы к краям бумаги. В копии область внутри рамки займёт весь лист. Одна рамка для всех выбранных страниц.",
            "Drag the corners to the paper edges. The framed area will fill the page in the copy. The same frame applies to all selected pages.",
        ));
        ui.collapsing(
            l.pick("Координаты углов", "Corner positions"),
            |ui| {
                let corners = [
                    l.pick("Слева сверху", "Top left"),
                    l.pick("Справа сверху", "Top right"),
                    l.pick("Справа снизу", "Bottom right"),
                    l.pick("Слева снизу", "Bottom left"),
                ];
                for (name, pair) in corners.into_iter().zip(self.xy.as_chunks_mut::<2>().0) {
                    ui.label(name);
                    ui.horizontal_wrapped(|ui| {
                        for (axis, value) in ["X", "Y"].into_iter().zip(pair) {
                            let label = ui.label(axis);
                            ui.add(
                                DragValue::new(value)
                                    .speed(0.1)
                                    .range(0.0..=100.0)
                                    .suffix("%"),
                            )
                            .labelled_by(label.id)
                            .on_hover_text(name);
                        }
                    });
                }
            },
        );
        if self.changed()
            && ui
                .button(l.pick("Сбросить углы", "Reset corners"))
                .clicked()
        {
            *self = Self::default();
        }
        let action = PdfProcess::Perspective(self.xy);
        if action.validate().is_err() {
            ui.colored_label(
                ui.visuals().error_fg_color,
                l.pick(
                    "Проверьте порядок и положение углов. Стороны не должны пересекаться.",
                    "Check the order and position of the corners. The edges must not cross.",
                ),
            );
        }
        action
    }
}
