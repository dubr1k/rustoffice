//! Рисунки, диаграммы и фигуры в сетке: показ, выбор, перенос и размер указателем.

use egui::{Color32, Context, Pos2, Rect, Stroke, StrokeKind, Vec2, pos2, vec2};
use ro_calc::SheetId;
use ro_sheets::{
    ChartAnchor, ChartEdit, ChartId, ChartObject, Corner, EditError, FigureEdit, FigureId,
    PictureEdit, PictureId, SheetFigure, SheetPicture, SheetsSession, SlicerEdit, SlicerId,
    Workbook, shapes::Fill,
};
use ro_view_kit::{Kit, Picture, paint_picture};

use crate::objects::stacked;
use crate::view::{SheetsView, commit};

/// Сторона маркера размера.
const GRIP: f32 = 8.0;
/// Меньше этого рисунок указателем не сжать.
const SMALLEST: f32 = 8.0;

/// Объект поверх ячеек.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ObjectId {
    Picture(PictureId),
    Chart(ChartId),
    Figure(FigureId),
    Slicer(SlicerId),
}

impl ObjectId {
    fn anchor(self, book: &Workbook) -> Option<ChartAnchor> {
        match self {
            Self::Picture(id) => book.picture(id).map(|(_, own)| own.anchor),
            Self::Chart(id) => book.chart_place(id).map(|(_, own)| own.anchor),
            Self::Figure(id) => book.figure(id).map(|(_, own)| own.anchor),
            Self::Slicer(id) => book.slicer(id).map(|(_, own)| own.anchor),
        }
    }

    /// Меньше этого указателем не сжать. `None` — стороны держат пропорции.
    fn least(self) -> Option<f32> {
        match self {
            Self::Picture(_) => None,
            Self::Chart(_) | Self::Slicer(_) => Some(SMALLEST * 4.0),
            // Горизонтальная линия почти не имеет высоты.
            Self::Figure(_) => Some(1.0),
        }
    }

    pub(crate) fn is_in(self, book: &Workbook) -> bool {
        self.anchor(book).is_some()
    }
}

/// За что взяли объект.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Grip {
    Body,
    /// Угол: правый ли он и нижний ли.
    Corner(bool, bool),
}

fn corners(rect: Rect) -> [(Pos2, Grip); 4] {
    [
        (rect.left_top(), Grip::Corner(false, false)),
        (rect.right_top(), Grip::Corner(true, false)),
        (rect.left_bottom(), Grip::Corner(false, true)),
        (rect.right_bottom(), Grip::Corner(true, true)),
    ]
}

/// Рамка, которую тянут. Противоположный угол стоит. Рисунок сохраняет
/// пропорции, у диаграммы и фигуры стороны меняются отдельно, но не меньше
/// `least`.
fn pulled(rect: Rect, (grip, least): (Grip, Option<f32>), by: Vec2) -> Rect {
    let Grip::Corner(is_right, is_bottom) = grip else {
        return rect.translate(by);
    };
    let width = rect.width() + if is_right { by.x } else { -by.x };
    let height = rect.height() + if is_bottom { by.y } else { -by.y };
    let size = match least {
        Some(least) => vec2(width.max(least), height.max(least)),
        None if !rect.is_positive() => return rect,
        None => {
            let scale = ro_view_kit::corner_scale(
                (rect.width().into(), rect.height().into()),
                (
                    (width - rect.width()).into(),
                    (height - rect.height()).into(),
                ),
                SMALLEST.into(),
            );
            rect.size() * scale as f32
        }
    };
    let left = if is_right {
        rect.left()
    } else {
        rect.right() - size.x
    };
    let top = if is_bottom {
        rect.top()
    } else {
        rect.bottom() - size.y
    };
    Rect::from_min_size(pos2(left, top), size)
}

impl SheetsView {
    /// Место объекта от угла сетки вместе с начатым перетаскиванием.
    pub(crate) fn object_rect(&self, id: ObjectId, anchor: &ChartAnchor, scale: f32) -> Rect {
        let rect = self.anchor_rect(anchor, scale);
        match self.drag {
            crate::pointer::Drag::Object(own, grip, by) if own == id => {
                pulled(rect, (grip, id.least()), by)
            }
            _ => rect,
        }
    }

    fn picture_rect(&self, own: &SheetPicture, scale: f32) -> Rect {
        self.object_rect(ObjectId::Picture(own.id), &own.anchor, scale)
    }

    pub(crate) fn chart_rect(&self, own: &ChartObject, scale: f32) -> Rect {
        self.object_rect(ObjectId::Chart(own.id), &own.anchor, scale)
    }

    pub(crate) fn figure_rect(&self, own: &SheetFigure, scale: f32) -> Rect {
        self.object_rect(ObjectId::Figure(own.id), &own.anchor, scale)
    }

    /// Начинает распаковку рисунков, которые видны на листе.
    pub(crate) fn load_pictures<'a>(
        &mut self,
        ctx: &Context,
        (book, sheet): (&Workbook, SheetId),
        size: Vec2,
        scale: f32,
        resource: &dyn Fn(&str) -> Option<&'a [u8]>,
    ) {
        self.textures.clear();
        let view = Rect::from_min_size(Pos2::ZERO, size);
        for own in book.pictures(sheet) {
            if !self.picture_rect(own, scale).intersects(view) {
                continue;
            }
            let picture = match &own.data {
                Some(data) => self.pictures.get(ctx, &own.resource, || Some(&data.0)),
                None => self
                    .pictures
                    .get(ctx, &own.resource, || resource(&own.resource)),
            };
            self.textures.insert(own.id, picture);
        }
        self.figures.images.clear();
        for own in book.figures(sheet) {
            if !self.figure_rect(own, scale).intersects(view) {
                continue;
            }
            for figure in own.art.figures() {
                let Fill::Picture { resource: name, .. } = &figure.look.fill else {
                    continue;
                };
                let image = self.pictures.pixels(ctx, name, || resource(name));
                let images = &mut self.figures.images;
                images.extend(image.map(|image| (name.clone(), image)));
            }
        }
    }

    /// Объект под указателем. `point` считается от угла сетки.
    pub(crate) fn object_at(
        &self,
        session: &SheetsSession,
        point: Pos2,
    ) -> Option<(ObjectId, Grip)> {
        let scale = self.scale()?;
        let (book, sheet) = (session.model(), session.selection().sheet);
        // Маркеры выбранного объекта важнее того, что лежит сверху.
        let is_here = |id: ObjectId| match id {
            ObjectId::Picture(id) => book.pictures(sheet).iter().any(|own| own.id == id),
            ObjectId::Chart(id) => book.charts_on(sheet).iter().any(|own| own.id == id),
            ObjectId::Figure(id) => book.figures(sheet).iter().any(|own| own.id == id),
            ObjectId::Slicer(id) => book.slicers_on(sheet).iter().any(|own| own.id == id),
        };
        if let Some(id) = self.picked.filter(|id| is_here(*id))
            && let Some(anchor) = id.anchor(book)
        {
            let place = corners(self.object_rect(id, &anchor, scale)).into_iter();
            let mut near = place.filter(|(corner, _)| {
                Rect::from_center_size(*corner, Vec2::splat(GRIP * 1.5)).contains(point)
            });
            if let Some((_, grip)) = near.next() {
                return Some((id, grip));
            }
        }
        let mut all = stacked(book.layout(sheet)?).into_iter().rev();
        let found = all.find(|id| {
            let anchor = id.anchor(book);
            let rect = anchor.map(|anchor| self.object_rect(*id, &anchor, scale));
            // В тонкую линию иначе не попасть.
            let spare = if matches!(id, ObjectId::Figure(_)) {
                3.0
            } else {
                0.0
            };
            rect.is_some_and(|rect| rect.expand(spare).contains(point))
        });
        Some((found?, Grip::Body))
    }

    /// Записывает новое место, когда объект отпустили.
    pub(crate) fn drop_object(
        &self,
        session: &mut SheetsSession,
        (id, grip, by): (ObjectId, Grip, Vec2),
        scale: f32,
    ) -> Result<(), EditError> {
        let (Some(anchor), true) = (id.anchor(session.model()), by != Vec2::ZERO) else {
            return Ok(());
        };
        let rect = pulled(self.anchor_rect(&anchor, scale), (grip, id.least()), by);
        let corner = |point: Pos2| {
            let (column, x) = self.columns.corner(f64::from(point.x));
            let (row, y) = self.rows.corner(f64::from(point.y));
            Corner {
                cell: ro_calc::Cell::new(row, column),
                x: x / f64::from(scale),
                y: y / f64::from(scale),
            }
        };
        let place = match (anchor, grip) {
            (ChartAnchor::Cells { .. }, _) => ChartAnchor::Cells {
                from: corner(rect.min),
                to: corner(rect.max),
            },
            (ChartAnchor::Sized { width, height, .. }, Grip::Body) => ChartAnchor::Sized {
                from: corner(rect.min),
                width,
                height,
            },
            (ChartAnchor::Sized { .. }, Grip::Corner(..)) => ChartAnchor::Sized {
                from: corner(rect.min),
                width: f64::from(rect.width() / scale),
                height: f64::from(rect.height() / scale),
            },
        };
        let book = session.model();
        let edit = match id {
            ObjectId::Picture(id) => book.edit_picture(id, &PictureEdit::Place(place)),
            ObjectId::Chart(id) => book.edit_chart(id, &ChartEdit::Place(place)),
            ObjectId::Figure(id) => book.edit_figure(id, &FigureEdit::Place(place)),
            ObjectId::Slicer(id) => book.edit_slicer(id, &SlicerEdit::Place(place)),
        };
        commit(session, edit)
    }

    pub(crate) fn remove_object(
        &mut self,
        session: &mut SheetsSession,
        id: ObjectId,
    ) -> Result<(), EditError> {
        self.picked = None;
        let book = session.model();
        let edit = match id {
            ObjectId::Picture(id) => book.edit_picture(id, &PictureEdit::Remove),
            ObjectId::Chart(id) => book.edit_chart(id, &ChartEdit::Remove),
            ObjectId::Figure(id) => book.edit_figure(id, &FigureEdit::Remove),
            ObjectId::Slicer(id) => book.edit_slicer(id, &SlicerEdit::Remove),
        };
        commit(session, edit)
    }

    /// Диаграмма, выбранная в сетке.
    pub fn picked_chart(&self) -> Option<ChartId> {
        match self.picked {
            Some(ObjectId::Chart(id)) => Some(id),
            _ => None,
        }
    }

    /// Фигура, выбранная в сетке.
    pub fn picked_figure(&self) -> Option<FigureId> {
        match self.picked {
            Some(ObjectId::Figure(id)) => Some(id),
            _ => None,
        }
    }

    /// Срез, выбранный в сетке.
    pub fn picked_slicer(&self) -> Option<SlicerId> {
        match self.picked {
            Some(ObjectId::Slicer(id)) => Some(id),
            _ => None,
        }
    }

    pub(crate) fn paint_grips(
        &self,
        painter: &egui::Painter,
        (id, rect): (ObjectId, Rect),
        kit: &Kit,
    ) {
        if self.picked != Some(id) {
            return;
        }
        let line = Stroke::new(1.5, kit.colors.focus);
        painter.rect_stroke(rect, 0.0, line, StrokeKind::Outside);
        for (corner, _) in corners(rect) {
            let grip = Rect::from_center_size(corner, Vec2::splat(GRIP));
            painter.rect(grip, 1.0, Color32::WHITE, line, StrokeKind::Inside);
        }
    }

    pub(crate) fn paint_picture(
        &self,
        painter: &egui::Painter,
        own: &SheetPicture,
        (origin, scale): (Vec2, f32),
        kit: &Kit,
    ) {
        let rect = self.picture_rect(own, scale).translate(origin);
        if !rect.expand(GRIP).intersects(painter.clip_rect()) {
            return;
        }
        match self.textures.get(&own.id) {
            Some(Picture::Ready(texture)) => {
                // Рамка на боку записана до поворота.
                let place = match own.is_sideways() {
                    true => {
                        Rect::from_center_size(rect.center(), vec2(rect.height(), rect.width()))
                    }
                    false => rect,
                };
                let [left, top, right, bottom] = own.crop.map(|side| side as f32 / 100_000.0);
                let part = Rect::from_min_max(pos2(left, top), pos2(1.0 - right, 1.0 - bottom));
                let angle = (own.rotation as f32 / 60_000.0).to_radians();
                paint_picture(painter, texture, (place, part), angle, own.flips, 1.0);
            }
            Some(Picture::Loading) => {
                painter.rect_filled(rect, 0.0, kit.colors.hover);
            }
            _ => missing(painter, rect, own, kit),
        }
        self.paint_grips(painter, (ObjectId::Picture(own.id), rect), kit);
    }
}

/// Рисунок, который файл хранит, а окно показать не может.
fn missing(painter: &egui::Painter, rect: Rect, own: &SheetPicture, kit: &Kit) {
    painter.rect_filled(rect, 0.0, kit.colors.panel);
    let line = Stroke::new(1.0, kit.colors.border);
    painter.rect_stroke(rect, 0.0, line, StrokeKind::Inside);
    let hint = kit.language.pick(
        "Этот формат рисунка не показывается. Файл его сохраняет.",
        "This picture format is not displayed. The file keeps it.",
    );
    let text = format!("{}\n{hint}", own.name);
    let font = egui::FontId::proportional(12.0);
    let width = (rect.width() - 8.0).max(1.0);
    let galley = painter.layout(text, font, kit.colors.weak, width);
    let clip = rect.intersect(painter.clip_rect());
    let painter = painter.with_clip_rect(clip);
    painter.galley(rect.min + vec2(4.0, 4.0), galley, kit.colors.weak);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_corner_keeps_the_ratio_and_the_opposite_corner() {
        let rect = Rect::from_min_size(pos2(10.0, 20.0), vec2(100.0, 50.0));
        let larger = pulled(rect, (Grip::Corner(false, false), None), vec2(-100.0, 0.0));
        assert_eq!((larger.size(), larger.max), (vec2(200.0, 100.0), rect.max));
        let least = pulled(rect, (Grip::Corner(true, true), None), vec2(-500.0, -500.0));
        assert_eq!((least.height(), least.min), (SMALLEST, rect.min));
    }
}

#[test]
fn picture_shrinks_along_either_axis() {
    let area = Rect::from_min_size(pos2(30., 10.), vec2(100., 50.));
    for by in [vec2(-40., 0.), vec2(0., -20.)] {
        let after = pulled(area, (Grip::Corner(true, true), None), by);
        assert!((after.size() - vec2(60., 30.)).length() < 0.01);
        assert_eq!(after.min, area.min);
    }
}
