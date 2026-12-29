//! Общие кнопки масштаба и переключатели, подходящие текущему редактору.
use super::{measure, ocr, slides};
use crate::{bar::hint, request::Request, views::View};
use egui::{Popup, Ui};
use ro_documents::OpenDocument;
use ro_i18n::Language;
use ro_pdf_view::FitMode;
use ro_shell::{Command, Tab};
use ro_view_kit::{Icon, icon_button, illustrated, toggle_button};

pub(super) fn reserve(width: f32, view: Option<&View>) -> f32 {
    let base: f32 = match view {
        None => return 0.,
        Some(View::Pdf(..)) => {
            if width < 510. {
                320.
            } else {
                405.
            }
        }
        Some(View::Slides(_)) => {
            if width < 560. {
                278.
            } else {
                440.
            }
        }
        Some(View::Markdown(_) | View::Latex(..)) => 365.,
        Some(View::Writer(_)) => 245.,
        _ => 310.,
    };
    (base + if width >= 790. { 174. } else { 0. }).min(width - 74.)
}

fn current(tab: &Tab, view: Option<&View>) -> (f32, bool) {
    let fitted = match view {
        Some(View::Slides(slides)) if slides.is_sorting() => return (slides.sorter_zoom(), false),
        Some(View::Pdf(v, _)) => v.fitted_zoom(),
        Some(View::Writer(v)) => v.fitted_zoom(),
        Some(View::Sheets(v)) => v.fitted_zoom(),
        _ => None,
    };
    (fitted.unwrap_or(tab.zoom()), fitted.is_some())
}

pub(super) fn show(
    ui: &mut Ui,
    tab: &Tab,
    view: Option<&View>,
    l: Language,
    width: f32,
    out: &mut Vec<Request>,
) {
    let (zoom, auto) = current(tab, view);
    let mac = ui.ctx().os().is_mac();
    let title = |command| hint(&command, l, mac);
    if let Some(View::Slides(slides)) = view {
        let fit = if slides.is_sorting() {
            l.pick("Сбросить масштаб сортировщика", "Reset sorter zoom")
        } else {
            l.pick("Вписать слайд в окно", "Fit slide to window")
        };
        if icon_button(ui, Icon::FitPage, fit, true).clicked() {
            out.push(Command::ZoomReset.into());
        }
    }
    let percent = if zoom < 0.005 {
        "< 1 %".to_string()
    } else {
        format!("{} %", (zoom * 100.).round())
    };
    // Ширина «25 %» и «400 %» различается. Иначе при перетаскивании
    // шкала уезжает из-под указателя вместе с соседними кнопками.
    let button = ui
        .add_sized([64., 26.], egui::Button::new(percent).truncate())
        .on_hover_text(l.pick("Масштаб", "Zoom"));
    Popup::menu(&button)
        .id(button.id.with(tab.id()))
        .show(|ui| {
            ui.set_width(228.);
            let mut menu = |ui: &mut Ui| {
                if let Some(View::Pdf(pdf, _)) = view {
                    pdf_menu(ui, tab, pdf, l, out);
                }
                percent_menu(ui, zoom, auto, out);
            };
            let height = ui.ctx().content_rect().height();
            if height < 540. && matches!(view, Some(View::Pdf(..))) {
                egui::ScrollArea::vertical()
                    .max_height((height - 76.).max(128.))
                    .show(ui, menu);
            } else {
                menu(ui);
            }
        });
    if icon_button(ui, Icon::Plus, &title(Command::ZoomIn), zoom < 4.).clicked() {
        out.push(Command::ZoomIn.into());
    }
    if width >= 790. {
        // Включая границы и SetValue в AccessKit, все значения в процентах.
        let mut value = zoom.clamp(0.25, 4.) * 100.;
        let slider = egui::Slider::new(&mut value, 25.0..=400.0)
            .logarithmic(true)
            .show_value(false);
        let response = ui.add(slider);
        let name = l.pick("Масштаб документа", "Document zoom");
        response.widget_info(|| egui::WidgetInfo::slider(true, f64::from(value), name));
        if response.on_hover_text(name).changed() {
            out.push(Request::Zoom(value / 100.));
        }
    }
    if icon_button(ui, Icon::Minus, &title(Command::ZoomOut), zoom > 0.25).clicked() {
        out.push(Command::ZoomOut.into());
    }
    match view {
        Some(View::Pdf(pdf, _)) => {
            let active = pdf.fit_mode();
            for (mode, icon, name) in [
                (
                    FitMode::Page,
                    Icon::FitPage,
                    l.pick("Страница целиком", "Fit page"),
                ),
                (
                    FitMode::Width,
                    Icon::FitWidth,
                    l.pick("По ширине страницы", "Fit width"),
                ),
            ] {
                if toggle_button(ui, icon, name, active == Some(mode)).clicked() {
                    out.push(Request::FitPdf(mode));
                }
            }
            if width >= 510.
                && icon_button(
                    ui,
                    Icon::ArrowLeft,
                    l.pick("Предыдущий вид", "Previous view"),
                    pdf.has_previous_view(),
                )
                .clicked()
            {
                out.push(Request::PreviousPdfView);
            }
            if width >= 445. {
                measure::toggle(ui, tab, l);
            }
            ocr::show(ui, tab, l, out);
        }
        Some(View::Slides(_)) => {
            slides::show(ui, tab, view, l, out);
            if width >= 560. {
                measure::toggle(ui, tab, l);
            }
        }
        Some(View::Writer(v)) => {
            for (width, icon, label) in [
                (false, Icon::FitPage, l.pick("Страница целиком", "Fit page")),
                (
                    true,
                    Icon::FitWidth,
                    l.pick("По ширине страницы", "Fit width"),
                ),
            ] {
                if toggle_button(ui, icon, label, v.fits_width() == Some(width)).clicked() {
                    out.push(Request::WriterFit { width });
                }
            }
            measure::toggle(ui, tab, l);
        }
        Some(View::Sheets(v)) => {
            if icon_button(
                ui,
                Icon::FitPage,
                l.pick("Вписать выделенный диапазон", "Zoom to selection"),
                true,
            )
            .clicked()
            {
                out.push(Request::FitCells);
            }
            if toggle_button(
                ui,
                Icon::Function,
                l.pick("Строка формул", "Formula bar"),
                !v.hide_formula_bar,
            )
            .clicked()
            {
                out.push(Request::FormulaBar);
            }
            measure::toggle(ui, tab, l);
        }
        Some(View::Markdown(v)) => {
            if matches!(&tab.document,OpenDocument::Markdown(doc) if !matches!(doc.session.model().syntax(),ro_markdown::Syntax::Code(_)))
            {
                let mut mode = v.mode;
                crate::toolbar::modes::markdown(ui, l, &mut mode, false);
                if mode != v.mode {
                    out.push(Request::MarkdownMode(mode));
                }
            }
            measure::toggle(ui, tab, l);
        }
        Some(View::Latex(v, _)) => {
            let mut mode = v.mode;
            crate::toolbar::modes::latex(ui, l, &mut mode, false);
            if mode != v.mode {
                out.push(Request::LatexMode(mode));
            }
            measure::toggle(ui, tab, l);
        }
        None => measure::toggle(ui, tab, l),
    }
}

fn percent_menu(ui: &mut Ui, current: f32, auto: bool, out: &mut Vec<Request>) {
    let mut value = (f64::from(current) * 100.).clamp(25., 400.);
    let field = ui.add(
        egui::DragValue::new(&mut value)
            .range(25.0..=400.0)
            .suffix(" %")
            .update_while_editing(false)
            .max_decimals(1)
            .custom_parser(|s| {
                s.trim()
                    .trim_end_matches('%')
                    .trim()
                    .replace(',', ".")
                    .parse()
                    .ok()
            }),
    );
    if field.changed() && !field.dragged() || field.drag_stopped() {
        out.push(Request::Zoom(value as f32 / 100.));
        ui.close();
    }
    ui.separator();
    for row in [[0.25, 0.5, 0.75], [1., 1.25, 1.5], [2., 3., 4.0_f32]] {
        ui.horizontal(|ui| {
            let width = (ui.available_width() - 2. * ui.spacing().item_spacing.x) / 3.;
            for zoom in row {
                let name = format!("{} %", (zoom * 100.).round());
                let selected = !auto && (current - zoom).abs() < 0.005;
                if ui
                    .add_sized([width, 25.], egui::Button::selectable(selected, name))
                    .clicked()
                {
                    out.push(Request::Zoom(zoom));
                    ui.close();
                }
            }
        });
    }
}

fn pdf_menu(
    ui: &mut Ui,
    tab: &Tab,
    pdf: &ro_pdf_view::PdfView,
    l: Language,
    out: &mut Vec<Request>,
) {
    let region = matches!(&tab.document,OpenDocument::Pdf(opened) if opened.session.selection().region.is_some());
    for (mode, icon, name) in [
        (
            FitMode::Page,
            Icon::FitPage,
            l.pick("Страница целиком", "Fit page"),
        ),
        (
            FitMode::Width,
            Icon::FitWidth,
            l.pick("По ширине страницы", "Fit width"),
        ),
        (
            FitMode::Height,
            Icon::FitHeight,
            l.pick("По высоте страницы", "Fit height"),
        ),
        (
            FitMode::Content,
            Icon::Crop,
            l.pick("По содержимому", "Fit content"),
        ),
        (
            FitMode::Region,
            Icon::Frame,
            l.pick("По выделенной области", "Zoom to selection"),
        ),
    ] {
        let active = pdf.fit_mode() == Some(mode);
        let r = ui.add_enabled(
            mode != FitMode::Region || region || active,
            illustrated(icon, name).selected(active),
        );
        if r.on_disabled_hover_text(l.pick(
            "Сначала выделите область на странице",
            "Select an area on the page first",
        ))
        .clicked()
        {
            out.push(Request::FitPdf(mode));
            ui.close();
        }
    }
    ui.separator();
    for (icon, name, on, action) in [
        (
            Icon::Search,
            l.pick("Лупа", "Magnifier"),
            pdf.magnifier,
            Request::Magnifier,
        ),
        (
            Icon::SplitView,
            l.pick("Разделить окно", "Split view"),
            pdf.is_split(),
            Request::ComparePages,
        ),
    ] {
        if ui.add(illustrated(icon, name).selected(on)).clicked() {
            out.push(action);
            ui.close();
        }
    }
    ui.separator();
}
