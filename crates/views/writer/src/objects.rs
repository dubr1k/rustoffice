//! Рисунки, диаграммы и фигуры как предметы на странице: свободное место,
//! выбор щелчком, перенос указателем и набор текста внутри фигуры.

mod crop;
mod resize;

use egui::{CursorIcon, PointerButton, Pos2, Rect, Response, Ui, Vec2, pos2, vec2};
use ro_view_kit::{FieldEnd, FieldPlace, FigureField, Kit, Vectors, caret};
use ro_writer::figures::{Art, FigureChange};
use ro_writer::{
    Base, Document, EMU, EditError, Float, ImageWrap, InlineObject, LayoutEdit, OBJECT, ObjectKind,
    ParagraphId, Position, Selection, Shift, WriterSession,
};

use crate::layout::{Layout, Placed};
use crate::view::{WriterView, commit};

/// Рядом с тонкой линией щелчок тоже считается попаданием.
const NEAR: f32 = 4.0;
/// Меньший сдвиг — дрожание руки, а не перенос.
const LEAST: f32 = 2.0;

/// Объект в тексте документа.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Address {
    pub paragraph: ParagraphId,
    pub offset: usize,
}

impl Address {
    fn selection(self) -> Selection {
        let end = self.offset + OBJECT.len_utf8();
        Selection::within(self.paragraph, self.offset..end)
    }

    /// Объект, который выделен целиком и один.
    fn selected(document: &Document, selection: &Selection) -> Option<Self> {
        let (start, end) = document.ordered(selection);
        let paragraph = document.paragraph(start.paragraph).ok()?;
        let text = paragraph.text().get(start.offset..end.offset);
        let is_object =
            start.paragraph == end.paragraph && text.is_some_and(|text| text.chars().eq([OBJECT]));
        is_object.then_some(Self {
            paragraph: start.paragraph,
            offset: start.offset,
        })
    }

    fn object(self, document: &Document) -> Option<&InlineObject> {
        let content = &document.paragraph(self.paragraph).ok()?.content;
        let before = content.text().get(..self.offset)?.matches(OBJECT).count();
        content.objects().get(before)
    }
}

/// Нарисованный объект. Места — в точках экрана.
#[derive(Clone, Copy)]
pub(crate) struct Mark {
    pub address: Address,
    pub rect: Rect,
    /// Точка отсчёта и угол рамки до поворота. Есть у свободных объектов.
    pub anchor: Option<(Pos2, Pos2)>,
}

/// Объект, на котором нажали кнопку.
struct Held {
    mark: Mark,
    start: Pos2,
}

struct Writing {
    address: Address,
    field: FigureField,
}

#[derive(Default)]
pub(crate) struct Objects {
    pub vectors: Vectors,
    /// Снизу вверх, в порядке рисования.
    pub marks: Vec<Mark>,
    held: Option<Held>,
    crop: Option<crop::Drag>,
    resize: Option<resize::Resize>,
    shift: Vec2,
    writing: Option<Writing>,
}

/// Свободный объект страницы.
pub(crate) struct Floating {
    pub layer: u32,
    pub is_behind: bool,
    /// Номер в `placed` и номер объекта в абзаце.
    pub placed: usize,
    pub object: usize,
    pub mark: Mark,
}

/// Лист, от которого отсчитываются места, и его поля: слева, сверху, справа и
/// снизу.
#[derive(Clone, Copy)]
pub(crate) struct Frame {
    pub paper: Rect,
    pub margins: [f32; 4],
}

impl Frame {
    pub fn body(&self) -> Rect {
        let [left, top, right, bottom] = self.margins;
        Rect::from_min_max(
            self.paper.min + vec2(left, top),
            self.paper.max - vec2(right, bottom),
        )
    }
}

fn placed_at((from, to): (f32, f32), size: f32, shift: Shift, scale: f32) -> f32 {
    match shift {
        Shift::At(offset) => from + offset as f32 / EMU * scale,
        Shift::Start => from,
        Shift::Center => (from + to - size) / 2.0,
        Shift::End => to - size,
    }
}

/// Свободные объекты страницы. `corner` — угол, от которого отсчитаны строки.
pub(crate) fn floating(
    document: &Document,
    (layout, page): (&Layout, usize),
    corner: Pos2,
    frame: &Frame,
    scale: f32,
) -> Vec<Floating> {
    let mut output = Vec::new();
    for (index, placed) in layout.placed.iter().enumerate() {
        let Some(paragraph) = placed.paragraph.map(|at| &document.paragraphs()[at]) else {
            continue;
        };
        let all = paragraph.content.objects().iter().zip(&placed.objects);
        for (number, (object, symbol)) in all.enumerate() {
            let (Some(ImageWrap::Free(float)), Some(size)) = (object.image_wrap, object.size)
            else {
                continue;
            };
            let Some(text) = column(placed, page, *symbol) else {
                continue;
            };
            let text = text.translate(corner.to_vec2());
            let body = frame.body();
            let base = |base: Base| match base {
                Base::Page => frame.paper,
                Base::Margin => body,
                Base::Text => text,
            };
            let (across, down) = (base(float.across.0), base(float.down.0));
            let own = vec2(size.0, size.1) * scale;
            let x = (across.left(), across.right());
            let y = (down.top(), down.bottom());
            let min = pos2(
                placed_at(x, own.x, float.across.1, scale),
                placed_at(y, own.y, float.down.1, scale),
            );
            let shown = object.bounds(size);
            let center = min + own / 2.0;
            let offset = ro_text::byte_at(paragraph.text(), *symbol);
            output.push(Floating {
                layer: float.layer,
                is_behind: float.is_behind,
                placed: index,
                object: number,
                mark: Mark {
                    address: Address {
                        paragraph: paragraph.id,
                        offset,
                    },
                    rect: Rect::from_center_size(center, vec2(shown.0, shown.1) * scale),
                    anchor: Some((pos2(across.left(), down.top()), min)),
                },
            });
        }
    }
    output.sort_by_key(|own| own.layer);
    output
}

/// Колонка абзаца от его начала, если символ стоит на этой странице.
fn column(placed: &Placed, page: usize, symbol: usize) -> Option<Rect> {
    let row = caret::row_of(&placed.galley, symbol);
    let piece = placed.piece_of(row).filter(|piece| piece.page == page)?;
    let left = placed.x - placed.start + piece.shift;
    let size = vec2(placed.start + placed.width, piece.height);
    Some(Rect::from_min_size(pos2(left, piece.y), size))
}

/// Можно ли набирать текст внутри.
fn is_writable(object: &InlineObject) -> bool {
    let shape = object.shape.as_deref();
    shape.is_some_and(|own| !own.is_locked && own.art.is_writable())
}

impl Objects {
    pub(crate) fn editing(&self) -> bool {
        self.writing.is_some()
            || self.held.is_some()
            || self.crop.is_some()
            || self.resize.is_some()
    }

    /// Насколько сейчас сдвинут объект, который тянут.
    pub fn shift_of(&self, address: Address) -> Vec2 {
        let held = self.held.as_ref();
        let is_held = held.is_some_and(|held| held.mark.address == address);
        if is_held { self.shift } else { Vec2::ZERO }
    }
}

impl WriterView {
    /// Выбор и перенос объекта указателем. `true` — событие относится к нему.
    pub(crate) fn hold_object(
        &mut self,
        ui: &Ui,
        session: &mut WriterSession,
        response: &Response,
        point: Pos2,
        (scale, editable): (f32, bool),
    ) -> bool {
        if self.crop_pointer(ui, session, response, point, editable) {
            return true;
        }
        if let Some(held) = &self.objects.held {
            let shift = point - held.start;
            let can_move = editable && held.mark.anchor.is_some();
            if ui.input(|input| input.pointer.primary_down()) {
                if can_move && (shift.length() > LEAST || self.objects.shift != Vec2::ZERO) {
                    ui.ctx().set_cursor_icon(CursorIcon::Grabbing);
                    self.objects.shift = shift;
                    ui.ctx().request_repaint();
                }
                return true;
            }
            let mark = held.mark;
            let shift = std::mem::take(&mut self.objects.shift);
            self.objects.held = None;
            if can_move && shift != Vec2::ZERO && scale > 0.0 {
                self.refuse(drop_at(session, &mark, shift / scale, scale));
                ui.ctx().request_repaint();
                return true;
            }
            if !response.double_clicked() {
                return true;
            }
        }
        let is_hit = |mark: &&Mark| mark.rect.expand(NEAR).contains(point);
        let Some(mark) = self.objects.marks.iter().rev().find(is_hit).copied() else {
            return false;
        };
        let is_free = mark.anchor.is_some();
        ui.ctx().set_cursor_icon(match is_free && editable {
            true => CursorIcon::Grab,
            false => CursorIcon::Default,
        });
        let (pressed, modifiers) =
            ui.input(|input| (input.pointer.primary_pressed(), input.modifiers));
        if modifiers.shift || modifiers.command {
            return false;
        }
        let object = mark.address.object(session.model());
        if response.double_clicked() && editable && object.is_some_and(is_writable) {
            self.pick(session, mark.address, response);
            self.write_in(session, mark.address, "");
            return true;
        }
        let is_down = pressed && response.is_pointer_button_down_on();
        if is_down || response.clicked() || response.secondary_clicked() {
            self.pick(session, mark.address, response);
            if is_down {
                self.objects.held = Some(Held { mark, start: point });
            }
            return true;
        }
        // Выделение текста, начатое в стороне, проходит сквозь объект.
        !response.dragged_by(PointerButton::Primary)
    }

    fn pick(&mut self, session: &mut WriterSession, address: Address, response: &Response) {
        let selection = address.selection();
        response.request_focus();
        session.select(selection);
        self.seen = Some(selection);
        self.preedit.clear();
        self.settle();
        self.goal = None;
    }

    /// Начинает набор в выделенной фигуре. `None` — выделено другое.
    pub(crate) fn type_in_shape(&mut self, session: &WriterSession, typed: &str) -> Option<()> {
        let document = session.model();
        let address = Address::selected(document, session.selection())?;
        let object = address.object(document)?;
        if object.kind != ObjectKind::Shape {
            return None;
        }
        // Случайная буква не должна стереть линию или группу.
        if is_writable(object) {
            self.write_in(session, address, typed);
        }
        Some(())
    }

    fn write_in(&mut self, session: &WriterSession, address: Address, typed: &str) {
        let object = address.object(session.model());
        let shape = object.and_then(|own| own.shape.as_deref());
        if let Some(shape) = shape {
            let field = FigureField::new(shape.art.text() + typed);
            self.objects.writing = Some(Writing { address, field });
        }
    }

    /// Открывает набор в пустой надписи или схеме, которую только что вставили.
    pub(crate) fn greet_shape(&mut self, session: &WriterSession) {
        let selection = *session.selection();
        if self.seen == Some(selection) || self.objects.writing.is_some() {
            return;
        }
        let document = session.model();
        let Some(address) = Address::selected(document, &selection) else {
            return;
        };
        let object = address.object(document);
        let is_new = object.is_some_and(|own| {
            let art = own.shape.as_ref().map(|own| &own.art);
            art.is_some_and(Art::awaits_text) && own.origin.is_none()
        });
        if is_new {
            self.write_in(session, address, "");
        }
    }

    /// Поле поверх фигуры. Esc и щелчок мимо заканчивают набор.
    pub(crate) fn shape_field(
        &mut self,
        ui: &mut Ui,
        kit: &Kit,
        session: &mut WriterSession,
        scale: f32,
        response: &Response,
    ) -> Result<(), EditError> {
        let Some(writing) = &mut self.objects.writing else {
            return Ok(());
        };
        let address = writing.address;
        let object = address.object(session.model());
        let mark = self.objects.marks.iter().rev();
        let mark = mark.clone().find(|mark| mark.address == address);
        let shape = object.and_then(|own| own.shape.as_ref());
        let (Some(object), Some(shape)) = (object, shape) else {
            self.objects.writing = None;
            return Ok(());
        };
        // Страница с фигурой ещё не показана: набор подождёт прокрутки.
        let Some(mark) = mark else { return Ok(()) };
        let body = shape.art.figure().and_then(|own| own.body.as_ref());
        let size = body.map_or(10.0, |body| body.style().size as f32 / 100.0);
        let place = FieldPlace {
            id: response.id.with("shape text"),
            name: &object.label,
            rect: mark.rect,
            clip: ui.clip_rect(),
            size: size * scale,
        };
        let Some(end) = writing.field.show(ui, kit, &place) else {
            return Ok(());
        };
        let is_changed = writing.field.text != shape.art.text();
        let text = std::mem::take(&mut writing.field.text);
        self.objects.writing = None;
        if end == FieldEnd::Escape {
            response.request_focus();
        }
        ui.ctx().request_repaint();
        if !is_changed {
            return Ok(());
        }
        let change = FigureChange {
            text: Some(text),
            ..FigureChange::default()
        };
        let edit = session
            .model()
            .change_figure(&address.selection(), &change)?;
        commit(session, edit, None)
    }
}

/// Ставит объект на новое место. `shift` — в пунктах.
fn drop_at(
    session: &mut WriterSession,
    mark: &Mark,
    shift: Vec2,
    scale: f32,
) -> Result<(), EditError> {
    let Some((base, corner)) = mark.anchor else {
        return Ok(());
    };
    let document = session.model();
    let known = mark.address.object(document).and_then(|own| own.image_wrap);
    let Some(ImageWrap::Free(float)) = known else {
        return Ok(());
    };
    let place = ((corner - base) / scale + shift) * EMU;
    let next: Float = float.moved(place.x.round() as i64, place.y.round() as i64);
    let edit = LayoutEdit::WrapImage(ImageWrap::Free(next));
    let edit = document.layout_edit(&mark.address.selection(), &edit)?;
    commit(session, edit, None)
}

/// Выделен ли объект целиком.
pub(crate) fn is_selected(document: &Document, selection: &Selection, address: Address) -> bool {
    Address::selected(document, selection) == Some(address)
}

impl From<Position> for Address {
    fn from(position: Position) -> Self {
        Self {
            paragraph: position.paragraph,
            offset: position.offset,
        }
    }
}
