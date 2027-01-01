//! Проверяем реальные запросы растров, завершая каждое задание в том же кадре.
use super::*;
use egui::{Context, Event, RawInput};

#[test]
fn continuous_zoom_limits_work_and_returns_to_the_exact_density() {
    let ctx = Context::default();
    let mut model = Document::default();
    for index in 0..3 {
        let mut page = Page::blank(595., 842.);
        page.source = ro_pdf::PageSource::File(index);
        model.pages.push(page);
    }
    let mut view = PdfView {
        raster: Some(Raster::idle()),
        ..PdfView::default()
    };
    let mut frame = |time: f64, zoom: f32, delta: f32, rebase: bool| {
        let mut input = RawInput {
            max_texture_side: Some(8192),
            time: Some(time),
            ..Default::default()
        };
        if delta != 1. {
            input.events.push(Event::Zoom(delta));
        }
        if rebase {
            view.rebase(&model);
        }
        let scale = zoom * 2. * SCREEN_PER_POINT;
        let mut output = ctx.run_ui(input, |ui| {
            let place = Place {
                origin: Pos2::ZERO,
                width: 1000.,
                scale,
                fit_height: None,
            };
            let area = egui::Rect::from_min_size(Pos2::ZERO, vec2(1000., 720.));
            view.request(ui, &model, place, area, 0..1);
        });
        output.textures_delta.clear();
        let raster = view.raster.as_mut().unwrap();
        let jobs = raster.finish_frame(&ctx);
        let key = raster.key(&model.pages[0]).unwrap();
        let shown = raster.page(key).unwrap().job.scale;
        (jobs, shown, raster.detail(key).is_some())
    };
    let normal = frame(0., 1., 1., false).1;
    let factor = 1.6f32.powf(1. / 120.);
    let mut count = 0;
    for i in 1..=240 {
        let delta = if i <= 120 { factor } else { factor.recip() };
        let zoom = if i == 240 {
            1.
        } else {
            factor.powi(i.min(240 - i))
        };
        let (jobs, _, _) = frame(f64::from(i) / 120., zoom, delta, false);
        count += jobs.len();
    }
    let (_, shown, detail) = frame(2.1, 1., 1., false);
    assert_eq!(shown, normal);
    assert!(!detail);
    eprintln!("240 events: {count} jobs");
    assert!(count < 20);
    assert_eq!(frame(3., 1.2, 1.2, false).1, 1.2 * 2. * SCREEN_PER_POINT);
    frame(3.01, 1.4, 1.166, false);
    let (fresh, _, _) = frame(3.02, 1.5, 1.07, true);
    assert!(!fresh.is_empty());
    assert!(frame(3.12, 1.5, 1., false).2);
}
