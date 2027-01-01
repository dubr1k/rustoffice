//! Завершаем задания по одному, чтобы проверить кэш без гонки с отрисовщиком.
use super::*;

fn setup() -> (Context, Raster, Sender<Done>) {
    let (sender, queue) = channel();
    let raster = Raster::with_queue(Arc::default(), queue);
    (Context::default(), raster, sender)
}

fn page(index: usize, scale: f32) -> Job {
    Job {
        page: ImageKey {
            import: None,
            sheet: index.into(),
            thumbnail: false,
            night: false,
        },
        scale,
        region: None,
    }
}

fn deliver(ctx: &Context, raster: &mut Raster, sender: &Sender<Done>, job: Job, image: ColorImage) {
    sender
        .send(Done {
            epoch: raster.epoch,
            job,
            image: Ok(image),
            ink: None,
        })
        .unwrap();
    raster.receive(ctx);
    ctx.tex_manager().write().take_delta().clear();
}

fn bytes(ctx: &Context) -> usize {
    ctx.tex_manager()
        .read()
        .allocated()
        .filter(|(_, meta)| meta.name.starts_with("pdf page"))
        .map(|(_, meta)| meta.bytes_used())
        .sum()
}

#[test]
fn returning_to_the_previous_scale_reuses_only_an_exact_current_texture() {
    let (ctx, mut raster, sender) = setup();
    let first = page(0, 1.);
    let zoom = page(0, 2.);
    let mut ids = Vec::new();
    for job in [first, zoom] {
        let image = ColorImage::filled([job.scale as usize * 16; 2], egui::Color32::WHITE);
        deliver(&ctx, &mut raster, &sender, job, image);
        raster.request(vec![job]);
        ids.push(raster.page(job.page).unwrap().texture.id());
    }
    for (job, id) in [(first, ids[0]), (zoom, ids[1])] {
        raster.request(vec![job]);
        assert!(raster.shared.lock().jobs.is_empty());
        assert_eq!(raster.page(job.page).unwrap().texture.id(), id);
    }
    raster.request(vec![page(0, 1.01)]);
    assert_eq!(raster.shared.lock().jobs, [page(0, 1.01)]);
    raster.rebase(Document::default());
    raster.request(vec![first]);
    assert_eq!(raster.shared.lock().jobs, [first]);
}

#[test]
fn enlarged_region_and_inactive_pages_share_the_same_pixel_budget() {
    let (ctx, mut raster, sender) = setup();
    // Масштабируем исходный случай 16 × 2048² + 4096² по каждой
    // оси в 128 раз, чтобы тест не выделял десятки МиБ.
    let budget = KEPT_PIXELS / (128 * 128);
    let full = page(15, 2.);
    let detail = Job {
        region: Some(Rect::new(0., 0., 8., 8.)),
        scale: 4.,
        ..full
    };
    for index in 0..=15 {
        let job = page(index, 2.);
        let image = ColorImage::filled([16; 2], egui::Color32::WHITE);
        deliver(&ctx, &mut raster, &sender, job, image);
        raster.request(vec![job]);
        raster.page(job.page).unwrap();
    }
    let image = ColorImage::filled([32; 2], egui::Color32::WHITE);
    deliver(&ctx, &mut raster, &sender, detail, image);
    raster.request(vec![full, detail]);
    raster.forget(budget);
    assert!(raster.detail(full.page).is_some());
    assert!(raster.page(full.page).is_some());
    assert_eq!(bytes(&ctx), 4 * budget);
    assert!(raster.page(page(0, 2.).page).is_none());
    assert!(raster.page(page(4, 2.).page).is_some());
}

#[test]
fn late_completion_does_not_replace_an_identical_texture_or_keep_a_duplicate() {
    let (ctx, mut raster, sender) = setup();
    let first = page(0, 1.);
    let zoom = page(0, 2.);
    let image = |size| ColorImage::filled([size; 2], egui::Color32::WHITE);
    deliver(&ctx, &mut raster, &sender, first, image(16));
    let id = raster.page(first.page).unwrap().texture.id();
    deliver(&ctx, &mut raster, &sender, zoom, image(32));
    raster.request(vec![first]);
    deliver(&ctx, &mut raster, &sender, zoom, image(32));
    raster.request(vec![first]);
    assert_eq!(raster.page(first.page).unwrap().texture.id(), id);
    assert_eq!(bytes(&ctx), 4 * (16 * 16 + 32 * 32));
    raster.forget(16 * 16);
    assert_eq!(bytes(&ctx), 4 * 16 * 16);
}

impl Raster {
    pub(crate) fn idle() -> Self {
        Self::with_queue(Arc::default(), channel().1)
    }

    pub(crate) fn finish_frame(&mut self, ctx: &Context) -> Vec<Job> {
        let jobs = std::mem::take(&mut self.shared.lock().jobs);
        let (sender, queue) = channel();
        self.done = queue;
        for job in &jobs {
            let image = ColorImage::filled([8; 2], egui::Color32::WHITE);
            deliver(ctx, self, &sender, *job, image);
        }
        jobs
    }
}

#[test]
fn active_work_is_not_requested_again_and_does_not_mask_a_revision_change() {
    let (ctx, mut raster, sender) = setup();
    let job = page(0, 1.2);
    raster.request(vec![job]);
    assert_eq!(raster.shared.lock().take_job(), job);
    raster.request(vec![job]);
    assert!(raster.shared.lock().jobs.is_empty());
    raster.rebase(Document::default());
    raster.request(vec![job]);
    assert_eq!(raster.shared.lock().jobs, [job]);
    sender
        .send(Done {
            epoch: 0,
            job,
            image: Ok(ColorImage::filled([8; 2], egui::Color32::WHITE)),
            ink: None,
        })
        .unwrap();
    raster.receive(&ctx);
    assert!(raster.page(job.page).is_none());
}
