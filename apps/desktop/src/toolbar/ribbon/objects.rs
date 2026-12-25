//! Вкладка выделенного объекта. Операции те же, что в инспекторе.
use super::{
    Tools,
    controls::{group, tile},
};
use crate::{
    inspector::{self, chart, chart_table, slides, text},
    request::Request,
};
use egui::Ui;
use ro_documents::OpenDocument;
use ro_i18n::Language;
use ro_sheets::charts::{Chart, ChartChange, ChartKind, Scheme};
use ro_shell::{
    Action,
    actions::{ChartAction, FigureAction, SlideAction},
};
use ro_slides::{Order, ShapeKind};
use ro_view_kit::{Icon, Kit, illustrated};
use ro_writer::LayoutEdit;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Kind {
    Picture,
    Chart,
    Shape,
    Diagram,
}

impl Kind {
    pub(super) fn title(self, l: Language) -> &'static str {
        match self {
            Self::Picture => l.pick("Формат рисунка", "Picture Format"),
            Self::Chart => l.pick("Конструктор диаграмм", "Chart Design"),
            Self::Shape => l.pick("Формат фигуры", "Shape Format"),
            Self::Diagram => l.pick("Конструктор SmartArt", "SmartArt Design"),
        }
    }
}

pub(super) fn selected(document: &OpenDocument) -> Option<Kind> {
    match document {
        OpenDocument::Writer(own) => {
            let (doc, s) = (own.session.model(), own.session.selection());
            if doc.chart(s).is_some() {
                Some(Kind::Chart)
            } else if let Some(shape) = doc.shape(s) {
                Some(if shape.art.diagram().is_some() {
                    Kind::Diagram
                } else {
                    Kind::Shape
                })
            } else {
                doc.picture_look(s).map(|_| Kind::Picture)
            }
        }
        OpenDocument::Slides(own) => {
            let s = own.session.selection();
            if !s.others.is_empty() || s.text.is_some() {
                return None;
            }
            let item = own
                .session
                .model()
                .slide(s.slide)
                .ok()?
                .shape(s.shape?)
                .ok()?;
            match item.kind {
                ShapeKind::Picture if item.track.is_none() => Some(Kind::Picture),
                ShapeKind::Chart if item.chart.is_some() => Some(Kind::Chart),
                ShapeKind::Figure | ShapeKind::Line => Some(Kind::Shape),
                ShapeKind::Diagram if item.diagram.is_some() => Some(Kind::Diagram),
                _ => None,
            }
        }
        _ => None,
    }
}

pub(super) fn show(ui: &mut Ui, kit: &Kit, t: &mut Tools<'_>, kind: Kind) {
    let l = kit.language;
    let size = l.pick("Размер и положение", "Size and Position");
    let crop = l.pick("Обрезать", "Crop");
    let rotate = l.pick("Повернуть вправо", "Rotate Right");
    let styles = l.pick("Стили", "Styles");
    let enabled = t.document.read_only().is_none();
    match t.document {
        OpenDocument::Writer(own) => {
            let session = &own.session;
            let (doc, s) = (session.model(), session.selection());
            ui.push_id(s.head.paragraph.0, |ui| {
                if let Some(item) = doc.chart(s) {
                    design(ui, kit, t, &item.look, item.source.is_some());
                }
                if let Some(shape) = doc.shape(s) {
                    group(ui, styles, |ui| {
                        t.menu_tile(ui, Icon::Shapes, kind.title(l), |ui, t| {
                            text::shape_fields(ui, kit, doc, shape, t.output)
                        })
                    });
                }
                group(ui, l.pick("Упорядочить", "Arrange"), |ui| {
                    if let Some(look) = doc.picture_look(s) {
                        t.menu_tile(ui, Icon::Crop, crop, |ui, t| {
                            if let Some(sides) =
                                inspector::crop::show(ui, l, look.shown_crop(), true)
                            {
                                t.output.push(Request::Commit(Action::Layout(
                                    LayoutEdit::CropImage(sides),
                                )));
                            }
                        });
                        if tile(ui, Icon::Turn, rotate, enabled).clicked() {
                            let angle = (look.rotation / 60000) as i32;
                            t.output
                                .push(Request::Commit(Action::Layout(LayoutEdit::TurnImage(
                                    (angle + 45) / 90 * 90 + 90,
                                ))));
                        }
                    }
                    t.menu_tile(ui, Icon::Frame, size, |ui, t| {
                        text::picture::show(ui, l, session, t.output)
                    });
                });
            });
        }
        OpenDocument::Slides(own) => {
            let (deck, s) = (own.session.model(), own.session.selection());
            let Ok(page) = deck.slide(s.slide) else {
                return;
            };
            let Some(item) = s.shape.and_then(|id| page.shape(id).ok()) else {
                return;
            };
            ui.push_id((page.id.0, item.id.0), |ui| {
                if let Some(chart) = &item.chart {
                    design(ui, kit, t, chart, item.chart_source.is_some());
                } else if let Some(diagram) = &item.diagram {
                    group(ui, styles, |ui| {
                        t.menu_tile(ui, Icon::Shapes, kind.title(l), |ui, t| {
                            if let Some(change) =
                                inspector::diagram::show(ui, kit, &deck.theme(page), diagram)
                            {
                                t.output.push(Request::Commit(Action::Figure(
                                    FigureAction::Change(Box::new(change)),
                                )));
                            }
                        })
                    });
                } else {
                    group(ui, styles, |ui| {
                        t.menu_tile(
                            ui,
                            Icon::Paint,
                            l.pick("Контур и эффекты", "Outline and Effects"),
                            |ui, t| slides::style(ui, l, &deck.theme(page), item, t.output),
                        )
                    });
                }
                group(ui, l.pick("Упорядочить", "Arrange"), |ui| {
                    t.menu_tile(
                        ui,
                        Icon::Layers,
                        l.pick("Порядок", "Order"),
                        |ui, t| {
                            for (order, title) in [
                                (Order::Front, l.pick("На передний план", "Bring to Front")),
                                (
                                    Order::Forward,
                                    l.pick("Переместить вперёд", "Bring Forward"),
                                ),
                                (
                                    Order::Backward,
                                    l.pick("Переместить назад", "Send Backward"),
                                ),
                                (Order::Back, l.pick("На задний план", "Send to Back")),
                            ] {
                                if ui
                                    .add(illustrated(crate::bar::symbol::order(order), title))
                                    .clicked()
                                {
                                    t.output
                                        .push(Request::Commit(SlideAction::Order(order).into()));
                                    ui.close();
                                }
                            }
                        },
                    );
                    if tile(ui, Icon::Turn, rotate, enabled).clicked() {
                        let mut frame = item.frame;
                        frame.rotation = (frame.rotation.rem_euclid(21600000) + 5400000) % 21600000;
                        t.output.push(Request::Commit(Action::SetFrame(frame)));
                    }
                });
                group(ui, l.pick("Размер", "Size"), |ui| {
                    if kind == Kind::Picture {
                        t.menu_tile(ui, Icon::Crop, crop, |ui, t| {
                            slides::crop(ui, l, item, t.output)
                        });
                    }
                    t.menu_tile(ui, Icon::Frame, size, |ui, t| {
                        slides::frame::show(ui, l, item.frame, t.output)
                    });
                });
            });
        }
        _ => {}
    }
}

fn design(ui: &mut Ui, kit: &Kit, t: &mut Tools<'_>, item: &Chart, editable: bool) {
    let l = kit.language;
    if !editable {
        ui.weak(l.pick("Данные связаны с другим файлом", "Externally linked data"));
        return;
    }
    let apply = |t: &mut Tools<'_>, edit| {
        t.output
            .push(Request::Commit(Action::Chart(ChartAction::Look(Box::new(
                edit,
            )))))
    };
    group(
        ui,
        l.pick("Стили диаграмм", "Chart Styles"),
        |ui| {
            t.menu_tile(
                ui,
                Icon::Chart,
                l.pick("Изменить тип диаграммы", "Change Chart Type"),
                |ui, t| {
                    for kind in ChartKind::ALL {
                        let button =
                            illustrated(chart::kind_icon(kind), chart::kind_title(kind, l));
                        if ui.add(button.selected(kind == item.kind)).clicked() {
                            if kind != item.kind {
                                apply(
                                    t,
                                    ChartChange {
                                        kind: Some(kind),
                                        ..Default::default()
                                    },
                                );
                            }
                            ui.close();
                        }
                    }
                },
            );
            t.menu_tile(
                ui,
                Icon::Paint,
                l.pick("Изменить цвета", "Change Colors"),
                |ui, t| {
                    ui.horizontal_wrapped(|ui| {
                        for scheme in Scheme::ALL {
                            if chart::palette(ui, item, scheme, l) {
                                apply(
                                    t,
                                    ChartChange {
                                        scheme: Some(scheme),
                                        ..Default::default()
                                    },
                                );
                                ui.close();
                            }
                        }
                    });
                },
            );
            t.menu_tile(
                ui,
                Icon::Plus,
                l.pick("Добавить элемент диаграммы", "Add Chart Element"),
                |ui, t| {
                    if let Some(change) = chart::show(ui, kit, item) {
                        apply(t, change);
                    }
                },
            );
        },
    );
    group(ui, l.pick("Данные", "Data"), |ui| {
        t.menu_tile(
            ui,
            Icon::Table,
            l.pick("Изменить данные", "Edit Data"),
            |ui, t| {
                if let Some(data) = chart_table::show(ui, kit, item) {
                    t.output
                        .push(Request::Commit(Action::Chart(ChartAction::Table(
                            data, None,
                        ))));
                }
            },
        );
    });
}
