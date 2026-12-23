//! Правка формул.

use ro_equations::Equation;
use ro_i18n::Phrase;

use crate::{
    Alignment, Document, EditError, Fragment, InlineObject, OBJECT, ObjectKind, Operation,
    ParagraphId, Position, RevisionKind, Selection, WriterTransaction,
};

/// Где стоит формула: абзац и номер среди его объектов.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub struct EquationPlace {
    pub paragraph: ParagraphId,
    pub object: usize,
}

impl Document {
    /// Формулы абзаца по порядку, в том числе доступные только для чтения.
    pub fn equations(
        &self,
        paragraph: ParagraphId,
    ) -> impl Iterator<Item = (EquationPlace, &InlineObject)> {
        let content = self.paragraph(paragraph).ok().map(|known| &known.content);
        let objects = content.into_iter().flat_map(|content| content.objects());
        objects
            .enumerate()
            .filter(|(_, object)| object.kind == ObjectKind::Math)
            .map(move |(object, found)| (EquationPlace { paragraph, object }, found))
    }

    /// Формула, которую выделили или рядом с которой стоит курсор.
    pub fn equation_at(&self, selection: &Selection) -> Option<(EquationPlace, &InlineObject)> {
        let (start, end) = self.ordered(selection);
        if start.paragraph != end.paragraph {
            return None;
        }
        let text = self.paragraph(start.paragraph).ok()?.text();
        let is_next = text[start.offset..].starts_with(OBJECT);
        let at = match end.offset - start.offset {
            0 if !is_next && text[..start.offset].ends_with(OBJECT) => {
                start.offset - OBJECT.len_utf8()
            }
            0 => start.offset,
            length if length == OBJECT.len_utf8() => start.offset,
            _ => return None,
        };
        if !text[at..].starts_with(OBJECT) {
            return None;
        }
        let object = text[..at].matches(OBJECT).count();
        let mut equations = self.equations(start.paragraph);
        equations.find(|(place, _)| place.object == object)
    }

    /// Заменяет формулу. Текст — строчная запись по правилам LaTeX.
    pub fn set_equation(
        &self,
        place: EquationPlace,
        text: &str,
    ) -> Result<WriterTransaction, EditError> {
        let equation = Equation::parse(text).map_err(EditError::Equation)?;
        let known = self.editable(place)?;
        let mut operations = Vec::new();
        if *known != equation {
            operations.push(Operation::SetEquation { place, equation });
        }
        Ok(WriterTransaction::new(
            Phrase::new("Правка формулы", "Edit equation"),
            operations,
        ))
    }

    /// Ставит новую формулу вместо выделения или у курсора. В пустом абзаце
    /// она занимает отдельную строку по середине.
    pub fn insert_equation(
        &self,
        selection: &Selection,
        text: &str,
    ) -> Result<WriterTransaction, EditError> {
        let equation = Equation::parse(text).map_err(EditError::Equation)?;
        let (start, end) = self.ordered(selection);
        if start.paragraph != end.paragraph {
            return Err(EditError::Structure(Phrase::new(
                "Формула ставится внутри одного абзаца",
                "An equation goes inside one paragraph",
            )));
        }
        if self.tracks_changes && start != end {
            return self.beside_deleted((start, end), |document, at| {
                document.insert_equation(&Selection::caret(at), text)
            });
        }
        let content = &self.paragraph(start.paragraph)?.content;
        content.check_range(&(start.offset..end.offset))?;
        let is_alone = end.offset - start.offset == content.len();
        let object = InlineObject {
            block: is_alone.then_some(Alignment::Center),
            ..InlineObject::math(equation)
        };
        let mut with = Fragment::default();
        with.push_object(
            object,
            crate::commands::typing_format(self, content, start.offset),
        );
        let next = Position::new(start.paragraph, start.offset + with.len());
        let operation = Operation::Replace {
            paragraph: start.paragraph,
            range: start.offset..end.offset,
            with,
        };
        let label = Phrase::new("Вставка формулы", "Insert equation");
        Ok(WriterTransaction::single(label, operation).select(Selection::caret(next)))
    }

    fn editable(&self, place: EquationPlace) -> Result<&Equation, EditError> {
        let content = &self.paragraph(place.paragraph)?.content;
        let object = content
            .objects()
            .get(place.object)
            .filter(|object| object.kind == ObjectKind::Math)
            .ok_or(EditError::NoEquation)?;
        let mut places = content.text().match_indices(OBJECT);
        let at = places.nth(place.object).map_or(0, |(at, _)| at);
        let revision = content.format_after(at).revision;
        if revision.is_some_and(|mark| mark.kind == RevisionKind::Deleted) {
            return Err(EditError::ProtectedObject {
                what: object.label.clone(),
            });
        }
        object.equation.as_ref().ok_or(EditError::ProtectedEquation)
    }

    pub(crate) fn replace_equation(
        &mut self,
        place: EquationPlace,
        equation: Equation,
    ) -> Result<Operation, EditError> {
        let previous = self.editable(place)?.clone();
        let index = self.index_of(place.paragraph)?;
        let content = &mut self.paragraphs[index].content;
        if let Some(object) = content.object_mut(place.object) {
            object.label = equation.to_string();
            object.equation = Some(equation);
        }
        Ok(Operation::SetEquation {
            place,
            equation: previous,
        })
    }
}
