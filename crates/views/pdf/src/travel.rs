//! Переходы по ссылкам и закладкам и возврат назад.

use egui::{Ui, pos2, vec2};
use ro_i18n::{Language, tr};
use ro_pdf::{Destination, Document, Link, LinkTarget, PdfSession, Point, Selection};

use crate::view::PdfView;

/// Сколько мест помнит возврат.
const MAX_TRAIL: usize = 100;

#[derive(Default)]
pub(crate) struct Travel {
    /// Место, к которому прокрутит следующий кадр.
    pub aim: Option<(usize, Option<Point>)>,
    /// Страница и высота на ней у верхнего края окна.
    pub here: (usize, f32),
    trail: Vec<Destination>,
}

impl PdfView {
    /// Показывает место документа и запоминает прежнее.
    pub fn go_to(&mut self, session: &mut PdfSession, place: &Destination) {
        let model = session.model();
        let Some(found) = model.locate(place) else {
            return;
        };
        let (page, y) = self.travel.here;
        if let Some(page) = model.pages.get(page) {
            if self.travel.trail.len() >= MAX_TRAIL {
                self.travel.trail.remove(0);
            }
            let point = Point { x: 0.0, y };
            self.travel.trail.push(Destination::new(page, Some(point)));
        }
        self.aim(session, found);
    }

    pub fn can_return(&self) -> bool {
        !self.travel.trail.is_empty()
    }

    /// Возвращается туда, откуда перешли в последний раз.
    pub fn go_back(&mut self, session: &mut PdfSession) {
        while let Some(place) = self.travel.trail.pop() {
            if let Some(found) = session.model().locate(&place) {
                self.aim(session, found);
                return;
            }
        }
    }

    fn aim(&mut self, session: &mut PdfSession, found: (usize, Option<Point>)) {
        session.select(Selection {
            page: found.0,
            ..Selection::default()
        });
        self.travel.aim = Some(found);
    }

    /// Прокручивает к месту перехода. `area` — страница на экране.
    pub(crate) fn arrive(&mut self, ui: &Ui, area: egui::Rect, scale: f32, point: Option<Point>) {
        let y = area.top() + point.map_or(0.0, |point| point.y * scale);
        let left = area.left() + point.map_or(0.0, |point| point.x * scale);
        // По ширине окно двигается, только если место не видно.
        let clip = ui.clip_rect();
        let x = if clip.x_range().contains(left) {
            clip.left()
        } else {
            left
        };
        let place = egui::Rect::from_min_size(pos2(x, y - 14.0), vec2(1.0, 1.0));
        ui.scroll_to_rect(place, Some(egui::Align::Min));
    }
}

/// Подпись ссылки под указателем.
pub(crate) fn hint(model: &Document, link: &Link, language: Language) -> String {
    let nowhere = || {
        let text = language.pick("Ссылка никуда не ведёт", "The link leads nowhere");
        text.to_owned()
    };
    match &link.target {
        Some(LinkTarget::Place(place)) => match model.locate(place) {
            Some((page, _)) => {
                let number = page + 1;
                tr!(language, "Страница {number}", "Page {number}")
            }
            None => nowhere(),
        },
        Some(LinkTarget::Web(address)) => address.clone(),
        Some(LinkTarget::Blocked) => {
            let text = language.pick("Действие не выполняется", "The action is not run");
            text.to_owned()
        }
        None => nowhere(),
    }
}
