//! Показ диаграммы Mermaid. Ссылки и сценарии из записи не выполняются.

mod figure;
mod line;

use std::collections::HashMap;
use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};

use egui::accesskit::Role;
use egui::text::LayoutJob;
use egui::{Align, Color32, Context, FontId, Rect, Response, Sense, TextFormat, Ui, WidgetInfo};
use egui::{Pos2, pos2, vec2};
use ro_diagrams_layout::{Anchor, Item, Scene, layout};
use ro_view_kit::{Colors, Kit};

/// Кегль подписей при масштабе 100 %.
const SIZE: f32 = 13.0;
/// Сколько диаграмм держать готовыми.
const MOST: usize = 64;

struct Entry {
    /// `None` — запись не поддержана.
    scene: Option<Scene>,
    used: u64,
}

/// Готовые диаграммы открытого документа.
#[derive(Default)]
pub struct Diagrams {
    entries: HashMap<u64, Entry>,
    turn: u64,
}

impl Diagrams {
    /// Рисует диаграмму не шире строки. `None` — такую запись показать нельзя.
    pub fn show(
        &mut self,
        ui: &mut Ui,
        kit: &mut Kit,
        source: &str,
        zoom: f32,
    ) -> Option<Response> {
        let scene = self.scene(ui.ctx(), kit, source)?;
        let room = ui.available_width();
        let scale = zoom.min(room / scene.width.max(1.0));
        let size = vec2(room, scene.height * scale);
        let (rect, response) = ui.allocate_exact_size(size, Sense::hover());
        response.widget_info(|| WidgetInfo::labeled(Role::Image, true, spoken(scene)));
        if ui.is_rect_visible(rect) {
            let left = rect.center().x - scene.width * scale / 2.0;
            let mut artist = Artist {
                ui,
                kit,
                origin: pos2(left, rect.top()),
                scale,
            };
            for item in &scene.items {
                artist.item(item);
            }
        }
        Some(response)
    }

    fn scene(&mut self, ctx: &Context, kit: &mut Kit, source: &str) -> Option<&Scene> {
        let mut hasher = DefaultHasher::new();
        source.hash(&mut hasher);
        let key = hasher.finish();
        self.turn += 1;
        if !self.entries.contains_key(&key) {
            self.tidy();
        }
        let entry = self.entries.entry(key).or_insert_with(|| {
            let mut measure = |text: &str| {
                let job = job(ctx, kit, text, SIZE, Color32::BLACK, false);
                let size = ctx.fonts_mut(|fonts| fonts.layout_job(job)).size();
                (size.x, size.y)
            };
            let diagram = ro_diagrams::parse(source);
            Entry {
                scene: diagram.and_then(|diagram| layout(&diagram, &mut measure)),
                used: 0,
            }
        });
        entry.used = self.turn;
        entry.scene.as_ref()
    }

    /// Оставляет половину диаграмм: те, что показаны последними.
    fn tidy(&mut self) {
        if self.entries.len() < MOST {
            return;
        }
        let mut used: Vec<u64> = self.entries.values().map(|entry| entry.used).collect();
        used.sort_unstable();
        let least = used[used.len() / 2];
        self.entries.retain(|_, entry| entry.used >= least);
    }
}

/// Подписи диаграммы для чтения вслух.
fn spoken(scene: &Scene) -> String {
    let texts = scene.items.iter().filter_map(|item| match item {
        Item::Text { text, .. } => Some(text.replace('\n', " ")),
        _ => None,
    });
    let texts: Vec<String> = texts.take(40).collect();
    texts.join(", ")
}

fn job(
    ctx: &Context,
    kit: &mut Kit,
    text: &str,
    size: f32,
    color: Color32,
    is_bold: bool,
) -> LayoutJob {
    let face = kit.fonts.face(ctx, None, is_bold, false);
    let format = TextFormat {
        coords: face.coords,
        ..TextFormat::simple(FontId::new(size, face.family), color)
    };
    LayoutJob::single_section(text.to_owned(), format)
}

struct Artist<'a> {
    ui: &'a Ui,
    kit: &'a mut Kit,
    origin: Pos2,
    /// Точек экрана в единице диаграммы.
    scale: f32,
}

impl Artist<'_> {
    fn place(&self, (x, y): (f32, f32)) -> Pos2 {
        self.origin + vec2(x, y) * self.scale
    }

    fn rect(&self, rect: &ro_diagrams_layout::Rect) -> Rect {
        let size = vec2(rect.width, rect.height) * self.scale;
        Rect::from_min_size(self.place((rect.left, rect.top)), size)
    }

    fn item(&mut self, item: &Item) {
        let colors = self.kit.colors;
        match item {
            Item::Shape {
                outline,
                rect,
                paint,
            } => {
                let rect = self.rect(rect);
                figure::shape(self.ui.painter(), *outline, rect, *paint, &colors);
            }
            Item::Line {
                points,
                stroke,
                tail,
                head,
            } => {
                let points: Vec<Pos2> = points.iter().map(|at| self.place(*at)).collect();
                let look = line::Look {
                    stroke: *stroke,
                    color: colors.weak,
                    paper: colors.surface,
                    scale: self.scale,
                };
                line::paint(self.ui.painter(), &points, (*tail, *head), look);
            }
            Item::Text {
                text,
                at,
                anchor,
                is_bold,
                is_covering,
            } => {
                let at = self.place(*at);
                let mut job = job(
                    self.ui.ctx(),
                    self.kit,
                    text,
                    SIZE * self.scale,
                    colors.text,
                    *is_bold,
                );
                if *anchor == Anchor::Center {
                    job.halign = Align::Center;
                }
                let painter = self.ui.painter();
                let galley = painter.layout_job(job);
                let corner = pos2(at.x, at.y - galley.size().y / 2.0);
                if *is_covering {
                    let room = galley.rect.translate(corner.to_vec2()).expand(2.0);
                    painter.rect_filled(room, 2.0, colors.surface.gamma_multiply(0.9));
                }
                painter.galley(corner, galley, colors.text);
            }
            Item::Sector {
                center,
                radius,
                from,
                to,
                index,
            } => {
                let center = self.place(*center);
                let radius = radius * self.scale;
                let color = series(*index, &colors);
                let painter = self.ui.painter();
                figure::sector(painter, center, radius, (*from, *to), color, colors.surface);
            }
        }
    }
}

/// Цвет доли круга. Соседние доли различаются в обеих темах.
fn series(index: usize, colors: &Colors) -> Color32 {
    const HUES: [[u8; 3]; 8] = [
        [0x4C, 0x8B, 0xE0],
        [0xF0, 0x9A, 0x3E],
        [0x5D, 0xB0, 0x75],
        [0xD9, 0x6A, 0x6A],
        [0x9A, 0x7F, 0xD1],
        [0x4F, 0xB3, 0xBF],
        [0xD6, 0xB9, 0x3C],
        [0x9B, 0x9F, 0xA6],
    ];
    let own = ro_view_kit::rgb(HUES[index % HUES.len()]);
    // После восьми долей цвета повторяются бледнее.
    let round = (index / HUES.len()).min(3) as f32;
    mix(own, colors.surface, round * 0.22)
}

/// Цвет между двумя непрозрачными.
fn mix(from: Color32, to: Color32, share: f32) -> Color32 {
    let part = |a: u8, b: u8| (f32::from(a) + (f32::from(b) - f32::from(a)) * share).round() as u8;
    Color32::from_rgb(
        part(from.r(), to.r()),
        part(from.g(), to.g()),
        part(from.b(), to.b()),
    )
}
