//! Параметры отдельной копии PDF. Миниатюра в координатах видимого листа.
mod book;
mod perspective;
mod preview;

use crate::request::Request;
use egui::{ComboBox, DragValue, Ui};
use ro_export::PdfProcess;
use ro_i18n::Language;
use ro_pdf::PdfSession;
use ro_pdf_view::PdfView;
use ro_session::DocumentId;
use ro_view_kit::{Icon, illustrated};

const MM: f32 = 25.4 / 72.;

#[derive(Default, PartialEq, Eq, Clone, Copy)]
enum Mode {
    #[default]
    Crop,
    Size,
    Split,
    Color,
    Mono,
    Deskew,
    Perspective,
    Book,
    Clean,
    Compress,
}

impl Mode {
    fn name(self, l: Language) -> &'static str {
        match self {
            Self::Crop => l.pick("Обрезать страницы", "Crop pages"),
            Self::Size => l.pick("Изменить размер листа", "Resize pages"),
            Self::Split => l.pick("Разделить разворот", "Split spread"),
            Self::Color => l.pick("Улучшить цветной скан", "Enhance colour scan"),
            Self::Mono => l.pick("Чёрно-белый скан", "Black and white"),
            Self::Deskew => l.pick("Выровнять строки скана", "Deskew scan"),
            Self::Perspective => l.pick("Исправить перспективу", "Correct perspective"),
            Self::Book => l.pick("Выпрямить у корешка", "Correct book curvature"),
            Self::Clean => l.pick("Очистить поля скана", "Clean scan margins"),
            Self::Compress => l.pick("Сжать скан в JPEG", "Compress scan to JPEG"),
        }
    }
}

#[derive(Default)]
pub(super) struct Processing {
    place: Option<(DocumentId, usize, usize)>,
    first: usize,
    last: usize,
    mode: Mode,
    sides: [f32; 4],
    anchor: Option<egui::Pos2>,
    corners: perspective::Corners,
    book: book::Book,
    size: [f32; 2],
    split: f32,
    quality: u8,
}

impl Processing {
    pub(super) fn show(
        &mut self,
        ui: &mut Ui,
        l: Language,
        session: &PdfSession,
        view: &mut PdfView,
        out: &mut Vec<Request>,
    ) {
        let selected = session.selection().pages();
        let count = session.model().pages.len();
        let Some(page) = session.model().pages.get(selected.start) else {
            return;
        };
        let place = (session.id(), selected.start, selected.end);
        if self.place.map(|v| v.0) != Some(session.id()) {
            *self = Self {
                sides: [5.; 4],
                size: [210., 297.],
                split: 50.,
                quality: 75,
                ..Self::default()
            };
        }
        if self.place != Some(place) {
            self.anchor = None;
            self.corners = Default::default();
            self.book = Default::default();
            self.place = Some(place);
            self.first = selected.start + 1;
            self.last = selected.end;
        }
        self.first = self.first.clamp(1, count);
        self.last = self.last.clamp(1, count);
        ui.push_id(("pdf process", session.id()), |ui| {
            ui.collapsing(
                l.pick("Страницы и сканы", "Pages and scans"),
                |ui| {
                    ComboBox::from_id_salt("process")
                        .height(340.)
                        .selected_text(self.mode.name(l))
                        .show_ui(ui, |ui| {
                            for mode in [
                                Mode::Crop,
                                Mode::Size,
                                Mode::Split,
                                Mode::Color,
                                Mode::Mono,
                                Mode::Deskew,
                                Mode::Perspective,
                                Mode::Book,
                                Mode::Clean,
                                Mode::Compress,
                            ] {
                                ui.selectable_value(&mut self.mode, mode, mode.name(l));
                            }
                        });
                    ui.horizontal_wrapped(|ui| {
                        if ui.button(l.pick("Текущая", "Current")).clicked() {
                            self.first = selected.start + 1;
                            self.last = self.first;
                        }
                        if selected.len() > 1
                            && ui.button(l.pick("Выбранные", "Selected")).clicked()
                        {
                            self.first = selected.start + 1;
                            self.last = selected.end;
                        }
                        if ui.button(l.pick("Все", "All")).clicked() {
                            self.first = 1;
                            self.last = count;
                        }
                    });
                    ui.horizontal_wrapped(|ui| {
                        let name = ui.label(l.pick("С", "From"));
                        ui.add(DragValue::new(&mut self.first).range(1..=count))
                            .labelled_by(name.id);
                        let name = ui.label(l.pick("по", "to"));
                        ui.add(DragValue::new(&mut self.last).range(1..=count))
                            .labelled_by(name.id);
                    });
                    if !matches!(self.mode, Mode::Crop | Mode::Size) {
                        ui.weak(l.pick(
                            "Только сканы на весь лист без текста и пометок.",
                            "Full-page scans without text or annotations only.",
                        ));
                    }
                    let mut valid = self.first <= self.last && !session.model().is_signed;
                    if matches!(
                        self.mode,
                        Mode::Crop | Mode::Clean | Mode::Split | Mode::Perspective | Mode::Book
                    ) {
                        self.preview(ui, view, page, l);
                    }
                    let action = match self.mode {
                        Mode::Crop | Mode::Clean => {
                            if let Some(area) = session.selection().region
                                && ui
                                    .add(illustrated(
                                        Icon::Frame,
                                        l.pick("По выделенной области", "Use selected area"),
                                    ))
                                    .clicked()
                            {
                                self.sides = [
                                    area.x,
                                    area.y,
                                    page.width - area.right(),
                                    page.height - area.bottom(),
                                ]
                                .map(|v| v.max(0.) * MM);
                            }
                            let names = [
                                l.pick("Слева", "Left"),
                                l.pick("Сверху", "Top"),
                                l.pick("Справа", "Right"),
                                l.pick("Снизу", "Bottom"),
                            ];
                            dimensions(ui, l, &names, &mut self.sides, 0.);
                            let [left, top, right, bottom] = self.sides;
                            valid &= self.sides.iter().any(|v| *v > 0.)
                                && left + right < page.width * MM
                                && top + bottom < page.height * MM;
                            if self.mode == Mode::Crop {
                                PdfProcess::Crop(self.sides)
                            } else {
                                ui.weak(l.pick(
                                    "Поля за рамкой будут закрашены белым.",
                                    "Margins outside the frame will be painted white.",
                                ));
                                PdfProcess::Clean(self.sides)
                            }
                        }
                        Mode::Size => {
                            ui.horizontal_wrapped(|ui| {
                                for (name, size) in [
                                    ("A3", [297., 420.]),
                                    ("A4", [210., 297.]),
                                    ("A5", [148., 210.]),
                                    ("Letter", [215.9, 279.4]),
                                ] {
                                    if ui.button(name).clicked() {
                                        self.size = size;
                                    }
                                }
                                if ui
                                    .button(l.pick("Поменять стороны", "Swap sides"))
                                    .clicked()
                                {
                                    self.size.swap(0, 1);
                                }
                            });
                            dimensions(
                                ui,
                                l,
                                &[l.pick("Ширина", "Width"), l.pick("Высота", "Height")],
                                &mut self.size,
                                1.,
                            );
                            ui.weak(l.pick(
                                "Вписать по центру с сохранением пропорций.",
                                "Centre on the new page and keep proportions.",
                            ));
                            PdfProcess::Size(self.size)
                        }
                        Mode::Split => {
                            ui.add(
                                egui::Slider::new(&mut self.split, 1.0..=99.0)
                                    .suffix("%")
                                    .text(l.pick("Слева", "Left")),
                            );
                            PdfProcess::Split(self.split)
                        }
                        Mode::Color => PdfProcess::Color,
                        Mode::Mono => PdfProcess::Mono,
                        Mode::Perspective => {
                            let action = self.corners.edit(ui, l);
                            valid &= action.validate().is_ok() && self.corners.changed();
                            action
                        }
                        Mode::Book => {
                            let action = self.book.edit(ui, l);
                            valid &= action.validate().is_ok();
                            action
                        }
                        Mode::Deskew => {
                            ui.weak(l.pick(
                                "Автоматически исправить наклон до 5°.",
                                "Automatically correct skew up to 5°.",
                            ));
                            PdfProcess::Deskew
                        }
                        Mode::Compress => {
                            ui.add(
                                egui::Slider::new(&mut self.quality, 1..=100)
                                    .text(l.pick("Качество", "Quality")),
                            );
                            ui.weak(l.pick(
                                "Сжатие JPEG снижает детализацию.",
                                "JPEG compression loses detail.",
                            ));
                            PdfProcess::Compress(self.quality)
                        }
                    };
                    if self.mode == Mode::Crop {
                        ui.weak(l.pick(
                            "Содержимое за рамкой останется в файле.",
                            "Content outside the frame stays in the file.",
                        ));
                    }
                    ui.weak(l.pick(
                        "Остальные страницы сохранятся без изменений.",
                        "Other pages will remain unchanged.",
                    ));
                    if ui
                        .add_enabled(
                            valid,
                            illustrated(
                                Icon::Save,
                                l.pick("Сохранить копию PDF…", "Save PDF copy…"),
                            ),
                        )
                        .clicked()
                        && let Ok(pages) = format!("{}-{}", self.first, self.last).parse()
                    {
                        out.push(Request::ProcessPdf(action, pages));
                    }
                },
            );
        });
    }
}

fn dimensions(ui: &mut Ui, l: Language, names: &[&str], values: &mut [f32], min: f32) {
    egui::Grid::new("dimensions").num_columns(2).show(ui, |ui| {
        for (name, value) in names.iter().zip(values) {
            let label = ui.label(*name);
            ui.add(
                DragValue::new(value)
                    .speed(0.1)
                    .range(min..=5080.)
                    .suffix(l.pick(" мм", " mm")),
            )
            .labelled_by(label.id);
            ui.end_row();
        }
    });
}
