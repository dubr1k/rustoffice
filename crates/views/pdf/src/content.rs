//! Правка самой страницы: рамки строк и изображений, выбор и набор текста
//! поверх строки.

use std::ops::Range;

use egui::{Color32, FontId, Key, Margin, Painter, Rect, Stroke, StrokeKind, Ui, Vec2, vec2};
use ro_i18n::{Language, tr};
use ro_pdf::{AnnotationKind, Document, Page, Part, PdfSession, Point, Selection};
use ro_view_kit::Kit;

use crate::form::Spot;

/// Новый текст строки: страница, номер и текст.
#[derive(Debug, Clone, PartialEq)]
pub struct Typed {
    pub page: usize,
    pub line: usize,
    pub text: String,
}

/// Набираемый текст строки. В документ он входит, когда поле теряет фокус.
struct Entry {
    page: usize,
    line: usize,
    text: String,
    is_started: bool,
    /// Поле нарисовали в этом кадре.
    is_seen: bool,
}

/// Состояние правки содержимого.
#[derive(Default)]
pub(crate) struct Content {
    pub is_on: bool,
    entry: Option<Entry>,
    typed: Option<Typed>,
}

impl Content {
    /// Текст, набранный в этом кадре.
    pub fn finish(&mut self, model: &Document) -> Option<Typed> {
        // Страницу прокрутили, поле больше не увидит потерю фокуса.
        if self.entry.as_ref().is_some_and(|entry| !entry.is_seen) {
            self.commit(model);
        }
        if let Some(entry) = &mut self.entry {
            entry.is_seen = false;
        }
        self.typed.take()
    }

    pub fn stop(&mut self, model: &Document) {
        self.commit(model);
        self.is_on = false;
    }

    fn commit(&mut self, model: &Document) {
        let Some(entry) = self.entry.take() else {
            return;
        };
        let known = model.pages.get(entry.page);
        let known = known.and_then(|page| page.text.get(entry.line));
        if known.is_some_and(|line| line.text.trim() != entry.text.trim()) {
            self.typed = Some(Typed {
                page: entry.page,
                line: entry.line,
                text: entry.text,
            });
        }
    }

    /// Начинает набор поверх выбранной строки.
    pub fn open(&mut self, session: &PdfSession) {
        let selection = session.selection();
        let page = session.model().pages.get(selection.page);
        let Some((page, Part::Line(line))) = page.zip(selection.part) else {
            return;
        };
        let Some(fragment) = page.text.get(line).filter(|line| !line.is_blank()) else {
            return;
        };
        self.commit(session.model());
        self.entry = Some(Entry {
            page: selection.page,
            line,
            text: fragment.text.trim().to_owned(),
            is_started: false,
            is_seen: true,
        });
    }

    /// Рамки всех частей страницы и поле набора.
    pub fn show(&mut self, ui: &mut Ui, kit: &Kit, session: &PdfSession, spot: Spot) {
        let page = &session.model().pages[spot.page];
        let painter = ui
            .painter()
            .with_clip_rect(spot.area.intersect(ui.clip_rect()));
        let thin = Stroke::new(1.0, kit.colors.focus.gamma_multiply(0.45));
        for part in parts(page) {
            if let Some(rect) = page.part_rect(part) {
                outline(&painter, spot.place(&rect), thin);
            }
        }
        self.field(ui, kit, session, spot);
    }

    fn field(&mut self, ui: &mut Ui, kit: &Kit, session: &PdfSession, spot: Spot) {
        let model = session.model();
        let Some(entry) = self.entry.as_mut().filter(|entry| entry.page == spot.page) else {
            return;
        };
        let line = model.pages[spot.page].text.get(entry.line);
        let Some(line) = line.filter(|line| !line.is_blank()) else {
            // Строку успели удалить или вернуть отменой.
            self.entry = None;
            return;
        };
        entry.is_seen = true;
        let rect = spot.place(&line.rect);
        let size = line.size() * spot.scale;
        // Длинный текст виден целиком, повёрнутая строка набирается обычной.
        let room = (spot.area.right() - rect.left()).max(120.0);
        let wide = (rect.width() * 1.5).max(rect.width() + 80.0).min(room);
        let rect = match line.is_upright() {
            true => Rect::from_center_size(rect.center(), vec2(240.0, size.max(20.0))),
            false => Rect::from_min_size(rect.min, vec2(wide, rect.height().max(18.0))),
        };
        let painter = ui.painter();
        painter.rect_filled(rect, 0.0, Color32::WHITE);
        let focus = Stroke::new(2.0, kit.colors.focus);
        painter.rect_stroke(rect, 0.0, focus, StrokeKind::Outside);
        let id = ui.scope_id().with(("page line", entry.page, entry.line));
        let edit = ro_view_kit::singleline(&mut entry.text)
            .id(id)
            .font(FontId::proportional((size * 0.85).max(8.0)))
            .text_color(Color32::BLACK)
            .frame(egui::Frame::NONE)
            .margin(Margin::ZERO)
            .min_size(rect.size());
        let response = ui.put(rect, edit);
        let text = entry.text.clone();
        let name = kit.language.pick("Строка страницы", "Page line");
        response.widget_info(|| {
            let mut info = egui::WidgetInfo::text_edit(true, &text, &text, name);
            info.label = Some(name.to_owned());
            info
        });
        if !std::mem::replace(&mut entry.is_started, true) {
            response.request_focus();
            ui.scroll_to_rect(rect.expand2(Vec2::splat(24.0)), None);
            return;
        }
        if response.lost_focus() {
            match ui.input(|input| input.key_pressed(Key::Escape)) {
                true => self.entry = None,
                false => self.commit(model),
            }
        }
    }
}

/// Части страницы: сначала строки, затем изображения.
fn parts(page: &Page) -> impl Iterator<Item = Part> {
    let lines = page.text.iter().enumerate();
    let lines = lines.filter(|(_, line)| !line.is_blank());
    let images = page.shown_images().map(|(index, _)| Part::Image(index));
    lines.map(|(index, _)| Part::Line(index)).chain(images)
}

/// Соседняя часть для клавиши Tab. С последней выбор переходит на следующую
/// страницу из видимых.
pub(crate) fn next(session: &PdfSession, back: bool, visible: Range<usize>) -> Option<Selection> {
    let selection = session.selection();
    let pages = session.model().pages.iter().enumerate();
    let all = pages.filter(|(index, _)| visible.contains(index) || *index == selection.page);
    let all = all.flat_map(|(index, page)| parts(page).map(move |part| (index, part)));
    let all: Vec<(usize, Part)> = all.collect();
    let known = selection.part.map(|part| (selection.page, part));
    let place = known.and_then(|known| all.iter().position(|one| *one == known));
    let next = match (place, back) {
        (None, false) => 0,
        (None, true) => all.len().checked_sub(1)?,
        (Some(at), false) => (at + 1) % all.len(),
        (Some(at), true) => (at + all.len() - 1) % all.len(),
    };
    let (page, part) = *all.get(next)?;
    Some(chosen(page, Some(part)))
}

pub(crate) fn chosen(page: usize, part: Option<Part>) -> Selection {
    Selection {
        page,
        part,
        ..Selection::default()
    }
}

/// Название выбранной части для программы чтения с экрана.
pub(crate) fn title(page: &Page, part: Part, language: Language) -> Option<String> {
    Some(match part {
        Part::Line(line) => {
            let text = page.text.get(line)?.text.trim();
            tr!(language, "Строка страницы: {text}", "Page line: {text}")
        }
        Part::Image(image) => {
            let number = image + 1;
            tr!(
                language,
                "Изображение страницы {number}",
                "Page image {number}"
            )
        }
    })
}

/// При чтении над изображением могут быть ссылка, поле формы или текст.
/// Сначала проверяем рамки изображений, не обходя строки на каждом движении мыши.
pub(crate) fn image_at(sheet: &Page, point: Point) -> Option<Part> {
    if !sheet.shown_images().any(|(_, rect)| rect.contains(point))
        || sheet.link_at(point).is_some()
        || sheet
            .widgets
            .iter()
            .any(|field| field.is_shown && field.rect.contains(point))
    {
        return None;
    }
    sheet
        .part_at(point)
        .filter(|part| matches!(part, Part::Image(_)))
}

/// Вставленная картинка остаётся доступна поверх содержимого и в режиме правки.
pub(crate) fn pick(sheet: &Page, page: usize, point: Point) -> Selection {
    if let Some(mark) = sheet.annotation_at(point)
        && mark.kind == AnnotationKind::Stamp
    {
        return Selection {
            page,
            annotation: Some(mark.id),
            ..Selection::default()
        };
    }
    chosen(page, sheet.part_at(point))
}

pub(crate) fn outline(painter: &Painter, rect: Rect, line: Stroke) {
    painter.rect_stroke(rect, 0.0, line, StrokeKind::Outside);
}
