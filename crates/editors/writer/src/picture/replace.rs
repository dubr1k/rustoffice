//! У рисунка сохраняются идентификатор исходного узла, обтекание и описание.

use crate::{
    Document, EditError, ObjectKind, Operation, ParagraphId, Selection, WriterTransaction,
};
use ro_i18n::Phrase;
use ro_shapes::{PictureFit, picture_extension, raster_resource};
use std::sync::Arc;

impl Document {
    pub fn can_replace_picture(&self, selection: &Selection) -> bool {
        self.picture_look(selection).is_some()
            && self
                .framed(selection)
                .and_then(|(_, image)| image.resource.as_deref())
                .is_some_and(raster_resource)
    }

    pub fn replace_picture(
        &self,
        selection: &Selection,
        data: Arc<[u8]>,
        pixels: (u32, u32),
        fit: PictureFit,
    ) -> Result<WriterTransaction, EditError> {
        if !self.can_replace_picture(selection) {
            return Err(EditError::UnsupportedPicture);
        }
        let (index, object) = self
            .framed(selection)
            .ok_or(EditError::UnsupportedPicture)?;
        let ext = picture_extension(&data).ok_or(EditError::UnsupportedPicture)?;
        let name = self.picture_name(&data, ext)?;
        let (w, h) = object.size.ok_or(EditError::UnsupportedPicture)?;
        let mut look = object.look;
        let crop = fit
            .crop(look.crop.into(), (w.into(), h.into()), pixels)
            .ok_or(EditError::UnsupportedPicture)?;
        look.crop = [crop.left, crop.top, crop.right, crop.bottom];
        let id = selection.head.paragraph;
        let mut ops = vec![Operation::PictureData(id, index, name, Some(data))];
        if look != object.look {
            ops.push(Operation::PictureLook(id, index, look));
        }
        Ok(
            WriterTransaction::new(Phrase::new("Замена рисунка", "Replace picture"), ops)
                .select(*selection),
        )
    }

    pub(crate) fn swap_picture(
        &mut self,
        id: ParagraphId,
        index: usize,
        name: &str,
        data: Option<Arc<[u8]>>,
    ) -> Result<Operation, EditError> {
        let at = self.index_of(id)?;
        let image = self.paragraphs[at]
            .content
            .object_mut(index)
            .filter(|o| o.kind == ObjectKind::Image && !o.protected_size)
            .ok_or(EditError::UnsupportedPicture)?;
        let resource = image
            .resource
            .as_mut()
            .ok_or(EditError::UnsupportedPicture)?;
        if let Some(bytes) = &data {
            let ext = picture_extension(bytes).ok_or(EditError::UnsupportedPicture)?;
            if !name.starts_with("word/media/ro-")
                || name["word/media/".len()..].contains(['/', '\\'])
                || !name.ends_with(&format!(".{ext}"))
            {
                return Err(EditError::UnsupportedPicture);
            }
        } else if !raster_resource(name) {
            return Err(EditError::UnsupportedPicture);
        }
        let old = std::mem::replace(resource, name.to_owned());
        let bytes = std::mem::replace(&mut image.image_data, data);
        Ok(Operation::PictureData(id, index, old, bytes))
    }
}
