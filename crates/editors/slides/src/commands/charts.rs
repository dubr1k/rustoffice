//! Диаграммы слайда. Готовую запись и вложенную книгу строит адаптер файла,
//! здесь они ставятся на место одной отменяемой правкой.

use std::sync::Arc;

use ro_charts::{Chart, ChartSource};
use ro_i18n::Phrase;

use crate::{
    EditError, Frame, Own, Presentation, Shape, ShapeId, ShapeKind, SlideId, SlidesTransaction,
};

impl Shape {
    pub fn new_chart(name: &str, frame: Frame, (chart, source): (Chart, Arc<ChartSource>)) -> Self {
        Self {
            name: name.to_owned(),
            kind: ShapeKind::Chart,
            frame,
            own: Own {
                frame: true,
                ..Own::default()
            },
            chart: Some(chart),
            chart_source: Some(source),
            ..Self::default()
        }
    }
}

impl Presentation {
    /// Диаграмма и её запись. `None`, если фигура не диаграмма или её части
    /// связаны с другими файлами.
    pub fn chart(&self, slide: SlideId, shape: ShapeId) -> Option<(&Chart, &Arc<ChartSource>)> {
        let own = self.shape(slide, shape).ok()?;
        own.chart.as_ref().zip(own.chart_source.as_ref())
    }

    pub fn set_chart(
        &self,
        slide: SlideId,
        shape: ShapeId,
        (chart, source): (Chart, Arc<ChartSource>),
    ) -> Result<SlidesTransaction, EditError> {
        let label = Phrase::new("Правка диаграммы", "Change chart");
        self.change_shape(slide, shape, label, |shape| {
            shape.chart = Some(chart);
            shape.chart_source = Some(source);
        })
    }
}
