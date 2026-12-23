//! То, что на странице вокруг ячеек: колонтитулы, буквы столбцов и номера
//! строк.

use egui::text::{LayoutJob, TextFormat};
use egui::{Align, Color32, FontId, Rect, Stroke, StrokeKind, Ui, pos2, vec2};
use ro_calc::{SheetId, column_name};
use ro_sheets::{BandFields, BandRun, Workbook, band_sections};

use ro_view_kit::Kit;

use super::{Piece, SheetPages};

/// Что подставляется в колонтитулы, кроме имени листа.
#[derive(Debug, Clone, Default)]
pub struct SheetNames {
    pub file: String,
    pub folder: String,
    pub date: String,
    pub time: String,
    /// Номер страницы с единицы и сколько их всего.
    pub page: usize,
    pub pages: usize,
}

const LINE: Stroke = Stroke {
    width: 0.5,
    color: Color32::GRAY,
};

impl SheetPages {
    /// Подписи слева и сверху от части страницы, если она стоит у края.
    pub(super) fn paint_headings(&self, ui: &Ui, piece: &Piece) {
        let size = self.headings();
        let font = FontId::proportional((9.0 * self.scale).max(1.0));
        let put = |rect: Rect, clip: Rect, text: String| {
            let painter = ui.painter_at(clip.expand(0.5));
            painter.rect_stroke(rect, 0.0, LINE, StrokeKind::Middle);
            let center = rect.center();
            painter.text(
                center,
                egui::Align2::CENTER_CENTER,
                text,
                font.clone(),
                Color32::BLACK,
            );
        };
        let corner = piece.rect.min;
        let mut first = self.first_piece(piece);
        if std::mem::take(&mut first.1) {
            let top = corner.y - size.y;
            let clip = Rect::from_min_size(pos2(corner.x, top), vec2(piece.rect.width(), size.y));
            let axis = &self.view.columns.axis;
            let mut column = axis.at(piece.across.0 + 0.01);
            while column < axis.count() && axis.start(column) < piece.across.1 - 0.01 {
                let (start, width) = (axis.start(column), axis.size(column));
                if width > 0.0 {
                    let left = corner.x + (start - piece.across.0) as f32;
                    let rect = Rect::from_min_size(pos2(left, top), vec2(width as f32, size.y));
                    put(rect, clip, column_name(column));
                }
                column += 1;
            }
        }
        if first.0 {
            let left = corner.x - size.x;
            let clip = Rect::from_min_size(pos2(left, corner.y), vec2(size.x, piece.rect.height()));
            let axis = &self.view.rows.axis;
            let mut row = axis.at(piece.down.0 + 0.01);
            while row < axis.count() && axis.start(row) < piece.down.1 - 0.01 {
                let (start, height) = (axis.start(row), axis.size(row));
                if height > 0.0 {
                    let top = corner.y + (start - piece.down.0) as f32;
                    let rect = Rect::from_min_size(pos2(left, top), vec2(size.x, height as f32));
                    put(rect, clip, (row + 1).to_string());
                }
                row += 1;
            }
        }
    }

    /// Стоит ли часть у левого и у верхнего края: между повторяемыми
    /// заголовками и текстом подписей нет.
    fn first_piece(&self, piece: &Piece) -> (bool, bool) {
        let is_title = |title: Option<(f64, f64)>, own: (f64, f64)| title == Some(own);
        let has_before = |title: Option<(f64, f64)>, own: (f64, f64)| {
            title.is_some_and(|title| title.1 <= own.0 + 0.01)
        };
        let is_first = |title, own| is_title(title, own) || !has_before(title, own);
        (
            is_first(self.titles.0, piece.across),
            is_first(self.titles.1, piece.down),
        )
    }

    pub(super) fn paint_bands(
        &self,
        ui: &Ui,
        kit: &mut Kit,
        (book, sheet): (&Workbook, SheetId),
        names: &SheetNames,
    ) {
        let setup = &self.setup;
        let title = book.book.sheet(sheet).map(|sheet| sheet.name.clone());
        let fields = BandFields {
            page: names.page,
            pages: names.pages,
            sheet: title.unwrap_or_default(),
            file: names.file.clone(),
            folder: names.folder.clone(),
            date: names.date.clone(),
            time: names.time.clone(),
        };
        let (width, height) = setup.size();
        let [left, right, .., header, footer] = setup.margins.map(|inches| inches * 72.0);
        let (left, right) = (left as f32, (width - right) as f32);
        for (code, is_top) in [(&setup.header, true), (&setup.footer, false)] {
            if code.is_empty() {
                continue;
            }
            let sections = band_sections(code, &fields);
            for (runs, side) in sections.iter().zip([Align::Min, Align::Center, Align::Max]) {
                if runs.is_empty() {
                    continue;
                }
                let galley = ui
                    .painter()
                    .layout_job(job(ui, kit, runs, (side, right - left)));
                let x = match side {
                    Align::Min => left,
                    Align::Center => (left + right) / 2.0,
                    Align::Max => right,
                };
                let y = match is_top {
                    true => header as f32,
                    false => (height - footer) as f32 - galley.size().y,
                };
                ui.painter().galley(pos2(x, y), galley, Color32::BLACK);
            }
        }
    }
}

fn job(ui: &Ui, kit: &mut Kit, runs: &[BandRun], (side, width): (Align, f32)) -> LayoutJob {
    let mut job = LayoutJob {
        halign: side,
        ..LayoutJob::default()
    };
    job.wrap.max_width = width;
    for run in runs {
        let [red, green, blue] = run.color.unwrap_or_default();
        let color = Color32::from_rgb(red, green, blue);
        let underline = match run.is_underlined {
            true => Stroke::new(0.7, color),
            false => Stroke::NONE,
        };
        let face = kit.fonts.face(ui.ctx(), None, run.is_bold, run.is_italic);
        let format = TextFormat {
            font_id: FontId::new(run.size as f32, face.family),
            coords: face.coords,
            color,
            italics: face.slant,
            underline,
            ..TextFormat::default()
        };
        job.append(&run.text, 0.0, format);
    }
    job
}
