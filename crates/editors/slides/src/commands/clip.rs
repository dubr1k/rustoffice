//! Буфер обмена объектов: фигуры и слайды вместе с их изображениями.

use std::collections::BTreeMap;

use ro_i18n::Phrase;
use ro_shapes::Fill;

use super::imported::Heading;
use super::shapes::media_name;
use crate::{
    EditError, LayoutId, Link, Media, Operation, Presentation, Selection, Shape, ShapeKind, Slide,
    SlideId, SlidesTransaction, TextParagraph,
};

/// Скопированное не зависит от дальнейших правок презентации.
#[derive(Debug, Clone, PartialEq)]
pub struct Clip {
    content: Content,
    /// Файлы, на которые ссылаются фигуры, по их именам в источнике.
    media: BTreeMap<String, Media>,
}

#[derive(Debug, Clone, PartialEq)]
enum Content {
    Shapes(Vec<Shape>),
    Slides(Vec<Page>, Vec<Heading>),
}

#[derive(Debug, Clone, PartialEq)]
struct Page {
    slide: Slide,
    /// Имя и вид макета: по ним подбирается макет другой презентации.
    layout: (String, String),
}

impl Clip {
    pub fn is_slides(&self) -> bool {
        matches!(self.content, Content::Slides(..))
    }

    /// Имена скопированного: текст для обычного буфера обмена.
    pub fn title(&self) -> String {
        let join = |parts: Vec<String>| parts.join("\n");
        match &self.content {
            Content::Shapes(shapes) => {
                join(shapes.iter().map(|shape| shape.name.clone()).collect())
            }
            Content::Slides(pages, _) => {
                join(pages.iter().map(|page| page.slide.title()).collect())
            }
        }
    }
}

impl Presentation {
    /// Копирует выделенные фигуры, а без них — слайд. `file` читает часть
    /// исходного файла.
    pub fn clip(
        &self,
        selection: &Selection,
        file: &dyn Fn(&str) -> Option<Vec<u8>>,
    ) -> Option<Clip> {
        let slide = self.slide(selection.slide).ok()?;
        let chosen = selection.all();
        let mut names = Vec::new();
        if chosen.is_empty() {
            let index = self.index_of(selection.slide).ok()?;
            return self.clip_slides([index], file);
        }
        let content = {
            // Порядок слоёв важнее порядка выделения.
            let shapes = slide.shapes.iter();
            let shapes: Vec<Shape> = shapes
                .filter(|shape| chosen.contains(&shape.id))
                .cloned()
                .collect();
            shapes.iter().for_each(|shape| files(shape, &mut names));
            Content::Shapes(shapes)
        };
        Some(self.with_media(content, names, file))
    }

    /// Слайды в порядке показа с общим набором ресурсов.
    pub fn clip_slides(
        &self,
        indices: impl IntoIterator<Item = usize>,
        file: &dyn Fn(&str) -> Option<Vec<u8>>,
    ) -> Option<Clip> {
        let mut pages = Vec::new();
        let mut names = Vec::new();
        let indices = indices.into_iter().collect();
        let headings = self.headings(&indices);
        for index in indices {
            let slide = self.slides.get(index)?;
            let known = self.layout(slide);
            let layout = known.map(|known| (known.name.clone(), known.kind.clone()));
            slide
                .shapes
                .iter()
                .for_each(|shape| files(shape, &mut names));
            let background = slide.background.as_ref().map(|own| &own.fill);
            names.extend(background.and_then(file_of).map(str::to_owned));
            pages.push(Page {
                slide: Slide {
                    comments: Vec::new(),
                    ..slide.clone()
                },
                layout: layout.unwrap_or_default(),
            });
        }
        if pages.is_empty() {
            return None;
        }
        Some(self.with_media(Content::Slides(pages, headings), names, file))
    }

    fn with_media(
        &self,
        content: Content,
        names: Vec<String>,
        file: &dyn Fn(&str) -> Option<Vec<u8>>,
    ) -> Clip {
        let mut media = BTreeMap::new();
        for name in names {
            if media.contains_key(&name) {
                continue;
            }
            let known = self.media.get(&name).cloned();
            let found = known.or_else(|| {
                Some(Media {
                    extension: extension(&name)?,
                    bytes: file(&name)?.into(),
                })
            });
            if let Some(found) = found {
                media.insert(name, found);
            }
        }
        Clip { content, media }
    }

    /// Вставляет скопированное на слайд или после него. `is_own` — источник
    /// та же презентация: тогда сохраняется и то, чего модель не знает.
    pub fn paste_clip(
        &self,
        slide: Option<SlideId>,
        clip: &Clip,
        is_own: bool,
    ) -> Result<SlidesTransaction, EditError> {
        self.paste_with_default(slide, clip, is_own, "Default Section")
    }

    /// Название для прежних слайдов, если у них ещё не было секций.
    pub fn paste_with_default(
        &self,
        slide: Option<SlideId>,
        clip: &Clip,
        is_own: bool,
        default: &str,
    ) -> Result<SlidesTransaction, EditError> {
        let mut known = self.media.clone();
        let mut added = Vec::new();
        let mut renamed = BTreeMap::new();
        for (name, media) in &clip.media {
            // Часть своего файла доступна и так.
            if is_own && !name.starts_with('?') {
                continue;
            }
            let (own, is_new) = media_name(&known, media, self.lane);
            if is_new {
                known.insert(own.clone(), media.clone());
                added.push(Operation::AddMedia {
                    name: own.clone(),
                    media: media.clone(),
                });
            }
            renamed.insert(name.clone(), own);
        }
        let mut edit = match &clip.content {
            Content::Shapes(shapes) => {
                let slide = slide.ok_or(EditError::UnknownPlace(0))?;
                let mut shapes = shapes.clone();
                for shape in &mut shapes {
                    rename(shape, &renamed);
                    if !is_own {
                        shape.detach_from_layout();
                        self.settle(shape)?;
                    }
                }
                self.paste_shapes(slide, &shapes)?
            }
            Content::Slides(pages, headings) => {
                self.paste_slides(slide, pages, &renamed, is_own, headings, default)?
            }
        };
        added.append(&mut edit.operations);
        edit.operations = added;
        Ok(edit)
    }

    fn paste_slides(
        &self,
        after: Option<SlideId>,
        pages: &[Page],
        renamed: &BTreeMap<String, String>,
        is_own: bool,
        headings: &[Heading],
        default: &str,
    ) -> Result<SlidesTransaction, EditError> {
        let at = match after {
            Some(after) => self.index_of(after)? + 1,
            None => self.slides.len(),
        };
        let mut slides = Vec::with_capacity(pages.len());
        let base = self.free_slide().0;
        for (offset, page) in pages.iter().enumerate() {
            let mut slide = page.slide.clone();
            slide.id = super::group::copy_id(base, offset)?;
            slide
                .shapes
                .iter_mut()
                .for_each(|shape| rename(shape, renamed));
            if let Some(own) = &mut slide.background {
                rename_fill(&mut own.fill, renamed);
            }
            if !is_own {
                slide.source = None;
                // Эффекты ссылаются на XML своего файла, поэтому собираются заново.
                slide
                    .effects
                    .iter_mut()
                    .for_each(|effect| effect.origin = None);
                slide.map = None;
                slide.layout = self.similar_layout(&page.layout, after);
                let holders = self.layouts.get(slide.layout.0 as usize);
                let holders = holders.map(|known| known.holders.as_slice());
                let holders = holders.unwrap_or_default();
                for shape in &mut slide.shapes {
                    let is_held = |key| holders.iter().any(|held| held.key.matches(key));
                    if !shape.holder.as_ref().is_some_and(is_held) {
                        shape.detach_from_layout();
                    }
                    self.settle(shape)?;
                    shape.inherit(&self.inherited(slide.layout, shape.holder.as_ref()));
                }
            }
            slides.push(slide);
        }
        let selection = slides.first().map(|slide| Selection::slide(slide.id));
        let label = Phrase::new("Вставка слайда", "Paste slide");
        Ok(SlidesTransaction::single(
            label,
            Operation::InsertSlides {
                at,
                slides,
                sections: if is_own {
                    None
                } else {
                    self.insert_headings(at, headings, default)
                },
                shows: None,
            },
        )
        .select(selection.unwrap_or_default()))
    }

    /// Макет с тем же именем, того же вида или обычный.
    fn similar_layout(&self, (name, kind): &(String, String), after: Option<SlideId>) -> LayoutId {
        let named = self.layouts.iter().position(|known| known.name == *name);
        let alike = || self.layouts.iter().position(|known| known.kind == *kind);
        let found = named.or_else(alike).map(|at| LayoutId(at as u32));
        found.unwrap_or_else(|| self.next_layout(after))
    }

    /// Отвязывает фигуру от чужого файла. Что без него не записать, не
    /// переносится, и об этом говорится прямо.
    fn settle(&self, shape: &mut Shape) -> Result<(), EditError> {
        if shape.kind == ShapeKind::Unknown
            || shape.kind == ShapeKind::Chart && shape.chart_source.is_none()
            // Рисунок схемы из Office остаётся в её файле.
            || shape.diagram.as_ref().is_some_and(|own| own.kind().is_none())
        {
            return Err(EditError::Foreign(shape.name.clone()));
        }
        if shape.kind == ShapeKind::Chart {
            // Имя части в новом файле назначается при записи.
            shape.resource = Some("?chart".into());
        }
        // Без файла связанное изображение или заливку не показать.
        let is_known = |name: &str| name.starts_with('?');
        let mut names = Vec::new();
        files(shape, &mut names);
        let has_picture = shape.kind != ShapeKind::Picture || shape.resource.is_some();
        if !has_picture || !names.iter().all(|name| is_known(name)) {
            return Err(EditError::Foreign(shape.name.clone()));
        }
        shape.source = None;
        // У записи ссылка занята запуском.
        let is_free = shape.track.is_none();
        shape.link = shape
            .link
            .take()
            .filter(|link| is_free && is_portable(link));
        shape.own.fill = true;
        shape.own.line = true;
        shape.own.effects = true;
        shape.own.solid = true;
        shape.text.iter_mut().flatten().for_each(settle_text);
        if let Some(table) = &mut shape.table {
            if !self.table_styles.iter().any(|own| own.id == table.style) {
                table.style.clone_from(&self.table_style);
            }
            for cell in table.rows.iter_mut().flat_map(|row| &mut row.cells) {
                cell.source = None;
                cell.text.iter_mut().for_each(settle_text);
            }
        }
        for inner in shape.group.iter_mut().flat_map(|group| &mut group.shapes) {
            inner.detach_from_layout();
            self.settle(inner)?;
        }
        Ok(())
    }
}

/// Действует ли ссылка в другой презентации. Слайды там свои.
fn is_portable(link: &Link) -> bool {
    !matches!(link, Link::Slide(_) | Link::Blocked)
}

fn settle_text(paragraph: &mut TextParagraph) {
    paragraph.origin = None;
    for run in &mut paragraph.runs {
        // У даты есть собственный тип, для остальных полей нужен исходный файл.
        run.origin = None;
        run.locked = run.date_format.is_some();
        run.is_number = false;
        run.link = run.link.take().filter(is_portable);
    }
}

fn file_of(fill: &Fill) -> Option<&str> {
    match fill {
        Fill::Picture { resource, .. } => Some(resource),
        _ => None,
    }
}

/// Имена файлов, которые показывает фигура.
fn files(shape: &Shape, output: &mut Vec<String>) {
    if shape.kind == ShapeKind::Picture {
        output.extend(shape.resource.clone());
    }
    let track = shape.track.iter().filter(|track| !track.is_external);
    output.extend(track.map(|track| track.resource.clone()));
    output.extend(file_of(&shape.look.fill).map(str::to_owned));
    let cells = shape.table.iter().flat_map(|table| &table.rows);
    let cells = cells.flat_map(|row| &row.cells);
    let fills = cells.filter_map(|cell| cell.fill.as_ref());
    output.extend(fills.filter_map(file_of).map(str::to_owned));
    let inner = shape.group.iter().flat_map(|group| &group.shapes);
    inner.for_each(|shape| files(shape, output));
}

fn rename_fill(fill: &mut Fill, names: &BTreeMap<String, String>) {
    if let Fill::Picture { resource, .. } = fill
        && let Some(name) = names.get(resource)
    {
        resource.clone_from(name);
    }
}

fn rename(shape: &mut Shape, names: &BTreeMap<String, String>) {
    if let Some(resource) = &mut shape.resource
        && let Some(name) = names.get(resource)
    {
        resource.clone_from(name);
    }
    if let Some(track) = &mut shape.track
        && let Some(name) = names.get(&track.resource)
    {
        track.resource.clone_from(name);
    }
    rename_fill(&mut shape.look.fill, names);
    let cells = shape.table.iter_mut().flat_map(|table| &mut table.rows);
    let cells = cells.flat_map(|row| &mut row.cells);
    let fills = cells.filter_map(|cell| cell.fill.as_mut());
    fills.for_each(|fill| rename_fill(fill, names));
    let inner = shape.group.iter_mut().flat_map(|group| &mut group.shapes);
    inner.for_each(|shape| rename(shape, names));
}

/// Расширения, для которых известен тип содержимого.
fn extension(name: &str) -> Option<&'static str> {
    Media::known_extension(name.rsplit_once('.')?.1)
}
