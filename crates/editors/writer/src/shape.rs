//! Фигуры и надписи в тексте документа.

use std::collections::HashSet;

use ro_figures::{Art, Figure, FigureChange};
use ro_i18n::Phrase;
use ro_shapes::Color;

use crate::{
    Document, EditError, Fragment, InlineObject, OBJECT, ObjectKind, Operation, ParagraphId,
    PictureLook, Position, Selection, WriterTransaction,
};

/// Размер новой фигуры и новой линии в пунктах.
const SHAPE: (f32, f32) = (144.0, 72.0);
const LINE: (f32, f32) = (144.0, 0.0);
const DIAGRAM: (f32, f32) = (432.0, 216.0);

#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct EmbeddedShape {
    pub art: Art,
    /// Внутри таблица, поле, ссылка или другое, что правка текста потеряла бы.
    pub is_locked: bool,
}

const UNKNOWN: Phrase = Phrase::new(
    "Поставьте курсор в абзац с одной фигурой или выберите её",
    "Put the cursor in a paragraph with one shape or select the shape",
);
const LOCKED: Phrase = Phrase::new(
    "Внутри надписи есть таблица, поле или ссылка. Её текст меняется в Word",
    "The text box holds a table, a field or a link. Its text is edited in Word",
);

impl InlineObject {
    /// Место, которое объект занимает вместе с поворотом.
    pub fn bounds(&self, size: (f32, f32)) -> (f32, f32) {
        let figure = self.shape.as_ref().and_then(|own| own.art.figure());
        match figure {
            Some(figure) => PictureLook {
                rotation: figure.rotation,
                ..PictureLook::default()
            }
            .bounds(size),
            None => self.look.bounds(size),
        }
    }

    /// Линия, у которой одна из сторон может быть нулевой.
    pub(crate) fn is_line(&self) -> bool {
        let figure = self.shape.as_ref().and_then(|own| own.art.figure());
        figure.is_some_and(|figure| figure.is_line)
    }
}

impl Document {
    /// Приводит текст фигуры к тому, что хранит Word: точный цвет, кегль с
    /// шагом полпункта и шрифт обычного абзаца вместо шрифта темы.
    fn settle(&self, figure: &mut Figure) {
        let usual = self.default_style.as_deref().and_then(|id| self.style(id));
        let usual = usual.map_or(&self.style_base.text, |style| &style.text);
        let paragraphs = figure.body.iter_mut().flat_map(|own| &mut own.paragraphs);
        for paragraph in paragraphs {
            let runs = paragraph.runs.iter_mut().map(|run| &mut run.style);
            for style in runs.chain([&mut paragraph.mark]) {
                style.size = (style.size / 50 * 50).clamp(100, 163_800);
                let color = style.color.as_ref();
                style.color = color.map(|color| Color::rgb(color.opaque(&self.theme)));
                if style.font.is_none() {
                    style.font.clone_from(&usual.font);
                }
            }
        }
    }

    /// Вставляет фигуру у курсора. Она встаёт в строку, как рисунок.
    pub fn insert_figure(
        &self,
        at: Position,
        art: impl Into<Art>,
        label: &str,
    ) -> Result<WriterTransaction, EditError> {
        let content = &self.paragraph(at.paragraph)?.content;
        content.check_range(&(at.offset..at.offset))?;
        let mut art = art.into();
        let usual = match &mut art {
            Art::Figure(figure) => {
                self.settle(figure);
                if figure.is_line { LINE } else { SHAPE }
            }
            Art::Group(_) => SHAPE,
            Art::Diagram(_) => DIAGRAM,
        };
        let shrink = (self.text_width(at.paragraph) as f32 / 20.0 / usual.0).clamp(0.05, 1.0);
        let objects = self.paragraphs().iter();
        let objects = objects.flat_map(|own| own.content.objects());
        let used: HashSet<&str> = objects.filter_map(|own| own.resource.as_deref()).collect();
        let name = (1..)
            .map(|number| format!("ro-shape-{number}"))
            .find(|name| !used.contains(name.as_str()))
            .ok_or(EditError::InvalidFragment)?;
        let mut object = InlineObject::new(ObjectKind::Shape, label);
        object.size = Some((usual.0 * shrink, usual.1 * shrink));
        object.resource = Some(name);
        object.shape = Some(Box::new(EmbeddedShape {
            art,
            is_locked: false,
        }));
        let mut with = Fragment::default();
        with.push_object(
            object,
            crate::commands::typing_format(self, content, at.offset),
        );
        // Новая фигура остаётся выбранной: её сразу заполняют и двигают.
        let place = Selection::within(at.paragraph, at.offset..at.offset + with.len());
        let edit = Operation::Replace {
            paragraph: at.paragraph,
            range: at.offset..at.offset,
            with,
        };
        let title = Phrase::new("Вставка фигуры", "Insert shape");
        Ok(WriterTransaction::new(title, vec![edit]).select(place))
    }

    /// Фигуры абзаца и их места в тексте.
    pub fn shapes(&self, id: ParagraphId) -> Vec<(Selection, &InlineObject)> {
        let Ok(paragraph) = self.paragraph(id) else {
            return Vec::new();
        };
        let places = paragraph.text().match_indices(OBJECT);
        let all = places.zip(paragraph.content.objects());
        let shapes = all.filter(|(_, object)| object.kind == ObjectKind::Shape);
        let place = |at: usize| Selection::within(id, at..at + OBJECT.len_utf8());
        shapes
            .map(|((at, _), object)| (place(at), object))
            .collect()
    }

    /// Выбранная фигура или единственная фигура абзаца.
    pub fn shape(&self, selection: &Selection) -> Option<&EmbeddedShape> {
        self.framed(selection)?.1.shape.as_deref()
    }

    pub fn change_figure(
        &self,
        selection: &Selection,
        change: &FigureChange,
    ) -> Result<WriterTransaction, EditError> {
        let rule = |phrase| EditError::Structure(phrase);
        let known = self.framed(selection);
        let known = known.and_then(|(index, own)| Some((index, own.shape.as_deref()?)));
        let (index, known) = known.ok_or(rule(UNKNOWN))?;
        let mut next = known.art.changed(change).map_err(rule)?;
        if let Art::Figure(own) = &mut next {
            self.settle(own);
            let words = |figure: &Figure| figure.body.clone().map(|own| own.paragraphs);
            if known.is_locked
                && known
                    .art
                    .figure()
                    .is_some_and(|old| words(old) != words(own))
            {
                return Err(rule(LOCKED));
            }
        }
        let title = Phrase::new("Правка фигуры", "Edit shape");
        let new = EmbeddedShape {
            art: next,
            is_locked: known.is_locked,
        };
        let edits = match new == *known {
            true => Vec::new(),
            false => vec![Operation::Shape(
                selection.head.paragraph,
                index,
                Box::new(new),
            )],
        };
        Ok(WriterTransaction::new(title, edits))
    }

    pub(crate) fn swap_shape(
        &mut self,
        id: ParagraphId,
        index: usize,
        new: &EmbeddedShape,
    ) -> Result<Operation, EditError> {
        let at = self.index_of(id)?;
        let object = self.paragraphs[at].content.object_mut(index);
        let known = object.and_then(|object| object.shape.as_mut());
        let known = known.ok_or(EditError::Structure(UNKNOWN))?;
        let old = std::mem::replace(known, Box::new(new.clone()));
        Ok(Operation::Shape(id, index, old))
    }
}
