//! Диаграммы в тексте. Числа хранит вложенная книга, она меняется вместе с
//! видом.

use std::collections::HashSet;
use std::sync::Arc;

use ro_charts::{Chart, ChartSource};
use ro_i18n::Phrase;

use crate::{
    Document, EditError, Fragment, InlineObject, ObjectKind, Operation, Position, Selection,
    WriterTransaction,
};

/// Размер новой диаграммы в пунктах, если она помещается на странице.
const SIZE: (f32, f32) = (432.0, 252.0);

#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct EmbeddedChart {
    pub look: Chart,
    /// `None` — данные связаны с другим файлом, диаграмма только показывается.
    pub source: Option<Arc<ChartSource>>,
}

fn no_chart() -> EditError {
    EditError::Structure(Phrase::new(
        "Поставьте курсор в абзац с одной диаграммой, данные которой лежат в документе",
        "Put the cursor in a paragraph with one chart whose data is inside the document",
    ))
}

impl Document {
    /// Вставляет диаграмму у курсора. Размер уменьшается до ширины текста.
    pub fn insert_chart(
        &self,
        at: Position,
        (look, source): (Chart, Arc<ChartSource>),
        label: &str,
    ) -> Result<WriterTransaction, EditError> {
        let content = &self.paragraph(at.paragraph)?.content;
        content.check_range(&(at.offset..at.offset))?;
        let shrink = (self.text_width(at.paragraph) as f32 / 20.0 / SIZE.0).clamp(0.05, 1.0);
        let objects = self
            .paragraphs()
            .iter()
            .flat_map(|own| own.content.objects());
        let used: HashSet<&str> = objects.filter_map(|own| own.resource.as_deref()).collect();
        let name = (1..)
            .map(|number| format!("ro-chart-{number}"))
            .find(|name| !used.contains(name.as_str()))
            .ok_or(EditError::InvalidFragment)?;
        let mut object = InlineObject::new(ObjectKind::Chart, label);
        object.size = Some((SIZE.0 * shrink, SIZE.1 * shrink));
        object.resource = Some(name);
        object.chart = Some(Box::new(EmbeddedChart {
            look,
            source: Some(source),
        }));
        let mut with = Fragment::default();
        with.push_object(
            object,
            crate::commands::typing_format(self, content, at.offset),
        );
        let next = Position::new(at.paragraph, at.offset + with.len());
        let edit = Operation::Replace {
            paragraph: at.paragraph,
            range: at.offset..at.offset,
            with,
        };
        let title = Phrase::new("Вставка диаграммы", "Insert chart");
        Ok(WriterTransaction::new(title, vec![edit]).select(Selection::caret(next)))
    }

    /// Единственная диаграмма абзаца.
    pub fn chart(&self, selection: &Selection) -> Option<&EmbeddedChart> {
        self.framed(selection)?.1.chart.as_deref()
    }

    pub fn set_chart(
        &self,
        selection: &Selection,
        (look, source): (Chart, Arc<ChartSource>),
    ) -> Result<WriterTransaction, EditError> {
        let (index, object) = self.framed(selection).ok_or_else(no_chart)?;
        let known = object.chart.as_deref();
        known
            .and_then(|known| known.source.as_ref())
            .ok_or_else(no_chart)?;
        let new = EmbeddedChart {
            look,
            source: Some(source),
        };
        let edit = Operation::Chart(selection.head.paragraph, index, Box::new(new));
        let title = Phrase::new("Правка диаграммы", "Edit chart");
        Ok(WriterTransaction::new(title, vec![edit]))
    }

    pub(crate) fn swap_chart(
        &mut self,
        id: crate::ParagraphId,
        index: usize,
        new: &EmbeddedChart,
    ) -> Result<Operation, EditError> {
        let at = self.index_of(id)?;
        let object = self.paragraphs[at].content.object_mut(index);
        let known = object.and_then(|object| object.chart.as_mut());
        let known = known.ok_or_else(no_chart)?;
        let old = std::mem::replace(known, Box::new(new.clone()));
        Ok(Operation::Chart(id, index, old))
    }
}
