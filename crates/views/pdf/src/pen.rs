//! Рисование пером: указатель оставляет линию, а не выделяет область.

use egui::{Event, Pos2, Response, Ui};
use ro_pdf::{AnnotationId, Ink, PdfSession, Point};

/// Линии, между которыми прошло меньше этого, — одна пометка.
const PAUSE: f64 = 1.5;

/// Перо и линия, которую сейчас ведут.
#[derive(Debug, Clone, PartialEq)]
pub struct Pen {
    erasing: bool,
    pub(crate) target: Option<(usize, AnnotationId)>,
    pub color: [u8; 3],
    /// Толщина в пунктах.
    pub width: f32,
    pub opacity: u8,
    pub(crate) line: Option<(usize, Vec<Point>)>,
    /// Когда закончена прошлая линия.
    last: Option<f64>,
}

impl Default for Pen {
    fn default() -> Self {
        Self {
            erasing: false,
            target: None,
            color: [31, 95, 196],
            width: 1.5,
            opacity: 100,
            line: None,
            last: None,
        }
    }
}

/// Законченная линия. В документ её записывает окно.
#[derive(Debug, Clone, PartialEq)]
pub struct Drawn {
    pub page: usize,
    pub ink: Ink,
    pub color: [u8; 3],
    /// Продолжает ли линия выбранный рисунок.
    pub is_more: bool,
}

impl Pen {
    pub fn erasing(&self) -> bool {
        self.erasing
    }

    /// Смена инструмента завершает группу штрихов.
    pub fn set_eraser(&mut self, enabled: bool) {
        self.erasing = enabled;
        self.target = None;
        self.last = None;
        self.line = None;
    }

    /// Ведёт линию за указателем. `locate` переводит место на экране в точку
    /// страницы, номер страницы у линии не меняется.
    pub(crate) fn follow(
        &mut self,
        ui: &Ui,
        response: &Response,
        session: &PdfSession,
        locate: &dyn Fn(Pos2, Option<usize>) -> Option<(usize, Point)>,
    ) -> Option<Drawn> {
        let (is_pressed, is_down, now) = ui.input(|input| {
            let pointer = &input.pointer;
            (
                pointer.primary_pressed(),
                pointer.primary_down(),
                input.time,
            )
        });
        if is_pressed && response.is_pointer_button_down_on() {
            response.request_focus();
            let start = response.interact_pointer_pos();
            let start = start.and_then(|at| locate(at, None));
            let start = start.filter(|(page, point)| {
                let sheet = session.model().pages.get(*page);
                sheet.is_some_and(|sheet| sheet.bounds().contains(*point))
            });
            self.line = start.map(|(page, point)| (page, vec![point]));
        }
        let (page, points) = self.line.as_mut()?;
        // За кадр указатель проходит несколько мест, нужны все.
        ui.input(|input| {
            for event in &input.events {
                if let Event::PointerMoved(at) = event
                    && let Some((_, point)) = locate(*at, Some(*page))
                    && points.last() != Some(&point)
                {
                    points.push(point);
                }
            }
        });
        if is_down {
            ui.ctx().request_repaint();
            return None;
        }
        let (page, points) = self.line.take()?;
        let selection = session.selection();
        let is_soon = self.last.is_some_and(|last| now - last < PAUSE);
        self.last = Some(now);
        Some(Drawn {
            page,
            ink: Ink {
                opacity: self.opacity,
                ..Ink::stroke(&points, self.width)
            },
            color: self.color,
            is_more: is_soon && selection.page == page && selection.annotation.is_some(),
        })
    }
}
