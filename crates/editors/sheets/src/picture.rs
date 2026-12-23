//! Рисунки поверх листа: место, описание и вставка.

use std::collections::hash_map::DefaultHasher;
use std::fmt;
use std::hash::{Hash, Hasher};
use std::sync::Arc;

use ro_calc::{Cell, CellKey, SheetId};
use ro_i18n::Phrase;

use crate::anchors::{SMALLEST, check_anchor, moved, resized};
use crate::{ChartAnchor, Corner, EditError, Operation, Placement, SheetsTransaction, Workbook};

/// Больше этого новый рисунок не занимает, в пунктах.
const LARGEST: (f64, f64) = (480.0, 360.0);

const UNKNOWN: Phrase = Phrase::new(
    "такого рисунка на листе нет",
    "no such picture on the sheet",
);
const FORMAT: Phrase = Phrase::new(
    "вставить можно только PNG или JPEG",
    "only PNG and JPEG images can be inserted",
);
const LABEL: Phrase = Phrase::new(
    "уберите управляющие символы из описания",
    "remove control characters from the description",
);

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
pub struct PictureId(pub u32);

/// Содержимое вставленного файла.
#[derive(Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct PictureData(pub Arc<[u8]>);

impl fmt::Debug for PictureData {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "PictureData({} Б)", self.0.len())
    }
}

#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct SheetPicture {
    pub id: PictureId,
    pub name: String,
    /// Описание для программ чтения с экрана.
    pub description: String,
    pub anchor: ChartAnchor,
    pub placement: Placement,
    /// Обрезанная часть слева, сверху, справа и снизу в стотысячных долях.
    pub crop: [i32; 4],
    /// Поворот по часовой стрелке в шестидесятитысячных долях градуса.
    pub rotation: i64,
    /// Отражение слева направо и сверху вниз.
    pub flips: (bool, bool),
    /// Имя изображения: часть файла или вставленные данные.
    pub resource: String,
    pub data: Option<PictureData>,
    /// Номер привязки в исходном файле.
    pub origin: Option<usize>,
}

impl SheetPicture {
    /// Ячейка под левым верхним углом.
    pub fn cell(&self) -> Cell {
        let (ChartAnchor::Cells { from, .. } | ChartAnchor::Sized { from, .. }) = &self.anchor;
        from.cell
    }

    /// Стоит ли рисунок на боку. Место на листе тогда занимает повёрнутая рамка.
    pub fn is_sideways(&self) -> bool {
        let quarter = (self.rotation.rem_euclid(21_600_000) + 2_700_000) / 5_400_000;
        quarter % 2 == 1
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum PictureEdit {
    /// Новое место, посчитанное по экрану.
    Place(ChartAnchor),
    /// Переносит угол к ячейке. Рисунок, растянутый по ячейкам, занимает
    /// столько же строк и столбцов.
    Move(Cell),
    /// Размер в пунктах. Рисунок перестаёт тянуться вместе с ячейками.
    Size(f64, f64),
    Describe(String),
    Remove,
}

pub(crate) fn description(text: &str) -> Result<String, EditError> {
    match text
        .chars()
        .any(|symbol| symbol.is_control() && symbol != '\n')
    {
        true => Err(EditError::Rule(LABEL)),
        false => Ok(text.to_owned()),
    }
}

impl Workbook {
    pub fn pictures(&self, sheet: SheetId) -> &[SheetPicture] {
        self.layout(sheet)
            .map_or(&[], |layout| layout.pictures.as_slice())
    }

    pub fn picture(&self, id: PictureId) -> Option<(SheetId, &SheetPicture)> {
        self.layouts.iter().find_map(|layout| {
            let found = layout.pictures.iter().find(|own| own.id == id)?;
            Some((layout.id, found))
        })
    }

    pub(crate) fn free_picture(&self) -> u32 {
        let known = self.layouts.iter().flat_map(|layout| &layout.pictures);
        self.lane.next(known.map(|own| own.id.0).chain([0]))
    }

    /// Кладёт изображение углом на ячейку. `orientation` — поворот снимка из
    /// EXIF, размер в точках задан уже с ним.
    pub fn insert_picture(
        &self,
        at: CellKey,
        data: Arc<[u8]>,
        (width, height): (u32, u32),
        orientation: u8,
        label: &str,
    ) -> Result<SheetsTransaction, EditError> {
        let extension = if data.starts_with(b"\x89PNG\r\n\x1a\n") {
            "png"
        } else if data.starts_with(&[255, 216, 255]) {
            "jpeg"
        } else {
            return Err(EditError::Rule(FORMAT));
        };
        // Точка экрана — три четверти пункта.
        let (width, height) = (f64::from(width) * 0.75, f64::from(height) * 0.75);
        let scale = (LARGEST.0 / width).min(LARGEST.1 / height).min(1.0);
        let anchor = check_anchor(ChartAnchor::Sized {
            from: Corner {
                cell: at.cell,
                ..Corner::default()
            },
            width: (width * scale).max(SMALLEST),
            height: (height * scale).max(SMALLEST),
        })?;
        let (quarters, is_mirrored) = match orientation {
            2 => (0, true),
            3 => (2, false),
            4 => (2, true),
            5 => (3, true),
            6 => (1, false),
            7 => (1, true),
            8 => (3, false),
            _ => (0, false),
        };
        let mut pictures = self.pictures(at.sheet).to_vec();
        let title = |number: usize| format!("Picture {number}");
        let name = (pictures.len() + 1..)
            .map(title)
            .find(|name| !pictures.iter().any(|own| own.name == *name));
        let mut hash = DefaultHasher::new();
        data.hash(&mut hash);
        pictures.push(SheetPicture {
            id: PictureId(self.free_picture()),
            name: name.unwrap_or_default(),
            description: description(label)?,
            anchor,
            placement: Placement::Move,
            crop: [0; 4],
            rotation: quarters * 5_400_000,
            flips: (is_mirrored, false),
            resource: format!("new/{:016x}.{extension}", hash.finish()),
            data: Some(PictureData(data)),
            origin: None,
        });
        let sheet = at.sheet;
        let label = Phrase::new("Вставка рисунка", "Insert picture");
        let operation = Operation::SetPictures { sheet, pictures };
        Ok(SheetsTransaction::single(label, operation))
    }

    pub fn edit_picture(
        &self,
        id: PictureId,
        edit: &PictureEdit,
    ) -> Result<SheetsTransaction, EditError> {
        let (sheet, _) = self.picture(id).ok_or(EditError::Rule(UNKNOWN))?;
        let mut pictures = self.pictures(sheet).to_vec();
        let index = pictures.iter().position(|own| own.id == id);
        let index = index.ok_or(EditError::Rule(UNKNOWN))?;
        let own = &mut pictures[index];
        let anchor = match edit {
            PictureEdit::Place(anchor) => Some(*anchor),
            PictureEdit::Move(cell) => Some(moved(own.anchor, *cell)),
            PictureEdit::Size(width, height) => Some(resized(own.anchor, *width, *height)),
            PictureEdit::Describe(text) => {
                own.description = description(text)?;
                None
            }
            PictureEdit::Remove => {
                pictures.remove(index);
                None
            }
        };
        if let Some(anchor) = anchor {
            let anchor = check_anchor(anchor)?;
            let own = &mut pictures[index];
            if own.anchor != anchor {
                own.anchor = anchor;
                // Размер без второго угла не зависит от ячеек, место — зависит.
                if matches!(anchor, ChartAnchor::Sized { .. }) {
                    own.placement = Placement::Move;
                }
            }
        }
        let label = match edit {
            PictureEdit::Place(_) | PictureEdit::Move(_) => {
                Phrase::new("Место рисунка", "Move picture")
            }
            PictureEdit::Size(..) => Phrase::new("Размер рисунка", "Resize picture"),
            PictureEdit::Describe(_) => Phrase::new("Описание рисунка", "Picture description"),
            PictureEdit::Remove => Phrase::new("Удаление рисунка", "Delete picture"),
        };
        let mut operations = Vec::new();
        if pictures != self.pictures(sheet) {
            operations.push(Operation::SetPictures { sheet, pictures });
        }
        Ok(SheetsTransaction::new(label, operations))
    }

    pub(crate) fn apply_pictures(
        &mut self,
        sheet: SheetId,
        pictures: &[SheetPicture],
    ) -> Result<Operation, EditError> {
        self.check_rules_lock(sheet)?;
        let known = &mut self.sheet_layout(sheet)?.pictures;
        Ok(Operation::SetPictures {
            sheet,
            pictures: std::mem::replace(known, pictures.to_vec()),
        })
    }
}
