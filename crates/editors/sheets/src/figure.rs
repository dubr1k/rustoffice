//! Фигуры и надписи поверх листа: вставка, место, вид и текст.

use ro_calc::{Cell, CellKey, SheetId};
use ro_figures::{Art, FigureChange};
use ro_i18n::Phrase;

use crate::anchors::{SMALLEST, check_anchor, moved, resized};
use crate::{ChartAnchor, Corner, EditError, Operation, Placement, SheetsTransaction, Workbook};

/// Размер новой фигуры и новой надписи в пунктах.
const SHAPE: (f64, f64) = (144.0, 72.0);
const LINE: (f64, f64) = (144.0, 36.0);
const DIAGRAM: (f64, f64) = (360.0, 200.0);

const UNKNOWN: Phrase = Phrase::new("такой фигуры на листе нет", "no such shape on the sheet");

#[derive(
    Debug,
    Clone,
    Copy,
    PartialEq,
    Eq,
    Hash,
    PartialOrd,
    Ord,
    Default,
    serde::Serialize,
    serde::Deserialize,
)]
pub struct FigureId(pub u32);

#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct SheetFigure {
    pub id: FigureId,
    pub name: String,
    /// Описание для программ чтения с экрана.
    pub description: String,
    pub anchor: ChartAnchor,
    pub placement: Placement,
    pub art: Art,
    /// Номер привязки в исходном файле.
    pub origin: Option<usize>,
}

impl SheetFigure {
    /// Ячейка под левым верхним углом.
    pub fn cell(&self) -> Cell {
        let (ChartAnchor::Cells { from, .. } | ChartAnchor::Sized { from, .. }) = &self.anchor;
        from.cell
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum FigureEdit {
    /// Новое место, посчитанное по экрану.
    Place(ChartAnchor),
    /// Переносит угол к ячейке.
    Move(Cell),
    /// Размер в пунктах. Фигура перестаёт тянуться вместе с ячейками.
    Size(f64, f64),
    Describe(String),
    Change(Box<FigureChange>),
    Remove,
}

impl Workbook {
    pub fn figures(&self, sheet: SheetId) -> &[SheetFigure] {
        self.layout(sheet)
            .map_or(&[], |layout| layout.figures.as_slice())
    }

    pub fn figure(&self, id: FigureId) -> Option<(SheetId, &SheetFigure)> {
        self.layouts.iter().find_map(|layout| {
            let found = layout.figures.iter().find(|own| own.id == id)?;
            Some((layout.id, found))
        })
    }

    pub fn free_figure(&self) -> u32 {
        let known = self.layouts.iter().flat_map(|layout| &layout.figures);
        self.lane.next(known.map(|own| own.id.0).chain([0]))
    }

    /// Кладёт фигуру к ячейке. Без размера берётся обычный.
    pub fn insert_figure(
        &self,
        at: CellKey,
        art: impl Into<Art>,
        size: Option<(f64, f64)>,
    ) -> Result<SheetsTransaction, EditError> {
        let art = art.into();
        let figure = art.figure();
        let usual = match (&art, figure.is_some_and(|own| own.is_line)) {
            (Art::Diagram(_), _) => DIAGRAM,
            (_, true) => LINE,
            _ => SHAPE,
        };
        let (width, height) = size.unwrap_or(usual);
        let anchor = check_anchor(ChartAnchor::Sized {
            from: Corner {
                cell: at.cell,
                ..Corner::default()
            },
            width: width.max(SMALLEST),
            height: height.max(SMALLEST),
        })?;
        let mut figures = self.figures(at.sheet).to_vec();
        let kind = match figure {
            Some(own) if own.is_text_box => "TextBox",
            Some(own) if own.is_line => "Line",
            None if art.diagram().is_some() => "Diagram",
            _ => "Shape",
        };
        let title = |number: usize| format!("{kind} {number}");
        let name = (figures.len() + 1..)
            .map(title)
            .find(|name| !figures.iter().any(|own| own.name == *name));
        figures.push(SheetFigure {
            id: FigureId(self.free_figure()),
            name: name.unwrap_or_default(),
            description: String::new(),
            anchor,
            placement: Placement::Move,
            art,
            origin: None,
        });
        let sheet = at.sheet;
        let label = Phrase::new("Вставка фигуры", "Insert shape");
        let operation = Operation::SetFigures { sheet, figures };
        Ok(SheetsTransaction::single(label, operation))
    }

    pub fn edit_figure(
        &self,
        id: FigureId,
        edit: &FigureEdit,
    ) -> Result<SheetsTransaction, EditError> {
        let (sheet, _) = self.figure(id).ok_or(EditError::Rule(UNKNOWN))?;
        let mut figures = self.figures(sheet).to_vec();
        let index = figures.iter().position(|own| own.id == id);
        let index = index.ok_or(EditError::Rule(UNKNOWN))?;
        let own = &mut figures[index];
        let mut anchor = None;
        let label = match edit {
            FigureEdit::Place(place) => {
                anchor = Some(*place);
                Phrase::new("Место фигуры", "Move shape")
            }
            FigureEdit::Move(cell) => {
                anchor = Some(moved(own.anchor, *cell));
                Phrase::new("Место фигуры", "Move shape")
            }
            FigureEdit::Size(width, height) => {
                anchor = Some(resized(own.anchor, *width, *height));
                Phrase::new("Размер фигуры", "Resize shape")
            }
            FigureEdit::Describe(text) => {
                own.description = crate::picture::description(text)?;
                Phrase::new("Описание фигуры", "Shape description")
            }
            FigureEdit::Change(change) => {
                own.art = own.art.changed(change).map_err(EditError::Rule)?;
                match change.text {
                    Some(_) => Phrase::new("Текст фигуры", "Shape text"),
                    None => Phrase::new("Вид фигуры", "Shape look"),
                }
            }
            FigureEdit::Remove => {
                figures.remove(index);
                Phrase::new("Удаление фигуры", "Delete shape")
            }
        };
        if let Some(anchor) = anchor {
            let anchor = check_anchor(anchor)?;
            let own = &mut figures[index];
            if own.anchor != anchor {
                own.anchor = anchor;
                if matches!(anchor, ChartAnchor::Sized { .. }) {
                    own.placement = Placement::Move;
                }
            }
        }
        let mut operations = Vec::new();
        if figures != self.figures(sheet) {
            operations.push(Operation::SetFigures { sheet, figures });
        }
        Ok(SheetsTransaction::new(label, operations))
    }

    pub(crate) fn apply_figures(
        &mut self,
        sheet: SheetId,
        figures: &[SheetFigure],
    ) -> Result<Operation, EditError> {
        self.check_rules_lock(sheet)?;
        let known = &mut self.sheet_layout(sheet)?.figures;
        Ok(Operation::SetFigures {
            sheet,
            figures: std::mem::replace(known, figures.to_vec()),
        })
    }
}
