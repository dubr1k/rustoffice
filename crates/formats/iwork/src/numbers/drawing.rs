//! Объекты поверх листа.

use std::sync::Arc;

use ro_charts::Chart;
use ro_codecs::raster;
use ro_comments::free_id;
use ro_figures::{Art, Figure, Frame, Part, TURN};
use ro_ledger::Sheet;
use ro_sheets::{
    ChartAnchor, ChartId, ChartObject, FigureId, PictureData, PictureId, Placement, SheetComment,
    SheetFigure, SheetPicture,
};

use super::words;
use crate::chart;
use crate::draw::{self, Item, Kind, Picture, Place};
use crate::file::File;
use crate::lost::Loss;
use crate::paint::Keeper;
use crate::remarks;
use crate::text::Texts;

/// Объекты одного листа. `origin` — точка полотна, которая стала углом листа.
pub struct Drawing<'a, 'k> {
    pub file: &'a File,
    pub texts: &'k mut Texts<'a>,
    pub keeper: &'k mut dyn Keeper,
    pub origin: (f64, f64),
    /// Номер листа: из него складываются имена рисунков.
    pub index: usize,
}

/// Поворот в долях, которыми его считает DrawingML.
fn turn(place: &Place) -> i64 {
    (place.turn / 360.0 * TURN as f64).round() as i64
}

fn name(kind: &str, count: usize) -> String {
    format!("{kind} {}", count + 1)
}

impl Drawing<'_, '_> {
    fn anchor(&self, sheet: &Sheet, place: &Place) -> ChartAnchor {
        // Повёрнутую фигуру задаёт её рамка до поворота, как и в Excel.
        ChartAnchor::Sized {
            from: sheet.corner(place.x - self.origin.0, place.y - self.origin.1),
            width: place.width.clamp(0.0, 20_000.0),
            height: place.height.clamp(0.0, 20_000.0),
        }
    }

    pub fn put(&mut self, sheet: &mut Sheet, item: &Item) {
        match &item.kind {
            Kind::Figure(own) => {
                let figure = self.figure(own, &item.place);
                self.art(sheet, item, Art::Figure(Box::new(figure)));
            }
            Kind::Picture(own) => self.picture(sheet, item, own),
            Kind::Movie(own) => {
                self.keeper.lose(Loss::Media);
                if let Some(data) = own.poster {
                    let picture = Picture {
                        data,
                        ..Picture::default()
                    };
                    self.picture(sheet, item, &picture);
                }
            }
            Kind::Group(items) => self.group(sheet, item, items),
            Kind::Chart(id) => {
                if let Some(chart) = chart::read(self.file, *id, self.keeper) {
                    self.chart(sheet, item, chart);
                }
            }
            Kind::Remark(id) => self.remark(sheet, item, *id),
            // Таблицы стали листами раньше. Внутри группы их не бывает.
            Kind::Table(_) => {}
        }
        if item.link.is_some() {
            self.keeper.lose(Loss::Links);
        }
    }

    fn figure(&mut self, own: &draw::Figure, place: &Place) -> Figure {
        let body = own.body.as_ref();
        Figure {
            geometry: own.geometry.clone(),
            look: own.look.clone(),
            rotation: turn(place),
            flips: place.flips,
            is_line: own.is_line,
            is_text_box: own.is_text_box,
            body: body.map(|body| words::body(self.file, self.texts, body)),
        }
    }

    fn art(&self, sheet: &mut Sheet, item: &Item, art: Art) {
        let anchor = self.anchor(sheet, &item.place);
        let figures = &mut sheet.extras.figures;
        figures.push(SheetFigure {
            id: FigureId::default(),
            name: name("Shape", figures.len()),
            description: item.description.clone(),
            anchor,
            placement: Placement::Move,
            art,
            origin: None,
        });
    }

    fn picture(&self, sheet: &mut Sheet, item: &Item, own: &Picture) {
        let data = self.file.data(own.data);
        // Лист принимает только эти два формата.
        let kind = data.and_then(raster::sniff);
        let kind = kind.filter(|own| matches!(*own, "png" | "jpeg"));
        let (Some(data), Some(extension)) = (data, kind) else {
            return;
        };
        let anchor = self.anchor(sheet, &item.place);
        let pictures = &mut sheet.extras.pictures;
        let number = pictures.len() + 1;
        pictures.push(SheetPicture {
            id: PictureId::default(),
            name: name("Picture", pictures.len()),
            description: item.description.clone(),
            anchor,
            placement: Placement::Move,
            crop: [own.crop.left, own.crop.top, own.crop.right, own.crop.bottom],
            rotation: turn(&item.place),
            flips: item.place.flips,
            resource: format!("new/{}-{number}.{extension}", self.index + 1),
            data: Some(PictureData(Arc::from(data))),
            origin: None,
        });
    }

    fn chart(&self, sheet: &mut Sheet, item: &Item, chart: Chart) {
        let anchor = self.anchor(sheet, &item.place);
        let charts = &mut sheet.extras.charts;
        charts.push(ChartObject {
            id: ChartId::default(),
            name: name("Chart", charts.len()),
            anchor,
            placement: Placement::Move,
            chart,
            pivot: None,
            origin: None,
            place: None,
        });
    }

    /// Примечание полотна встаёт в ячейку под собой.
    fn remark(&mut self, sheet: &mut Sheet, item: &Item, id: u64) {
        let ChartAnchor::Sized { from, .. } = self.anchor(sheet, &item.place) else {
            return;
        };
        let comments = &mut sheet.extras.comments;
        let mut next = free_id(comments.iter().map(|own| &own.thread), &(0..u32::MAX)).0;
        // У ячейки бывает одно обсуждение.
        if comments.iter().any(|own| own.cell == from.cell) {
            return self.keeper.lose(Loss::Objects);
        }
        let thread = remarks::thread(self.file, id, &mut next);
        comments.extend(thread.map(|thread| SheetComment {
            cell: from.cell,
            thread,
            is_note: false,
        }));
    }

    /// Фигуры группы остаются вместе. Рисунки и диаграммы на листе живут
    /// отдельно и встают на свои места.
    fn group(&mut self, sheet: &mut Sheet, item: &Item, items: &[Item]) {
        let whole = item.place;
        let mut parts = Vec::new();
        self.parts(items, &whole, (0.0, 0.0), sheet, &mut parts);
        if parts.is_empty() {
            return;
        }
        let rotation = turn(&whole);
        if rotation != 0 || whole.flips != (false, false) {
            let frame = Frame {
                x: 0.0,
                y: 0.0,
                width: whole.width,
                height: whole.height,
            };
            for part in &mut parts {
                part.turn(&frame, rotation, whole.flips);
            }
        }
        // Место части записано в долях рамки группы.
        let (width, height) = (whole.width.max(0.01), whole.height.max(0.01));
        for part in &mut parts {
            let own = &mut part.frame;
            (own.x, own.width) = (own.x / width, own.width / width);
            (own.y, own.height) = (own.y / height, own.height / height);
        }
        self.art(sheet, item, Art::Group(parts));
    }

    fn parts(
        &mut self,
        items: &[Item],
        whole: &Place,
        start: (f64, f64),
        sheet: &mut Sheet,
        parts: &mut Vec<Part>,
    ) {
        for item in items {
            let place = Place {
                x: item.place.x + start.0,
                y: item.place.y + start.1,
                ..item.place
            };
            match &item.kind {
                Kind::Figure(own) => parts.push(Part {
                    frame: Frame {
                        x: place.x,
                        y: place.y,
                        width: place.width,
                        height: place.height,
                    },
                    figure: self.figure(own, &place),
                }),
                Kind::Group(inner) => {
                    let first = parts.len();
                    self.parts(inner, whole, (place.x, place.y), sheet, parts);
                    let rotation = turn(&place);
                    if rotation == 0 && place.flips == (false, false) {
                        continue;
                    }
                    let frame = Frame {
                        x: place.x,
                        y: place.y,
                        width: place.width,
                        height: place.height,
                    };
                    for part in &mut parts[first..] {
                        part.turn(&frame, rotation, place.flips);
                    }
                }
                _ => {
                    let own = Item {
                        place: Place {
                            x: whole.x + place.x,
                            y: whole.y + place.y,
                            ..place
                        },
                        ..item.clone()
                    };
                    self.put(sheet, &own);
                }
            }
        }
    }
}
