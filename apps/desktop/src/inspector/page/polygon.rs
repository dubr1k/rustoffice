//! Многоугольник добавляется одним рисунком только после подтверждения.

use egui::{Button, Ui};
use ro_i18n::{Language, tr};
use ro_pdf::PdfSession;
use ro_pdf_view::shapes::Unavailable;
use ro_pdf_view::{MAX_VERTICES, MeasureTool, Measurement, PdfView};
use ro_shell::Action;
use ro_shell::actions::PenLine;
use ro_view_kit::{Icon, Kit, illustrated};

use super::{heading, pen};
use crate::request::Request;

pub(super) fn start(
    ui: &mut Ui,
    l: Language,
    ruler: &mut Measurement,
    output: &mut Vec<Request>,
) -> bool {
    if !ui
        .add(illustrated(
            Icon::Polygon,
            l.pick("Многоугольник", "Polygon"),
        ))
        .clicked()
    {
        return false;
    }
    ruler.select(Some(MeasureTool::Polygon));
    output.push(Request::FocusDocument);
    true
}

pub(super) fn show(
    ui: &mut Ui,
    kit: &Kit,
    session: &PdfSession,
    view: &mut PdfView,
    output: &mut Vec<Request>,
) {
    let l = kit.language;
    heading(ui, l.pick("Многоугольник", "Polygon"));
    ui.label(l.pick(
        "Щёлкайте по вершинам по порядку. После третьей точки контур замкнётся. Первую точку повторять не нужно.",
        "Click vertices in order. The outline closes after the third point. You don't need to repeat the first point.",
    ));
    let pen = view.shape_pen();
    pen::appearance(ui, l, pen);
    let (color, width, opacity) = (pen.color, pen.width, pen.opacity);
    let ruler = &mut view.measurement;
    let count = ruler.count();
    ui.label(tr!(
        l,
        "Вершин — {count} из {MAX_VERTICES}",
        "Vertices — {count} of {MAX_VERTICES}"
    ));
    ui.horizontal_wrapped(|ui| {
        if ui
            .add_enabled(
                count > 0,
                illustrated(Icon::Undo, l.pick("Убрать вершину", "Remove vertex")),
            )
            .clicked()
        {
            ruler.remove_point();
        }
        if ui
            .add_enabled(count > 0, Button::new(l.pick("Очистить", "Clear")))
            .clicked()
        {
            ruler.clear();
        }
    });
    let drawing = ruler.polygon(session, color, width, opacity);
    if ruler.count() >= 3
        && let Err(reason) = &drawing
    {
        let text = match reason {
            Unavailable::Protected => l.pick(
                "Здесь может быть область удаления данных. Выберите другой участок.",
                "This area may contain a redaction. Choose another area.",
            ),
            Unavailable::NoSelection => l.pick(
                "Проверьте пересечения сторон и отступ от края листа. Контур должен иметь ненулевую площадь.",
                "Check for crossing sides and leave room at the sheet edge. The polygon must have a nonzero area.",
            ),
        };
        ui.colored_label(kit.colors.warning, text);
    }
    let add = illustrated(
        Icon::Polygon,
        l.pick("Добавить многоугольник", "Add polygon"),
    );
    if ui.add_enabled(drawing.is_ok(), add).clicked()
        && let Ok(drawn) = drawing
    {
        output.push(Request::Commit(Action::Draw(PenLine {
            page: drawn.page,
            ink: drawn.ink,
            color: drawn.color,
            is_more: false,
        })));
        ruler.select(None);
        output.push(Request::FocusDocument);
    }
    if ui
        .button(l.pick("Отменить рисование · Esc", "Cancel drawing · Esc"))
        .clicked()
    {
        ruler.select(None);
        output.push(Request::FocusDocument);
    }
}

#[test]
fn polygon_mode_starts_without_calibration_in_both_languages() {
    use ro_stage::{Stage, click};
    let session = PdfSession::new(ro_pdf::Document {
        pages: vec![ro_pdf::Page::blank(300., 400.)],
        ..Default::default()
    });
    for language in Language::ALL {
        let kit = Kit::new(language);
        let mut stage = Stage::new(380., 640.);
        let mut view = PdfView::default();
        let mut frame = |stage: &mut Stage, events| {
            let mut output = Vec::new();
            stage.frame(events, |ui| {
                if view.measurement.tool() == Some(MeasureTool::Polygon) {
                    show(ui, &kit, &session, &mut view, &mut output);
                } else {
                    super::measure::show(ui, &kit, &session, &mut view.measurement, &mut output);
                }
            });
            output
        };
        frame(&mut stage, Vec::new());
        let target = stage
            .find(language.pick("Многоугольник", "Polygon"))
            .unwrap()
            .center();
        let requested = frame(&mut stage, click(target.x, target.y));
        assert!(matches!(requested.as_slice(), [Request::FocusDocument]));
        frame(&mut stage, Vec::new());
        assert!(
            !stage
                .text()
                .contains(language.pick("Калибровка", "Calibrate"))
        );
        let target = stage
            .find(language.pick("Отменить рисование · Esc", "Cancel drawing · Esc"))
            .unwrap()
            .center();
        frame(&mut stage, click(target.x, target.y));
        assert!(view.measurement.tool().is_none());
    }
}
