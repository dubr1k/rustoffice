//! Временные измерения на одной странице. Точки хранятся до поворота
//! страницы и не зависят от масштаба окна или плотности экрана.

mod geometry;

use egui::{Color32, Painter, Stroke};
use ro_pdf::{Page, PageSource, Point, Rect};

use crate::marks::Sheet;

/// Проверка простоты контура попарно сравнивает его стороны.
pub const MAX_VERTICES: usize = 256;
const MM_PER_POINT: f64 = 25.4 / 72.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MeasureTool {
    Distance,
    Contour,
    Calibrate,
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub enum MeasureUnit {
    #[default]
    Millimeter,
    Centimeter,
    Meter,
}

impl MeasureUnit {
    fn millimeters(self) -> f64 {
        match self {
            Self::Millimeter => 1.0,
            Self::Centimeter => 10.0,
            Self::Meter => 1000.0,
        }
    }
}

#[derive(Default)]
pub struct Measurement {
    tool: Option<MeasureTool>,
    sheet: Option<(usize, PageSource)>,
    points: Vec<Point>,
    /// Физическая длина одного пункта чертежа после калибровки.
    calibrated: Option<f64>,
    pub unit: MeasureUnit,
    pub reference: String,
}

impl Measurement {
    pub fn tool(&self) -> Option<MeasureTool> {
        self.tool
    }

    pub fn select(&mut self, tool: Option<MeasureTool>) {
        if self.tool != tool {
            self.clear();
            self.tool = tool;
        }
    }

    pub fn count(&self) -> usize {
        self.points.len()
    }

    pub fn remove_point(&mut self) {
        self.points.pop();
    }

    pub fn clear(&mut self) {
        self.points.clear();
        self.reference.clear();
    }

    pub fn reset(&mut self) {
        self.clear();
        self.calibrated = None;
    }

    /// Отношение реальной длины к длине на листе.
    pub fn ratio(&self) -> f64 {
        self.calibrated.unwrap_or(MM_PER_POINT) / MM_PER_POINT
    }

    fn factor(&self) -> f64 {
        self.calibrated.unwrap_or(MM_PER_POINT) / self.unit.millimeters()
    }

    fn segment(&self) -> Option<f64> {
        let [a, b] = self.points.as_slice() else {
            return None;
        };
        Some(geometry::distance(*a, *b))
    }

    pub fn distance(&self) -> Option<f64> {
        Some(self.segment()? * self.factor())
    }

    /// Периметр и, если контур простой, площадь в выбранных единицах.
    pub fn contour(&self) -> Option<(f64, Option<f64>)> {
        let (perimeter, area) = geometry::polygon(&self.points)?;
        let factor = self.factor();
        Some((perimeter * factor, area.map(|area| area * factor * factor)))
    }

    fn calibration(&self) -> Option<f64> {
        if self.tool != Some(MeasureTool::Calibrate) {
            return None;
        }
        let length: f64 = self.reference.trim().replace(',', ".").parse().ok()?;
        let scale = length * self.unit.millimeters() / self.segment()?;
        // Защищаем также квадрат коэффициента при вычислении площади.
        (scale > 0.0
            && (scale * scale).is_normal()
            && (scale * scale * f64::from(f32::MAX).powi(2)).is_finite())
        .then_some(scale)
    }

    pub fn can_calibrate(&self) -> bool {
        self.calibration().is_some()
    }

    pub fn calibrate(&mut self) {
        if let Some(scale) = self.calibration() {
            self.calibrated = Some(scale);
            self.select(Some(MeasureTool::Distance));
        }
    }

    pub(crate) fn attach(&mut self, index: usize, page: &Page) {
        let same = self
            .sheet
            .as_ref()
            .is_some_and(|(at, source)| *at == index && *source == page.source);
        if !same {
            self.reset();
            self.sheet = Some((index, page.source.clone()));
        }
    }

    pub(crate) fn add(&mut self, page: &Page, point: Point) {
        if !page.bounds().is_finite()
            || !page.bounds().contains(point)
            || !point.x.is_finite()
            || !point.y.is_finite()
        {
            return;
        }
        let back = (4 - page.turns % 4) % 4;
        let point = turned(point, back, (page.width, page.height));
        if self.tool != Some(MeasureTool::Contour) && self.points.len() == 2 {
            self.points.clear();
        }
        if self.points.len() < MAX_VERTICES && !self.points.contains(&point) {
            self.points.push(point);
        }
    }

    pub(crate) fn paint(
        &self,
        painter: &Painter,
        sheet: Sheet,
        index: usize,
        page: &Page,
        color: Color32,
    ) {
        if self.tool.is_none()
            || self.sheet.as_ref().map(|pair| pair.0) != Some(index)
            || self.points.is_empty()
        {
            return;
        }
        let size = if page.turns.is_multiple_of(2) {
            (page.width, page.height)
        } else {
            (page.height, page.width)
        };
        let points: Vec<_> = self
            .points
            .iter()
            .map(|&point| sheet.point(turned(point, page.turns, size)))
            .collect();
        let line = |a, b| {
            painter.line_segment([a, b], Stroke::new(4.0, Color32::WHITE));
            painter.line_segment([a, b], Stroke::new(2.0, color));
        };
        for pair in points.windows(2) {
            line(pair[0], pair[1]);
        }
        if points.len() >= 3 {
            line(points[points.len() - 1], points[0]);
        }
        for point in points {
            painter.circle_filled(point, 4.0, color);
            painter.circle_stroke(point, 4.0, Stroke::new(1.5, Color32::WHITE));
        }
    }
}

fn turned(point: Point, turns: u8, size: (f32, f32)) -> Point {
    let rect = Rect::new(point.x, point.y, 0.0, 0.0).turned_by(turns, size);
    Point {
        x: rect.x,
        y: rect.y,
    }
}
