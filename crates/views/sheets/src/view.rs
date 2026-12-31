use std::collections::HashMap;

use egui::{Align, Layout, Pos2, Rect, Response, Sense, Ui, UiBuilder, pos2, vec2};
use ro_calc::{Cell, CellKey, MAX_COLUMNS, MAX_ROWS, SheetId};
use ro_grid::Axis;
use ro_i18n::{Language, Localize};
use ro_session::{DocumentId, Revision};
use ro_sheets::{EditError, PictureId, Selection, SheetsSession, SheetsTransaction, Workbook};
use ro_view_kit::{Kit, Picture, Pictures, SCREEN_PER_POINT};

use crate::choice::Picker;
use crate::edit::{Edit, Finish};
use crate::highlight::Highlighter;
use crate::lane::Lane;
use crate::pointer::Drag;
use crate::tabs::SheetInput;

mod fit;

/// Высота строки с буквами столбцов.
pub(crate) const HEADER: f32 = 22.0;
/// Толщина полосы прокрутки.
pub(crate) const BAR: f32 = 12.0;

/// Вид одной книги: прокрутка листов и правка ячейки.
#[derive(Default)]
pub struct SheetsView {
    pub focus_mode: bool,
    pub hide_formula_bar: bool,
    pub(crate) library_open: bool,
    fit: fit::Fit,
    pub(crate) columns: Lane,
    pub(crate) rows: Lane,
    pub(crate) edit: Option<Edit>,
    pub(crate) preedit: String,
    pub(crate) drag: Drag,
    pub(crate) multi: crate::multi::MultiSelection,
    /// Текст в поле адреса, пока его правят.
    pub(crate) address: Option<String>,
    /// Имя листа, пока его правят на вкладке.
    pub(crate) tab_input: Option<SheetInput>,
    /// Место и выделение каждого листа, который показывали.
    pub(crate) visited: HashMap<SheetId, (f64, f64, Selection)>,
    /// Где работают другие участники.
    pub(crate) others: Vec<(Selection, ro_view_kit::Person)>,
    /// Поверх сетки открыт вопрос или список команд. Начатая ячейка ждёт и не
    /// забирает у них клавиатуру.
    pub is_behind: bool,
    /// Двойной щелчок по ячейке не начинает правку, а ждёт в `doubled`.
    pub hands_over_doubles: bool,
    pub doubled: Option<CellKey>,
    /// Ввод в строке формул закончен, клавиатура возвращается сетке.
    pub(crate) returns_keyboard: bool,
    /// Что условное форматирование меняет на показанном листе.
    pub(crate) highlighter: Highlighter,
    /// Открытый список вариантов ячейки.
    pub(crate) picker: Option<Picker>,
    pub(crate) stamp: Option<Stamp>,
    seen: Option<Selection>,
    /// Адрес, по которому просят перейти.
    pub(crate) asked: Option<String>,
    pub(crate) pictures: Pictures,
    /// Рисунки, видимые в этом кадре.
    pub(crate) textures: HashMap<PictureId, Picture>,
    pub(crate) picked: Option<crate::picture::ObjectId>,
    pub(crate) figures: crate::objects::Figures,
    /// Насколько прокручены кнопки срезов.
    pub(crate) slicer_scrolls: HashMap<ro_sheets::SlicerId, f32>,
    /// Фигура, в которой набирают текст.
    pub(crate) writing: Option<crate::writing::Writing>,
    /// Номер следующей фигуры в прошлом кадре: по нему видно вставку.
    pub(crate) known_figures: Option<(DocumentId, u32)>,
}

#[derive(Clone, Copy, PartialEq)]
pub(crate) struct Stamp {
    document: DocumentId,
    revision: Revision,
    sheet: SheetId,
    scale: f32,
    fonts: u64,
}

pub struct SheetsShown {
    /// Область ячеек. К ней окно привязывает контекстное меню.
    pub response: Response,
    pub error: Option<String>,
    /// Адрес в сети, по которому щёлкнули. Окно спросит, открывать ли его.
    pub link: Option<String>,
    /// Идёт правка ячейки: буфер обмена принадлежит полю ввода.
    pub is_editing: bool,
}

/// Места частей сетки на экране.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Areas {
    pub cells: Rect,
    pub columns: Rect,
    pub rows: Rect,
    pub across: Rect,
    pub down: Rect,
}

impl Areas {
    fn new(whole: Rect, header: f32) -> Self {
        let cells = Rect::from_min_max(
            whole.min + vec2(header, HEADER),
            (whole.max - vec2(BAR, BAR)).max(whole.min + vec2(header + 1.0, HEADER + 1.0)),
        );
        Self {
            cells,
            columns: Rect::from_min_max(
                pos2(cells.left(), whole.top()),
                pos2(cells.right(), cells.top()),
            ),
            rows: Rect::from_min_max(
                pos2(whole.left(), cells.top()),
                pos2(cells.left(), cells.bottom()),
            ),
            across: Rect::from_min_max(
                pos2(cells.left(), cells.bottom()),
                pos2(cells.right(), whole.bottom()),
            ),
            down: Rect::from_min_max(
                pos2(cells.right(), cells.top()),
                pos2(whole.right(), cells.bottom()),
            ),
        }
    }
}

impl SheetsView {
    /// Набирают ли ячейку, строку формул или имя листа. В книгу текст войдёт,
    /// когда ввод закончат.
    pub fn is_entering(&self) -> bool {
        self.edit.is_some() || self.tab_input.is_some() || self.writing.is_some()
    }

    /// Осталась ли в ячейке формула, которую книга не приняла.
    pub fn is_broken(&self) -> bool {
        self.edit.as_ref().is_some_and(Edit::is_broken)
    }

    /// Записывает начатую ячейку, даже если её поле сейчас не показано. При
    /// ошибке возвращает к ячейке и сообщает причину.
    pub fn settle(
        &mut self,
        session: &mut SheetsSession,
        language: Language,
    ) -> Result<(), String> {
        self.finish_writing(session)
            .map_err(|error| error.localize(language))?;
        let home = self.edit.as_ref().map(|edit| Selection::cell(edit.key));
        let result = self.finish(session, Finish::Keep, language);
        if result.is_err()
            && let Some(home) = home
        {
            session.select(home);
        }
        result.map_err(|error| error.localize(language))
    }

    /// Открывает черновик формулы. До подтверждения ячейка не изменяется.
    pub fn start_function(&mut self, session: &SheetsSession, name: &str) {
        let key = session.selection().key();
        if self.is_entering() || session.model().check_cell(key).is_err() {
            return;
        }
        self.edit = Some(Edit::typed(key, format!("={name}(")));
    }

    /// Начинает правку выделенной ячейки.
    pub fn enter(&mut self, session: &mut SheetsSession, language: Language) -> Result<(), String> {
        if self.edit.is_none() {
            let done = session.model().check_cell(session.selection().key());
            done.map_err(|error| error.localize(language))?;
            self.edit = Some(Edit::existing(session, language));
        }
        Ok(())
    }

    pub fn cancel_composition(&mut self) {
        self.preedit.clear();
    }

    /// `resource` отдаёт рисунок по имени из модели.
    pub fn show<'a>(
        &mut self,
        ui: &mut Ui,
        kit: &mut Kit,
        session: &mut SheetsSession,
        zoom: f32,
        editable: bool,
        resource: &dyn Fn(&str) -> Option<&'a [u8]>,
    ) -> SheetsShown {
        let language = kit.language;
        let mut error = None;
        self.multi.sync(session);
        self.follow_entry(session, language);
        self.follow_sheet(session.selection());
        let whole = ui.max_rect();
        ui.painter().rect_filled(whole, 0.0, kit.colors.bar);
        // Начатый ввод должен оставаться доступен до подтверждения или отмены.
        let show_bar = (!self.focus_mode && !self.hide_formula_bar)
            || self.edit.is_some()
            || self.address.is_some();
        let show_tabs = !self.focus_mode || self.tab_input.is_some();
        let bar = Rect::from_min_size(
            whole.min,
            vec2(whole.width(), if show_bar { 34.0 } else { 0.0 }),
        );
        let tabs = Rect::from_min_max(
            pos2(
                whole.left(),
                whole.bottom() - if show_tabs { 30.0 } else { 0.0 },
            ),
            whole.max,
        );
        let guide = self.edit.as_ref().is_some_and(Edit::formula) && whole.height() > 180.;
        let extra = if guide { 29. } else { 0. };
        let grid = Rect::from_min_max(bar.left_bottom() + vec2(0., extra), tabs.right_top());
        let part = |ui: &mut Ui, rect: Rect| {
            let layout = Layout::left_to_right(Align::Center);
            ui.new_child(UiBuilder::new().max_rect(rect).layout(layout))
        };
        let id = ui.scope_id().with("cells");
        if show_bar {
            let mut top = part(ui, bar);
            keep(
                &mut error,
                self.formula_bar(&mut top, kit, session, id, editable),
                language,
            );
        }
        if guide && let Some(edit) = self.edit.as_mut() {
            let mut row = part(ui, Rect::from_min_max(bar.left_bottom(), grid.right_top()));
            row.set_clip_rect(row.max_rect().intersect(ui.clip_rect()));
            edit.guide(&mut row, kit, session);
        }
        if show_tabs {
            let mut bottom = part(ui, tabs);
            keep(
                &mut error,
                self.sheet_tabs(&mut bottom, kit, session, id, editable),
                language,
            );
        }
        // Лист мог смениться щелчком по вкладке в этом же кадре.
        self.follow_sheet(session.selection());
        self.multi.sync(session);
        self.greet_figure(session);

        let header = header_width(ui, &self.rows);
        let areas = Areas::new(grid, header);
        let response = ui.interact(grid, id, Sense::click_and_drag());
        let scale = self.grid_scale(ui, kit, session, areas.cells, zoom);
        if response.has_focus() && self.edit.is_none() {
            ro_view_kit::keep_keys(ui, id);
            keep(
                &mut error,
                self.keys(ui, session, language, editable),
                language,
            );
        }
        keep(
            &mut error,
            self.pointer(ui, session, &response, &areas, scale, editable, language),
            language,
        );
        keep(
            &mut error,
            self.links(ui, session, &response, &areas, language),
            language,
        );
        self.remarks(session, &response, &areas, language);
        self.update(ui, kit, session, areas.cells, scale);
        if self.edit.is_some() {
            self.multi.reset();
        }
        self.multi.sync(session);
        self.reveal(*session.selection());
        self.scroll(ui, session, &response, &areas);
        self.highlight(session.model());
        let shown = (session.model(), session.selection().sheet);
        self.load_pictures(ui.ctx(), shown, areas.cells.size(), scale, resource);
        self.others = kit.people.known(session.guests());
        self.paint(ui, kit, session, &areas, scale, response.has_focus());
        keep(
            &mut error,
            self.cell_editor(ui, kit, session, &areas, scale, id),
            language,
        );
        keep(
            &mut error,
            self.figure_editor(ui, kit, session, (&areas, scale), id),
            language,
        );
        keep(
            &mut error,
            self.validation(ui, kit, session, &areas, id, editable),
            language,
        );
        if std::mem::take(&mut self.returns_keyboard) && self.edit.is_none() {
            response.request_focus();
            ui.ctx().request_repaint();
        }
        describe(&response, session, language, editable, &self.multi.previous);
        if response.has_focus() && self.edit.is_none() && editable {
            let rect = self.cell_rect(session.model(), session.selection().key().cell);
            let rect = rect.translate(areas.cells.min.to_vec2());
            ro_view_kit::anchor_ime(
                ui,
                rect,
                Rect::from_min_size(rect.min, vec2(1.0, rect.height())),
            );
            if !self.preedit.is_empty() {
                ro_view_kit::caret::composition(
                    ui,
                    rect.min,
                    rect.height(),
                    &self.preedit,
                    kit.colors.text,
                    kit.colors.surface,
                );
            }
        } else {
            self.cancel_composition();
        }
        SheetsShown {
            response,
            error,
            link: self.asked.take(),
            is_editing: self.edit.is_some()
                || self.address.is_some()
                || self.tab_input.is_some()
                || self.writing.is_some(),
        }
    }

    /// Запоминает место прежнего листа и восстанавливает место нового.
    fn follow_sheet(&mut self, selection: &Selection) {
        let Some(seen) = self.seen.filter(|seen| seen.sheet != selection.sheet) else {
            return;
        };
        let place = (self.columns.scroll, self.rows.scroll, seen);
        self.visited.insert(seen.sheet, place);
        let (across, down, _) = self
            .visited
            .get(&selection.sheet)
            .copied()
            .unwrap_or((0.0, 0.0, *selection));
        (self.columns.scroll, self.rows.scroll) = (across, down);
        self.seen = None;
        self.stamp = None;
        self.picked = None;
    }

    /// Пересчитывает размеры строк и столбцов после правки или смены масштаба.
    pub(crate) fn update(
        &mut self,
        ui: &Ui,
        kit: &mut Kit,
        session: &SheetsSession,
        cells: Rect,
        scale: f32,
    ) {
        let sheet = session.selection().sheet;
        let stamp = Stamp {
            document: session.id(),
            revision: session.revision(),
            sheet,
            scale,
            // Высота строк с переносом зависит от найденного шрифта.
            fonts: kit.fonts.generation(),
        };
        if self.stamp != Some(stamp) {
            self.stamp = Some(stamp);
            let book = session.model();
            let columns = columns(book, sheet, scale);
            let wrapped = crate::wrap::heights(ui, kit, book, sheet, &columns, scale);
            let rows = rows(book, sheet, scale, wrapped);
            let frozen = session
                .model()
                .layout(sheet)
                .map_or(Cell::default(), |layout| layout.frozen);
            (self.columns.axis, self.rows.axis) = (columns, rows);
            (self.columns.frozen, self.rows.frozen) = (frozen.column, frozen.row);
            self.highlighter.reset(book, sheet);
        }
        self.columns.view = f64::from(cells.width());
        self.rows.view = f64::from(cells.height());
        self.columns.clamp();
        self.rows.clamp();
    }

    /// Масштаб, в котором посчитаны размеры.
    pub(crate) fn scale(&self) -> Option<f32> {
        self.stamp.map(|stamp| stamp.scale)
    }

    /// Лист, размеры которого сейчас посчитаны.
    pub(crate) fn seen_sheet(&self) -> Option<SheetId> {
        self.stamp.map(|stamp| stamp.sheet)
    }

    /// Показывает активную ячейку после перехода, отмены или поиска.
    fn reveal(&mut self, selection: Selection) {
        let Some(seen) = self.seen.replace(selection) else {
            // Первый показ: место задано прежним посещением листа.
            if self.visited.contains_key(&selection.sheet) {
                return;
            }
            return self.reveal_cell(selection.active);
        };
        if seen.active != selection.active {
            self.reveal_cell(selection.active);
        } else if seen.anchor != selection.anchor && self.drag == Drag::None {
            self.reveal_cell(selection.anchor);
        }
    }

    pub(crate) fn reveal_cell(&mut self, cell: Cell) {
        self.columns.reveal(cell.column);
        self.rows.reveal(cell.row);
    }

    /// Ячейка или вся объединённая область от угла сетки.
    pub(crate) fn cell_rect(&self, book: &Workbook, cell: Cell) -> Rect {
        let merged = self
            .stamp
            .and_then(|stamp| book.layout(stamp.sheet))
            .and_then(|layout| layout.merged_at(cell));
        let (start, end) = merged.map_or((cell, cell), |range| (range.start, range.end));
        self.range_rect(start, end)
    }

    pub(crate) fn range_rect(&self, start: Cell, end: Cell) -> Rect {
        let near = |value: f64, view: f64| value.clamp(-40.0, view + 40.0) as f32;
        let x = |index: u32, add: f64| near(self.columns.place(index) + add, self.columns.view);
        let y = |index: u32, add: f64| near(self.rows.place(index) + add, self.rows.view);
        Rect::from_min_max(
            pos2(x(start.column, 0.0), y(start.row, 0.0)),
            pos2(
                x(end.column, self.columns.axis.size(end.column)),
                y(end.row, self.rows.axis.size(end.row)),
            ),
        )
    }

    pub(crate) fn cell_at(&self, point: Pos2, cells: Rect) -> Cell {
        let local = point - cells.min;
        Cell::new(
            self.rows.at(f64::from(local.y.max(0.0))),
            self.columns.at(f64::from(local.x.max(0.0))),
        )
    }
}

/// Размеры строк и столбцов в точках экрана, округлённые до целых: линии
/// сетки остаются чёткими.
fn columns(book: &Workbook, sheet: SheetId, scale: f32) -> Axis {
    let Some(layout) = book.layout(sheet) else {
        return Axis::new(1, 64.0, []);
    };
    let pixels = |points: f64| (points * f64::from(scale)).round();
    let hidden = layout.hidden_columns.iter().map(|column| (*column, 0.0));
    let widths = layout
        .widths
        .iter()
        .filter(|(column, _)| !layout.hidden_columns.contains(column))
        .map(|(column, width)| (*column, pixels(*width)));
    Axis::new(
        MAX_COLUMNS,
        pixels(layout.default_width).max(1.0),
        hidden.chain(widths),
    )
}

/// `heights` — высота строк с переносом текста, уже в точках экрана.
fn rows(book: &Workbook, sheet: SheetId, scale: f32, mut heights: HashMap<u32, f64>) -> Axis {
    let Some(layout) = book.layout(sheet) else {
        return Axis::new(1, 20.0, []);
    };
    let pixels = |points: f64| (points * f64::from(scale)).round();
    let usual = pixels(layout.default_height).max(1.0);
    // Короткий текст не делает строку ниже обычной.
    for height in heights.values_mut() {
        *height = height.max(usual);
    }
    // Строка без заданной высоты подстраивается под крупный шрифт.
    let needed: Vec<f64> = book
        .formats
        .iter()
        .map(|format| format.size * 1.3 + 1.0)
        .collect();
    for (cell, style) in &layout.styles {
        let height = needed.get(style.0 as usize).copied().unwrap_or(0.0);
        if height > layout.default_height && !layout.heights.contains_key(&cell.row) {
            let known = heights.entry(cell.row).or_insert(0.0);
            *known = known.max(pixels(height));
        }
    }
    let data = book.book.sheet(sheet).into_iter();
    let gone = data.flat_map(|data| data.hidden_rows.iter().chain(&data.filtered_rows));
    heights.extend(
        layout
            .heights
            .iter()
            .map(|(row, height)| (*row, pixels(*height))),
    );
    heights.extend(gone.map(|row| (*row, 0.0)));
    Axis::new(MAX_ROWS, usual, heights)
}

/// Ширина столбца с номерами строк: помещается самый длинный из видимых.
fn header_width(ui: &Ui, rows: &Lane) -> f32 {
    let last = rows.spans().last().map_or(1, |span| span.indices.end);
    let font = ro_view_kit::control_font(ui, 12.0);
    let digit = ui.fonts_mut(|fonts| fonts.glyph_width(&font, '0'));
    let count = last.max(100).to_string().len();
    (digit * count as f32 + 16.0).round()
}

fn keep(slot: &mut Option<String>, result: Result<(), EditError>, language: Language) {
    if let Err(error) = result {
        *slot = Some(error.localize(language));
    }
}

pub(crate) fn commit(
    session: &mut SheetsSession,
    transaction: Result<SheetsTransaction, EditError>,
) -> Result<(), EditError> {
    session.commit(transaction?)
}

/// Активная ячейка для программ чтения с экрана.
fn describe(
    response: &Response,
    session: &SheetsSession,
    language: Language,
    editable: bool,
    extra: &[ro_calc::Range],
) {
    response.widget_info(|| {
        let (book, selection) = (session.model(), session.selection());
        let text = book.shown(selection.key(), language).text;
        let mut info = egui::WidgetInfo::text_edit(editable, &text, &text, "");
        let mut label = book.address(selection.key());
        if !extra.is_empty() {
            let ranges = extra
                .iter()
                .chain(std::iter::once(&selection.range()))
                .map(ToString::to_string)
                .collect::<Vec<_>>()
                .join(", ");
            label.push_str(language.pick(". Выделены диапазоны ", ". Selected ranges "));
            label.push_str(&ranges);
        }
        if let Some(link) = book.link_at(selection.key()) {
            let title = language.pick("Ссылка", "Link");
            label = format!("{label}. {title}: {}", link.target);
        }
        if let Some(own) = book.validation_at(selection.key()) {
            let prompt = Some(&own.prompt).filter(|prompt| own.shows_prompt && !prompt.is_empty());
            label = format!("{label}. {}", own.describe(language));
            for text in prompt
                .iter()
                .flat_map(|prompt| [&prompt.title, &prompt.text])
            {
                label = format!("{label}. {text}");
            }
        }
        info.label = Some(label);
        info
    });
}
