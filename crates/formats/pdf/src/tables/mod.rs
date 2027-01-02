//! Таблицы страниц PDF значениями: их читает запрос Power Query. В файле таблиц
//! нет, есть буквы и черты. Сетку из черт читаем по клеткам, а без неё столбцы
//! находим по просветам, общим для соседних строк.

mod borders;
mod gaps;
mod lines;

use hayro_interpret::font::GlyphRun;
use hayro_interpret::hayro_syntax::page::Page;
use hayro_interpret::kurbo::{Affine, BezPath, PathEl, Point, Rect, Shape};
use hayro_interpret::{
    BlendMode, ClipPath, Context, Device, DrawMode, DrawProps, Image, ImageDrawProps,
    InterpreterCache, InterpreterSettings, RenderContent, SoftMask, interpret_page,
};

use crate::file::guarded;
use crate::read::geometry::to_page;
use crate::read::text::{Letter, Repeats, page_area};
use crate::{PdfError, PdfFile};
use borders::{Borders, Rule};
use lines::{Row, Symbol, rows};

/// Больше букв и черт с одной страницы не берём.
const MAX_MARKS: usize = 1_000_000;
/// Тоньше прямоугольник — это черта, а не заливка.
const THIN: f64 = 3.0;
/// Короче черта границей клетки не бывает.
const SHORT: f64 = 4.0;

/// Какие страницы читать и что считать таблицей.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TableOptions {
    /// Номера страниц с нуля, вторая не входит.
    pub first: usize,
    pub last: usize,
    /// Продолжение таблицы на следующей странице — та же таблица.
    pub joins_pages: bool,
    /// Только таблицы с начерченной сеткой.
    pub needs_borders: bool,
}

impl Default for TableOptions {
    fn default() -> Self {
        Self {
            first: 0,
            last: usize::MAX,
            joins_pages: true,
            needs_borders: false,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FoundTable {
    /// Первая и последняя страницы с нуля.
    pub first: usize,
    pub last: usize,
    /// Весь текст страницы, а не одна таблица.
    pub is_page: bool,
    /// Строки одной ширины.
    pub rows: Vec<Vec<String>>,
}

/// Таблица страницы и её место.
struct Grid {
    top: f64,
    bottom: f64,
    /// Границы столбцов: по ним узнаётся продолжение на другой странице.
    edges: Vec<f64>,
    rows: Vec<Vec<String>>,
}

impl PdfFile {
    /// Таблицы и страницы файла по порядку. Сначала идёт сама страница, за ней
    /// её таблицы.
    pub fn tables(&self, options: &TableOptions) -> Result<Vec<FoundTable>, PdfError> {
        guarded(|| {
            let mut output: Vec<FoundTable> = Vec::new();
            // Таблица, которая дошла до конца прошлой страницы.
            let mut open: Option<(usize, Vec<f64>)> = None;
            let pages = self.pdf.pages().iter().enumerate();
            let count = options.last.saturating_sub(options.first);
            for (number, page) in pages.skip(options.first).take(count) {
                let marks = Marks::read(page);
                let all = rows(marks.letters.iter());
                output.push(FoundTable {
                    first: number,
                    last: number,
                    is_page: true,
                    rows: gaps::whole(&all),
                });
                let found = found(&marks, options.needs_borders);
                let last = found.len().saturating_sub(1);
                let before = open.take();
                for (at, grid) in found.into_iter().enumerate() {
                    let (is_first, is_last) =
                        (is_edge(&all, &grid, true), is_edge(&all, &grid, false));
                    let edges = grid.edges.clone();
                    let known = before.as_ref().filter(|(_, edges)| {
                        options.joins_pages && at == 0 && is_first && is_same(edges, &grid.edges)
                    });
                    let place = match known {
                        Some((place, _)) => {
                            output[*place].last = number;
                            output[*place].rows.extend(grid.rows);
                            *place
                        }
                        None => {
                            output.push(FoundTable {
                                first: number,
                                last: number,
                                is_page: false,
                                rows: grid.rows,
                            });
                            output.len() - 1
                        }
                    };
                    if at == last && is_last {
                        open = Some((place, edges));
                    }
                }
            }
            Ok(output)
        })
    }
}

/// Выше или ниже таблицы нет ничего, кроме одной строки колонтитула.
fn is_edge(all: &[Row], grid: &Grid, is_top: bool) -> bool {
    let outside = all.iter().filter(|row| match is_top {
        true => row.bottom < grid.top,
        false => row.top > grid.bottom,
    });
    outside.count() < 2
}

fn is_same(a: &[f64], b: &[f64]) -> bool {
    /// На столько границы столбцов расходятся на соседних страницах.
    const SHIFT: f64 = 6.0;
    a.len() == b.len() && a.iter().zip(b).all(|(a, b)| (a - b).abs() < SHIFT)
}

fn found(marks: &Marks, needs_borders: bool) -> Vec<Grid> {
    let borders = Borders::new(&marks.across, &marks.down);
    let mut used = vec![false; marks.letters.len()];
    let mut output = borders.grids(&marks.letters, &mut used);
    if !needs_borders {
        let free = marks.letters.iter().zip(&used);
        let free = free.filter(|(_, used)| !**used).map(|(own, _)| own);
        let mut own = gaps::grids(&rows(free));
        // Строка рядом с сеткой таблицей поверх неё не становится.
        own.retain(|new| {
            let mut known = output.iter();
            known.all(|old| new.bottom <= old.top || new.top >= old.bottom)
        });
        output.extend(own);
    }
    output.sort_by(|a, b| a.top.total_cmp(&b.top));
    output
}

/// Буквы и черты одной страницы.
struct Marks {
    area: Rect,
    repeats: Repeats,
    letters: Vec<Symbol>,
    across: Vec<Rule>,
    down: Vec<Rule>,
}

impl Marks {
    fn read(page: &Page<'_>) -> Self {
        let area = page_area(page);
        let mut output = Self {
            area,
            repeats: Repeats::default(),
            letters: Vec::new(),
            across: Vec::new(),
            down: Vec::new(),
        };
        let cache = InterpreterCache::new();
        let settings = InterpreterSettings {
            render_content: RenderContent::PAGE,
            ..InterpreterSettings::default()
        };
        let mut context = Context::new(to_page(page), area, &cache, page.xref(), settings);
        interpret_page(page, &mut context, &mut output);
        output
    }

    /// Черта между точками, если она идёт вдоль края страницы.
    fn rule(&mut self, a: Point, b: Point) {
        if self.across.len() + self.down.len() >= MAX_MARKS || !a.is_finite() || !b.is_finite() {
            return;
        }
        let (width, height) = ((a.x - b.x).abs(), (a.y - b.y).abs());
        if height < 0.5 && width >= SHORT {
            self.across.push(Rule::new((a.y + b.y) / 2.0, a.x, b.x));
        } else if width < 0.5 && height >= SHORT {
            self.down.push(Rule::new((a.x + b.x) / 2.0, a.y, b.y));
        }
    }

    /// Залитый контур: узкий прямоугольник рисуют вместо черты.
    fn bar(&mut self, path: &[PathEl]) {
        let is_straight = path
            .iter()
            .all(|own| !matches!(own, PathEl::QuadTo(..) | PathEl::CurveTo(..)));
        if !is_straight || path.len() > 8 {
            return;
        }
        let area = path.bounding_box();
        let center = area.center();
        if area.height() <= THIN && area.width() > area.height() {
            self.rule(Point::new(area.x0, center.y), Point::new(area.x1, center.y));
        } else if area.width() <= THIN {
            self.rule(Point::new(center.x, area.y0), Point::new(center.x, area.y1));
        }
    }
}

impl<'a> Device<'a> for Marks {
    fn draw_path(&mut self, path: &BezPath, props: DrawProps<'a>, mode: &DrawMode) {
        let path = props.transform * path;
        match mode {
            DrawMode::Invisible => {}
            DrawMode::Fill(_) => {
                let mut part = Vec::new();
                for own in path.elements() {
                    if matches!(own, PathEl::MoveTo(_)) && !part.is_empty() {
                        self.bar(&part);
                        part.clear();
                    }
                    part.push(*own);
                }
                self.bar(&part);
            }
            DrawMode::Stroke(_) | DrawMode::FillAndStroke(..) => {
                for own in path.segments() {
                    if let hayro_interpret::kurbo::PathSeg::Line(line) = own {
                        self.rule(line.p0, line.p1);
                    }
                }
            }
        }
    }

    fn draw_glyph_run(&mut self, run: &GlyphRun<'_, 'a>, props: DrawProps<'a>, mode: &DrawMode) {
        if self.repeats.is_repeat(run, props.transform, mode) {
            return;
        }
        for glyph in run.glyphs() {
            let place: Affine = props.transform * glyph.transform();
            let letter = Letter::new(glyph, place);
            let area = letter.bounds();
            let start = place * Point::ZERO;
            let along = place * Point::new(letter.em.max(1.0), 0.0) - start;
            let is_level = along.x > 0.0 && along.y.abs() < along.x * 0.05;
            let is_seen = area.is_finite() && area.overlaps(self.area);
            if letter.text.trim().is_empty()
                || !is_level
                || !is_seen
                || self.letters.len() >= MAX_MARKS
            {
                continue;
            }
            self.letters.push(Symbol {
                text: letter.text,
                left: area.x0,
                right: area.x1,
                top: area.y0,
                bottom: area.y1,
                base: start.y,
            });
        }
    }

    fn draw_image(&mut self, _: Image<'a, '_>, _: ImageDrawProps<'a>) {}
    fn push_clip_path(&mut self, _: &ClipPath) {}
    fn push_transparency_group(&mut self, _: f32, _: Option<SoftMask<'a>>, _: BlendMode) {}
    fn pop_clip(&mut self) {}
    fn pop_transparency_group(&mut self) {}
}
