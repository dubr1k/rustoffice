//! Меняем ресурс конкретной фигуры, не затрагивая слои и другие экземпляры.
use crate::{
    EditError, Media, Operation, Presentation, ShapeId, ShapeKind, SlideId, SlidesTransaction,
};
use ro_i18n::Phrase;
use ro_shapes::{PictureFit, picture_extension, raster_resource};
use std::sync::Arc;

impl Presentation {
    pub fn correct_picture(
        &self,
        slide: SlideId,
        id: ShapeId,
        correction: ro_shapes::Correction,
    ) -> Result<SlidesTransaction, EditError> {
        let shape = self.shape(slide, id)?;
        if shape.kind != ShapeKind::Picture || shape.track.is_some() || !correction.valid() {
            return Err(EditError::NoLook(shape.name.clone()));
        }
        self.change_shape(
            slide,
            id,
            Phrase::new("Яркость и контраст", "Brightness and contrast"),
            |s| s.tone.correction = correction,
        )
    }

    pub fn can_replace_picture(&self, slide: SlideId, id: ShapeId) -> bool {
        self.shape(slide, id).is_ok_and(|s| {
            s.kind == ShapeKind::Picture
                && s.track.is_none()
                && s.resource.as_deref().is_some_and(raster_resource)
        })
    }

    pub fn replace_picture(
        &self,
        slide: SlideId,
        id: ShapeId,
        bytes: Arc<[u8]>,
        pixels: (u32, u32),
        fit: PictureFit,
    ) -> Result<SlidesTransaction, EditError> {
        let known = self.shape(slide, id)?;
        let invalid = || EditError::NoLook(known.name.clone());
        if !self.can_replace_picture(slide, id) {
            return Err(invalid());
        }
        let extension = picture_extension(&bytes).ok_or_else(invalid)?;
        let frame = known.frame;
        let crop = fit
            .crop(
                known.crop,
                (frame.width as f64, frame.height as f64),
                pixels,
            )
            .ok_or(EditError::InvalidCrop)?;
        let media = Media { extension, bytes };
        let (name, added) = super::shapes::media_name(&self.media, &media, self.lane);
        let mut edit = self.change_shape(
            slide,
            id,
            Phrase::new("Замена рисунка", "Replace picture"),
            |s| {
                s.resource = Some(name.clone());
                s.crop = crop;
            },
        )?;
        if added {
            edit.operations
                .insert(0, Operation::AddMedia { name, media });
        }
        Ok(edit)
    }
}
