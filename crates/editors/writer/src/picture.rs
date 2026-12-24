use crate::{
    Document, EditError, Fragment, InlineObject, ObjectKind, Operation, Position, Selection,
    WriterTransaction,
};
use ro_i18n::Phrase;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::sync::Arc;

mod look;
mod replace;

pub use look::PictureLook;
pub(crate) use look::turned;

/// Положение объекта относительно текста.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum ImageWrap {
    Inline,
    Left,
    Right,
    /// Перед текстом или за ним. Текст объекта не замечает.
    Free(crate::Float),
}

impl Document {
    pub fn image_wrap(&self, selection: &Selection) -> Option<ImageWrap> {
        let (_, object) = self.framed(selection)?;
        let place = self.paragraph(selection.head.paragraph).ok()?.place;
        let is_open =
            place == crate::Place::Body && !object.protected_size && object.size.is_some();
        object.image_wrap.filter(|_| is_open)
    }

    pub(crate) fn wrap_picture(
        &self,
        selection: &Selection,
        wrap: ImageWrap,
    ) -> Result<Operation, EditError> {
        let known = self
            .image_wrap(selection)
            .and_then(|_| self.framed(selection));
        let Some((index, _)) = known else {
            return Err(EditError::Structure(Phrase::new(
                "Выберите в основном тексте один рисунок, диаграмму или фигуру с простым расположением",
                "Select one picture, chart or shape with a simple position in the body text",
            )));
        };
        let id = selection.head.paragraph;
        // Текст обтекает только объект, который в абзаце один.
        let is_beside = matches!(wrap, ImageWrap::Left | ImageWrap::Right);
        if is_beside && self.paragraph(id)?.content.objects().len() > 1 {
            return Err(EditError::Structure(Phrase::new(
                "Обтекание работает, когда в абзаце один объект",
                "Text wraps around an object that is alone in its paragraph",
            )));
        }
        let wrap = match wrap {
            ImageWrap::Free(float) if float.layer == 0 => ImageWrap::Free(crate::Float {
                layer: self.top_layer().saturating_add(1),
                ..float
            }),
            other => other,
        };
        Ok(Operation::ImageWrap(id, index, wrap))
    }

    /// Вставляет проверенное изображение у курсора. Выделенный текст остаётся
    /// на месте. `orientation` — поворот снимка из EXIF, размер в точках задан
    /// уже с ним.
    pub fn insert_picture(
        &self,
        at: Position,
        data: Arc<[u8]>,
        pixels: (u32, u32),
        orientation: u8,
        label: &str,
    ) -> Result<WriterTransaction, EditError> {
        let content = &self.paragraph(at.paragraph)?.content;
        content.check_range(&(at.offset..at.offset))?;
        if label.chars().any(char::is_control) {
            return Err(EditError::Structure(Phrase::new(
                "Уберите управляющие символы из описания рисунка",
                "Remove control characters from the picture description",
            )));
        }
        let extension = ro_shapes::picture_extension(&data).ok_or(EditError::UnsupportedPicture)?;
        let (w, h) = (pixels.0 as f32, pixels.1 as f32);
        let look = PictureLook::upright(orientation).filter(|_| w > 0. && h > 0.);
        let look = look.ok_or(EditError::UnsupportedPicture)?;
        let page = &self.section_at(at.paragraph).page;
        let height = page
            .height
            .saturating_sub(page.margin_top)
            .saturating_sub(page.margin_bottom);
        let scale = 0.75_f32
            .min(self.text_width(at.paragraph) as f32 / 20. / w)
            .min(height as f32 / 20. / h);
        if scale * w.min(h) < 0.01 {
            return Err(EditError::UnsupportedPicture);
        }
        let name = self.picture_name(&data, extension)?;
        let mut image = InlineObject::new(
            ObjectKind::Image,
            if label.is_empty() { "Image" } else { label },
        );
        image.size = Some(turned(look, (w * scale, h * scale)));
        image.look = look;
        image.resource = Some(name);
        image.image_data = Some(data);
        let mut with = Fragment::default();
        with.push_object(
            image,
            crate::commands::typing_format(self, content, at.offset),
        );
        let next = Position::new(at.paragraph, at.offset + with.len());
        Ok(WriterTransaction::new(
            Phrase::new("Вставка рисунка", "Insert picture"),
            vec![Operation::Replace {
                paragraph: at.paragraph,
                range: at.offset..at.offset,
                with,
            }],
        )
        .select(Selection::caret(next)))
    }
}

impl Document {
    fn picture_name(&self, data: &[u8], extension: &str) -> Result<String, EditError> {
        let mut hash = DefaultHasher::new();
        data.hash(&mut hash);
        let key = hash.finish();
        let used: std::collections::HashSet<_> = self
            .paragraphs()
            .iter()
            .flat_map(|p| p.content.objects())
            .filter_map(|o| o.resource.as_deref())
            .collect();
        let name = (1..)
            .map(|i| format!("word/media/ro-{key:x}-{i}.{extension}"))
            .find(|s| !used.contains(s.as_str()))
            .ok_or(EditError::InvalidFragment)?;
        Ok(name)
    }
}
