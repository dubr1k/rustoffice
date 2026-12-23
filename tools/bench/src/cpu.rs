//! Прогон без экрана: только работа программы, без видеокарты и системы окон.

use egui::{Context, RawInput, Rect, pos2};
use ro_desktop::{App, Start};
use ro_i18n::Language;

use crate::run::Plan;
use crate::script::Script;

pub fn run(plan: Plan) {
    let ctx = Context::default();
    let mut script = Script::new(&plan);
    let start = Start {
        folder: Some(plan.folder),
        language: Language::Russian,
        files: plan.files,
        has_system_clipboard: false,
    };
    let mut app = App::new(&ctx, start);
    while let Some(events) = script.before(&app) {
        let input = RawInput {
            screen_rect: Some(Rect::from_min_max(pos2(0.0, 0.0), pos2(1280.0, 820.0))),
            time: Some(plan.started.elapsed().as_secs_f64()),
            focused: true,
            events,
            ..RawInput::default()
        };
        let output = ctx.run_ui(input, |ui| app.show(ui));
        // Превращение фигур в треугольники — последняя работа до видеокарты.
        std::hint::black_box(ctx.tessellate(output.shapes, output.pixels_per_point));
        let pause = output
            .viewport_output
            .values()
            .map(|view| view.repaint_delay);
        if script.is_resting() {
            let pause = pause.min().unwrap_or_default();
            std::thread::sleep(pause.min(script.rest_left()));
        }
    }
    let is_valid = script.report();
    std::process::exit(i32::from(!is_valid));
}
