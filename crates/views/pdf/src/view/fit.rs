//! Подгонка листа и переходы между масштабами. Все координаты документа в пунктах.
use super::{GAP, Page, PdfSession, PdfView, Place, Rect, SCREEN_PER_POINT};
use egui::{ScrollArea, Ui, Vec2, vec2};
use std::time::{Duration, Instant};

#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash)]
pub enum FitMode {
    Page,
    Width,
    Height,
    Content,
    Region,
}

#[derive(Clone, Copy)]
struct Position {
    page: usize,
    local: Vec2,
    screen: Vec2,
}

#[derive(Clone, Copy)]
struct Snapshot {
    mode: Option<FitMode>,
    manual: f32,
    center: Position,
    viewport: egui::Rect,
    place: Place,
    region: Option<(usize, Rect)>,
}

#[derive(Default)]
pub(super) struct Fit {
    mode: Option<FitMode>,
    zoom: Option<f32>,
    region: Option<(usize, Rect)>,
    layout: Option<(usize, Vec2, Rect, FitMode)>,
    last: Option<Snapshot>,
    previous: Option<Snapshot>,
    pin: Option<Position>,
    pub(super) cursor: Option<egui::Pos2>,
    last_pinch: Option<Instant>,
    reset: bool,
    resume: Option<usize>,
}

impl Place {
    pub(super) fn scale_for(self, page: &Page) -> f32 {
        let Some(height) = self.fit_height else {
            return self.scale;
        };
        let available = (vec2(self.width, height) - Vec2::splat(2. * GAP)).max(Vec2::splat(1.));
        (available / vec2(page.width, page.height)).min_elem()
    }
}

impl Snapshot {
    /// В режиме целой страницы высота окна отведена каждому листу
    /// вместе с его полями, даже если на листе много свободного места.
    fn fitted_page(self, at: egui::Pos2) -> Option<usize> {
        let height = self.place.fit_height?;
        Some(((at.y - self.place.origin.y) / height) as usize)
    }
}

impl PdfView {
    /// Если лист крупнее окна, начинаем с верхнего левого края. Маленький
    /// центрируем, чтобы при следующем запуске не перейти на соседний.
    pub fn resume_at(&mut self, page: usize) {
        self.fit.resume = Some(page);
    }

    pub fn toggle_fit_page(&mut self) {
        self.set_fit_mode((self.fit_mode() != Some(FitMode::Page)).then_some(FitMode::Page));
    }

    pub fn fit_mode(&self) -> Option<FitMode> {
        self.fit.mode
    }
    pub fn fitted_zoom(&self) -> Option<f32> {
        self.fit.zoom
    }

    /// После подгонки соседний лист может иметь другой масштаб.
    pub fn fitted_zoom_at(&self, session: &PdfSession, cursor: Option<egui::Pos2>) -> Option<f32> {
        if self.fit.mode == Some(FitMode::Page)
            && let Some(last) = self.fit.last
            && let Some(at) = cursor.filter(|p| last.viewport.contains(*p))
            && let Some(index) = last.fitted_page(at)
            && let Some(page) = session.model().pages.get(index)
        {
            return Some(last.place.scale_for(page) / SCREEN_PER_POINT);
        }
        self.fitted_zoom()
    }

    pub fn has_previous_view(&self) -> bool {
        self.fit.previous.is_some()
    }

    pub fn set_fit_mode(&mut self, mode: Option<FitMode>) {
        self.fit.last_pinch = None;
        self.fit.previous = self.fit.last;
        self.fit.mode = mode;
        self.fit.zoom = mode.map(|_| 1.);
        self.fit.region = None;
        self.fit.pin = None;
        self.fit.cursor = None;
        self.fit.reset = true;
    }

    pub fn previous_view(&mut self) -> Option<f32> {
        let prev = self.fit.previous?;
        self.set_fit_mode(prev.mode);
        self.fit.region = prev.region;
        self.fit.pin = Some(prev.center);
        Some(prev.manual)
    }

    /// Привязывает ручное увеличение к точке под указателем либо к центру.
    pub fn manual_zoom(&mut self, cursor: Option<egui::Pos2>) {
        let Some(last) = self.fit.last else {
            self.set_fit_mode(None);
            return;
        };
        let cursor = cursor.filter(|p| last.viewport.contains(*p));
        // Между событиями щипка бывают кадры без ввода, например при
        // готовности растра. Они не должны дробить один шаг возврата.
        let now = Instant::now();
        let continues = self
            .fit
            .last_pinch
            .is_some_and(|time| now.duration_since(time) < Duration::from_millis(250));
        if !continues || cursor.is_none() {
            self.set_fit_mode(None);
        }
        self.fit.last_pinch = cursor.map(|_| now);
        self.fit.pin = Some(last.center);
        self.fit.cursor = cursor;
    }

    pub(super) fn resize_panel(&mut self) {
        self.fit.reset = true;
        self.fit.pin = self.fit.last.map(|s| s.center);
    }

    fn ink(&mut self, page: &Page) -> Rect {
        let bounds = page.bounds();
        let image = self.raster.as_mut().and_then(|r| {
            let k = r.key(page)?;
            r.ink(k)
        });
        let mut ink = image;
        for rect in page
            .text
            .iter()
            .filter(|t| !t.is_blank())
            .map(|t| t.rect)
            .chain(page.annotations.iter().map(|a| a.rect))
            .chain(page.widgets.iter().filter(|w| w.is_shown).map(|w| w.rect))
        {
            if let Some(rect) = rect.intersection(&bounds) {
                ink = Some(ink.map_or(rect, |a| a.union(&rect)));
            }
        }
        let Some(r) = ink else { return bounds };
        Rect::new(r.x - 5., r.y - 5., r.width + 10., r.height + 10.)
            .intersection(&bounds)
            .unwrap_or(bounds)
    }

    pub(super) fn update_zoom(
        &mut self,
        ui: &Ui,
        session: &PdfSession,
        place: Place,
        view: egui::Rect,
        manual: f32,
    ) {
        let Some(page) = session.model().pages.get(self.current) else {
            return;
        };
        let scale = place.scale_for(page);
        if let Some(zoom) = &mut self.fit.zoom
            && *zoom != scale / SCREEN_PER_POINT
        {
            *zoom = scale / SCREEN_PER_POINT;
            ui.ctx().request_repaint();
        }
        let area = self.area(session.model(), place, self.current);
        let center = Position {
            page: self.current,
            local: (view.center() - area.min) / scale,
            screen: view.size() * 0.5,
        };
        self.fit.last = Some(Snapshot {
            mode: self.fit.mode,
            manual,
            center,
            viewport: view,
            place,
            region: self.fit.region,
        });
    }

    /// Для подгонки по ширине, высоте и области сохраняется непрерывное полотно.
    /// При показе целого листа на каждый отведена одна высота окна.
    pub(super) fn canvas(
        &mut self,
        session: &PdfSession,
        viewport: Vec2,
        manual: f32,
    ) -> (ScrollArea, Vec2, f32) {
        let pages = &session.model().pages;
        let selection = *session.selection();
        let current = self.current.min(pages.len().saturating_sub(1));
        // Указатель и центр могут находиться на разных листах. Зазоры
        // между ними не масштабируются, а в режиме «Страница целиком»
        // у каждого листа может быть свой масштаб.
        if let Some(at) = self.fit.cursor.take()
            && let Some(last) = self.fit.last
            && let Some((page, _)) =
                self.locate(session.model(), last.place, at, last.fitted_page(at))
        {
            // Поля и зазоры не масштабируются. Удерживаем ближайший край листа.
            let rect = self.area(session.model(), last.place, page);
            let edge = rect.clamp(at);
            self.fit.pin = Some(Position {
                page,
                local: (edge - rect.min) / last.place.scale_for(&pages[page]),
                screen: edge - last.viewport.min,
            });
        }
        if let Some(n) = self.fit.resume.take()
            && let Some(page) = pages.get(n)
        {
            self.fit.pin = Some(Position {
                page: n,
                local: (vec2(page.width, page.height) * 0.5).min(
                    (viewport * 0.5 - Vec2::splat(GAP)).max(Vec2::ZERO)
                        / (manual * SCREEN_PER_POINT),
                ),
                screen: viewport * 0.5,
            });
            self.seen = Some(selection);
        }
        let pin = self
            .fit
            .pin
            .take()
            .filter(|pin| pin.page < pages.len())
            .map(|mut pin| {
                if let Some(last) = self.fit.last
                    && last.viewport.size() != viewport
                {
                    pin.screen = viewport * 0.5;
                }
                pin
            });
        let target = if let Some(pin) = pin {
            pin.page
        } else if let Some((n, _)) = self.travel.aim {
            n
        } else if self.seen != Some(selection) && self.pen.is_none() {
            selection.page
        } else {
            current
        };
        let target = target.min(pages.len().saturating_sub(1));
        let reset = std::mem::take(&mut self.fit.reset);
        let mut scale = manual * SCREEN_PER_POINT;
        let mut focus = None;
        if let Some(mode) = self.fit.mode
            && let Some(page) = pages.get(target)
        {
            let bounds = page.bounds();
            let rect = match mode {
                FitMode::Content => self.ink(page),
                FitMode::Region => {
                    if let Some(rect) = selection.region
                        && selection.page == target
                    {
                        self.fit.region = Some((target, rect));
                    }
                    self.fit
                        .region
                        .filter(|(n, _)| *n == target)
                        .and_then(|(_, r)| r.intersection(&bounds))
                        .unwrap_or(bounds)
                }
                _ => bounds,
            };
            let layout = (target, viewport, rect, mode);
            let jump =
                self.seen != Some(selection) && self.pen.is_none() || self.travel.aim.is_some();
            // Переход через середину экрана при прокрутке не равен
            // команде перехода на начало листа (особенно при движении вверх).
            let scrolled = !reset
                && !jump
                && self.fit.layout.is_some_and(|(n, size, _, old)| {
                    n != target && size == viewport && old == mode
                });
            let changed = reset || self.fit.layout != Some(layout);
            self.fit.layout = Some(layout);
            if mode == FitMode::Page {
                let mut area = ScrollArea::vertical();
                // Прокрутка колесом не должна примагничивать соседний лист.
                if reset
                    || jump
                    || self
                        .fit
                        .last
                        .is_some_and(|s| s.center.screen != viewport * 0.5)
                {
                    let mut y = target as f32 * viewport.y;
                    if let Some(pin) = pin {
                        let place = Place {
                            origin: egui::Pos2::ZERO,
                            width: viewport.x,
                            scale,
                            fit_height: Some(viewport.y),
                        };
                        y = self.area(session.model(), place, target).top()
                            + pin.local.y * place.scale_for(page)
                            - pin.screen.y;
                    }
                    area = area
                        .vertical_scroll_offset(y.clamp(0., viewport.y * (pages.len() - 1) as f32));
                    self.seen = Some(selection);
                    self.travel.aim = None;
                }
                return (
                    area,
                    vec2(viewport.x, viewport.y * pages.len() as f32),
                    scale,
                );
            }
            let room = (viewport - Vec2::splat(2. * GAP)).max(Vec2::splat(1.));
            let x = room.x / rect.width.max(0.01);
            let y = room.y / rect.height.max(0.01);
            scale = match mode {
                FitMode::Width => x,
                FitMode::Height => y,
                _ => x.min(y),
            }
            .min(32. * SCREEN_PER_POINT);
            if scrolled && matches!(mode, FitMode::Width | FitMode::Height) {
                // На листах разной ширины сохраняем точку под центром окна.
                if let Some(last) = self.fit.last.filter(|s| s.center.page == target)
                    && self.fit.zoom != Some(scale / SCREEN_PER_POINT)
                {
                    focus = Some(last.center);
                }
            } else if changed || jump {
                let mut center = vec2(rect.x + rect.width * 0.5, rect.y + rect.height * 0.5);
                if mode == FitMode::Width && rect.height * scale > room.y {
                    center.y = room.y * 0.5 / scale;
                }
                if let Some((_, Some(point))) = self.travel.aim.take() {
                    center = vec2(point.x, point.y);
                } else if jump
                    && let Some(r) = selection.region
                    && mode != FitMode::Content
                {
                    center = vec2(r.x + r.width * 0.5, r.y + r.height * 0.5);
                }
                focus = Some(Position {
                    page: target,
                    local: center,
                    screen: viewport * 0.5,
                });
                self.seen = Some(selection);
            }
        } else {
            self.fit.layout = None;
        }
        let widest = pages.iter().map(|p| p.width).fold(1., f32::max);
        let total = self.tops.last().copied().unwrap_or(0.) * scale;
        let size = vec2(
            widest * scale + 2. * GAP,
            total + GAP * (pages.len() as f32 + 1.),
        )
        .max(viewport);
        let mut area = ScrollArea::both();
        if let Some(page) = pages.get(target) {
            if reset && focus.is_none() && pin.is_none() {
                focus = Some(Position {
                    page: target,
                    local: vec2(
                        page.width * 0.5,
                        (page.height * 0.5).min((viewport.y * 0.5 - GAP) / scale),
                    ),
                    screen: viewport * 0.5,
                });
            }
            if let Some(pos) = pin.or(focus) {
                let place = Place {
                    origin: egui::Pos2::ZERO,
                    width: size.x,
                    scale,
                    fit_height: None,
                };
                let origin = self.area(session.model(), place, target).min.to_vec2();
                let offset =
                    (origin + pos.local * scale - pos.screen).clamp(Vec2::ZERO, size - viewport);
                area = area.scroll_offset(offset);
            }
        }
        (area, size, scale)
    }
}
