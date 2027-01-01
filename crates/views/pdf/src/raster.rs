//! Изображения страниц. Поток рисует то, что нужно экрану сейчас: список
//! заданий заменяется каждый кадр, и устаревшие не выполняются.

mod cache;

use std::collections::{HashMap, VecDeque};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};

use egui::{ColorImage, Context, TextureHandle, TextureOptions};
use ro_pdf::{Document, Import, Page, PageSource, Rect};
use ro_render_pdf::{RenderError, Renderer, Sheet};

/// Точек в изображении целой страницы. Крупнее рисуется только видимая часть.
const PAGE_PIXELS: f32 = 6.0e6;
/// Точек во всех изображениях сразу, около 256 МБ.
const KEPT_PIXELS: usize = 64 << 20;
/// Разбор глубоко вложенных страниц требует больше стека, чем обычно.
const STACK: usize = 16 << 20;

type Marked = dyn Fn(&Document, Option<&Arc<Import>>) -> Option<Vec<u8>> + Send + Sync;

/// Откуда берутся страницы.
#[derive(Clone)]
pub struct PdfSource {
    pub bytes: Arc<[u8]>,
    /// Открытый или вставленный файл с пометками документа. Нужен, когда из
    /// него удалили пометку. `None` — подходит исходный.
    pub marked: Arc<Marked>,
}

/// Содержимое страницы. После перестановки оно то же, поэтому изображение не
/// рисуется заново.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub(crate) struct ImageKey {
    /// Номер вставленного файла. `None` — открытый.
    import: Option<usize>,
    sheet: Sheet,
    /// Отдельный ключ защищает полноразмерный растр от замены миниатюрой.
    thumbnail: bool,
    /// Разные цвета хранятся в пределах общего лимита кэша.
    night: bool,
}

impl ImageKey {
    /// Та же страница без поворота, добавленного в документе.
    pub fn straight(self) -> Self {
        Self {
            sheet: self.sheet.index.into(),
            // Цвет экрана не меняет ни пометки, ни основу документа.
            night: false,
            ..self
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Job {
    pub page: ImageKey,
    /// Точек изображения в пункте.
    pub scale: f32,
    /// Часть страницы. `None` — вся.
    pub region: Option<Rect>,
}

#[derive(Default)]
struct State {
    jobs: Vec<Job>,
    /// В работе или уже в канале выдачи. Кадр не ставит их в очередь повторно.
    pending: Vec<Job>,
    /// Документ, пометки которого видны на страницах.
    base: Option<Arc<Document>>,
    imports: Vec<Arc<Import>>,
    epoch: u64,
    is_closed: bool,
}

impl State {
    fn take_job(&mut self) -> Job {
        let job = self.jobs.remove(0);
        self.pending.push(job);
        job
    }
}

#[derive(Default)]
struct Shared {
    state: Mutex<State>,
    wake: Condvar,
}

impl Shared {
    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

struct Done {
    epoch: u64,
    job: Job,
    image: Result<ColorImage, RenderError>,
    ink: Option<Rect>,
}

pub(crate) struct Picture {
    pub job: Job,
    pub texture: TextureHandle,
    ink: Option<Rect>,
    /// Основа, из которой оно нарисовано.
    epoch: u64,
    /// Кадр, в котором изображение последний раз понадобилось.
    used: u64,
    /// Размер неизменяемой текстуры без обращения к блокировке egui.
    pixels: usize,
}

pub(crate) struct Raster {
    pub night: bool,
    shared: Arc<Shared>,
    done: Receiver<Done>,
    epoch: u64,
    frame: u64,
    pages: HashMap<ImageKey, Picture>,
    /// Несколько недавно показанных масштабов в том же бюджете.
    recent: VecDeque<Picture>,
    /// Вставленные файлы. Номер в списке не меняется, пока открыт документ.
    imports: Vec<Arc<Import>>,
    /// Увеличенная видимая часть одной страницы.
    detail: Option<Picture>,
    failed: HashMap<ImageKey, RenderError>,
    thumbnails: Vec<Job>,
}

impl Raster {
    pub fn start(ctx: &Context, source: &PdfSource) -> Self {
        let shared = Arc::new(Shared::default());
        let (sender, done) = channel();
        let worker = Arc::clone(&shared);
        let (ctx, source) = (ctx.clone(), source.clone());
        let thread = std::thread::Builder::new()
            .name("pdf pages".to_owned())
            .stack_size(STACK);
        let started = thread.spawn(move || work(&worker, &sender, &ctx, &source));
        // Без потока страницы останутся пустыми, документ при этом цел.
        shared.lock().is_closed = started.is_err();
        Self::with_queue(shared, done)
    }

    fn with_queue(shared: Arc<Shared>, done: Receiver<Done>) -> Self {
        Self {
            shared,
            night: false,
            thumbnails: Vec::new(),
            done,
            epoch: 0,
            frame: 0,
            pages: HashMap::new(),
            recent: VecDeque::new(),
            imports: Vec::new(),
            detail: None,
            failed: HashMap::new(),
        }
    }

    /// Меняет основу. Прежние изображения остаются до готовности новых.
    pub fn rebase(&mut self, document: Document) {
        self.epoch += 1;
        self.recent.clear();
        let mut state = self.shared.lock();
        state.base = Some(Arc::new(document));
        state.epoch = self.epoch;
        state.pending.clear();
        state.jobs.clear();
        self.failed.clear();
    }

    /// Ключ изображения. У пустой страницы изображения нет.
    pub fn key(&mut self, page: &Page) -> Option<ImageKey> {
        let (import, index) = match &page.source {
            PageSource::File(index) => (None, *index),
            PageSource::Import(import, index) => {
                let mut known = self.imports.iter();
                let place = known.position(|known| Arc::ptr_eq(known, import));
                let place = place.unwrap_or_else(|| {
                    self.imports.push(Arc::clone(import));
                    self.shared.lock().imports.push(Arc::clone(import));
                    self.imports.len() - 1
                });
                (Some(place), *index)
            }
            PageSource::Blank => return None,
        };
        let turns = page.turns;
        Some(ImageKey {
            import,
            sheet: Sheet { index, turns },
            thumbnail: false,
            night: self.night,
        })
    }

    pub fn receive(&mut self, ctx: &Context) {
        self.frame += 1;
        while let Ok(done) = self.done.try_recv() {
            if done.epoch != self.epoch {
                continue;
            }
            self.shared.lock().pending.retain(|job| *job != done.job);
            if done.job.page.night != self.night || self.loaded(done.job) {
                continue;
            }
            let page = done.job.page;
            if page.thumbnail {
                // Боковая панель уже нарисована в этом кадре.
                ctx.request_repaint();
            }
            match done.image {
                Ok(image) => {
                    let pixels = image.pixels().len();
                    let name = format!("pdf page {page:?}");
                    let texture = ctx.load_texture(name, image, TextureOptions::LINEAR);
                    // Смена плотности растра не должна менять границы подгонки.
                    let ink = self
                        .pages
                        .get(&page)
                        .filter(|p| p.epoch == done.epoch)
                        .and_then(|p| p.ink)
                        .or(done.ink);
                    let picture = Picture {
                        ink,
                        job: done.job,
                        texture,
                        epoch: done.epoch,
                        used: self.frame,
                        pixels,
                    };
                    match done.job.region {
                        Some(_) => self.detail = Some(picture),
                        None => self.remember(picture),
                    }
                }
                // Видимая часть могла не нарисоваться, хотя страница есть.
                Err(_) if done.job.region.is_some() => {}
                Err(error) => drop(self.failed.insert(page, error)),
            }
        }
    }

    /// Масштаб изображения целой страницы.
    pub fn page_scale(width: f32, height: f32, scale: f32, max_side: f32) -> f32 {
        let limit = (PAGE_PIXELS / (width * height).max(1.0)).sqrt();
        // Округляем только конечные размеры растра в Renderer. Округление
        // масштаба до 1/64 заставляло повторно растягивать даже страницу A4.
        scale.min(limit).min(max_side / width.max(height))
    }

    pub fn ink(&self, page: ImageKey) -> Option<Rect> {
        self.pages.get(&page).filter(|p| p.epoch == self.epoch)?.ink
    }

    pub fn page(&mut self, page: ImageKey) -> Option<&Picture> {
        let frame = self.frame;
        let picture = self.pages.get_mut(&page)?;
        picture.used = frame;
        Some(picture)
    }

    /// Панель записывает только видимые строки. Основное окно подаёт
    /// обе очереди вместе, сначала страницы для чтения.
    pub fn thumbnail(&mut self, page: &Page) -> Result<Option<egui::TextureId>, RenderError> {
        let Some(key) = self.key(page) else {
            return Ok(None);
        };
        let small = ImageKey {
            thumbnail: true,
            ..key
        };
        if let Some(error) = self.failure(small) {
            return Err(error);
        }
        // Фиксированный размер не запускает отрисовку при каждом движении границы.
        let scale = Self::page_scale(page.width, page.height, 4., 512.);
        self.thumbnails.push(Job {
            page: small,
            scale,
            region: None,
        });
        let chosen = if self.pages.contains_key(&small) {
            small
        } else {
            key
        };
        Ok(self.page(chosen).map(|p| p.texture.id()))
    }

    pub fn detail(&self, page: ImageKey) -> Option<&Picture> {
        self.detail.as_ref().filter(|found| found.job.page == page)
    }

    pub fn failure(&self, page: ImageKey) -> Option<RenderError> {
        self.failed.get(&page).copied()
    }

    /// Оставляет в очереди только то, чего ещё нет.
    pub fn request(&mut self, mut wanted: Vec<Job>) {
        for job in &wanted {
            self.restore(*job);
        }
        wanted.append(&mut self.thumbnails);
        // После отдаления старая увеличенная область не должна перекрывать
        // страницу, в том числе если поток только что закончил её рисовать.
        if self
            .detail
            .as_ref()
            .is_some_and(|p| p.epoch != self.epoch || !wanted.contains(&p.job))
        {
            self.detail = None;
        }
        let is_missing = |job: &Job| {
            (job.region.is_some() || !self.failed.contains_key(&job.page)) && !self.loaded(*job)
        };
        let mut jobs: Vec<Job> = wanted.into_iter().filter(is_missing).collect();
        let mut state = self.shared.lock();
        jobs.retain(|job| !state.pending.contains(job));
        let is_new = state.jobs != jobs;
        state.jobs = jobs;
        drop(state);
        if is_new {
            self.shared.wake.notify_one();
        }
        self.forget(KEPT_PIXELS);
    }
}

impl Drop for Raster {
    fn drop(&mut self) {
        self.shared.lock().is_closed = true;
        self.shared.wake.notify_one();
    }
}

/// Открытый для рисования файл.
struct Opened {
    bytes: Arc<[u8]>,
    renderer: Result<Renderer, RenderError>,
    /// Основа, с пометками которой он собран.
    epoch: u64,
}

impl Opened {
    fn new(bytes: Arc<[u8]>, epoch: u64) -> Self {
        Self {
            renderer: Renderer::open(Arc::clone(&bytes)),
            bytes,
            epoch,
        }
    }
}

fn work(shared: &Shared, sender: &Sender<Done>, ctx: &Context, source: &PdfSource) {
    let mut files: HashMap<Option<usize>, Opened> = HashMap::new();
    loop {
        let mut state = shared.lock();
        let (epoch, base, import, job) = loop {
            if state.is_closed {
                return;
            }
            if !state.jobs.is_empty() {
                let job = state.take_job();
                let import = job.page.import.and_then(|at| state.imports.get(at));
                let (base, import) = (state.base.clone(), import.cloned());
                break (state.epoch, base, import, job);
            }
            state = shared
                .wake
                .wait(state)
                .unwrap_or_else(PoisonError::into_inner);
        };
        drop(state);
        let known = files.get(&job.page.import);
        if known.is_none_or(|known| known.epoch != epoch) {
            let own = import
                .as_ref()
                .map_or(&source.bytes, |import| &import.bytes);
            let base = base.as_deref();
            let marked = base.and_then(|base| (source.marked)(base, import.as_ref()));
            let bytes = marked.map_or_else(|| Arc::clone(own), Arc::from);
            match files.get_mut(&job.page.import) {
                Some(known) if known.bytes == bytes => known.epoch = epoch,
                _ => drop(files.insert(job.page.import, Opened::new(bytes, epoch))),
            }
        }
        let image = match files.get(&job.page.import).map(|file| &file.renderer) {
            Some(Ok(renderer)) => {
                let page = if job.page.night {
                    base.as_deref().and_then(|document| {
                        let same = |page: &Page| match (&page.source, &import) {
                            (PageSource::File(index), None) => *index == job.page.sheet.index,
                            (PageSource::Import(file, index), Some(source)) => {
                                *index == job.page.sheet.index && Arc::ptr_eq(file, source)
                            }
                            _ => false,
                        };
                        document
                            .pages
                            .get(job.page.sheet.index)
                            .filter(|page| same(page))
                            .or_else(|| document.pages.iter().find(|page| same(page)))
                    })
                } else {
                    None
                };
                draw(renderer, job, page)
            }
            Some(Err(error)) => Err(*error),
            None => Err(RenderError::Unreadable),
        };
        let ink = if !job.page.thumbnail && job.region.is_none() {
            image
                .as_ref()
                .ok()
                .and_then(|img| ink_bounds(img, job.scale, job.page.night))
        } else {
            None
        };
        if sender
            .send(Done {
                epoch,
                job,
                image,
                ink,
            })
            .is_err()
        {
            return;
        }
        ctx.request_repaint();
    }
}

/// Оцениваем поля в потоке отрисовки, в том числе у сканов и чертежей.
fn ink_bounds(image: &ColorImage, scale: f32, night: bool) -> Option<Rect> {
    let [width, height] = image.resolution();
    if width == 0 || height == 0 || scale <= 0. {
        return None;
    }
    let (mut left, mut top, mut right, mut bottom) = (width, height, 0, 0);
    let stride = (width.max(height) / 1400).max(1);
    for y in (0..height).step_by(stride) {
        let row = &image.pixels()[y * width..(y + 1) * width];
        for x in (0..width).step_by(stride) {
            let pixel = row[x];
            let colored = if night {
                pixel.r().max(pixel.g()).max(pixel.b()) > 90
            } else {
                pixel.r().min(pixel.g()).min(pixel.b()) < 224
            };
            if pixel.a() > 32 && colored {
                left = left.min(x);
                right = right.max(x + stride);
                top = top.min(y);
                bottom = bottom.max(y + stride);
            }
        }
    }
    if right <= left || bottom <= top {
        return None;
    }
    Some(Rect::new(
        left as f32 / scale,
        top as f32 / scale,
        (right - left) as f32 / scale,
        (bottom - top) as f32 / scale,
    ))
}

fn draw(renderer: &Renderer, job: Job, page: Option<&Page>) -> Result<ColorImage, RenderError> {
    let image = match job.region {
        Some(region) => renderer.region(job.page.sheet, region, job.scale)?,
        None => renderer.page(job.page.sheet, job.scale)?,
    };
    if job.page.night {
        return Ok(crate::night::image(
            &image,
            page,
            job.page.sheet.turns,
            job.region,
            job.scale,
        ));
    }
    let size = [image.width, image.height];
    Ok(ColorImage::from_rgba_premultiplied(size, &image.pixels))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_page_that_fits_is_rasterized_at_the_display_resolution() {
        for zoom in [0.67, 0.875, 1., 1.1, 1.25, 1.5, 2., 1.] {
            let dense = zoom * ro_view_kit::SCREEN_PER_POINT;
            let actual = Raster::page_scale(595., 842., dense, 4096.);
            assert_eq!(actual, dense, "zoom {zoom}");
        }
    }

    #[test]
    fn large_pages_are_drawn_within_the_limit() {
        assert_eq!(Raster::page_scale(600.0, 800.0, 1.5, 2048.), 1.5);
        assert_eq!(Raster::page_scale(300., 400., 10., 2048.) * 400., 2048.);
        let scale = Raster::page_scale(600.0, 800.0, 20.0, 8192.);
        assert!(scale < 4.0 && 600.0 * 800.0 * scale * scale <= PAGE_PIXELS * 1.02);
        assert!(Raster::page_scale(50_000.0, 50_000.0, 1.0, 8192.) > 0.0);
    }
}

#[cfg(test)]
mod reuse;
