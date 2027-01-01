//! Книга Numbers. На её листе лежит несколько таблиц и фигур, а лист Excel —
//! это одна таблица. Поэтому каждая таблица получает свой лист.

mod drawing;
mod sheet;
mod words;

use ro_i18n::{Language, Phrase, tr};
use ro_ledger::{Ledger, Sheet};
use ro_sheets::SheetVisibility;

use crate::IworkError;
use crate::draw::{Item, Kind, Place, Scene};
use crate::file::{File, Message};
use crate::ids;
use crate::lost::{Loss, Lost};
use crate::table::{Grid, Table};
use crate::text::Texts;
use drawing::Drawing;

/// Лист Numbers до разделения.
struct Page {
    id: u64,
    name: String,
    is_hidden: bool,
    /// Номер таблицы среди всех и её место.
    tables: Vec<(usize, Place)>,
    items: Vec<Item>,
}

fn sheet(file: &File, id: u64) -> Option<Message<'_>> {
    let own = file.object(id)?;
    match own.kind {
        ids::SHEET => Some(own.message),
        ids::FORM_SHEET => own.message.message(1),
        _ => None,
    }
}

/// Стоит ли объект правее или ниже таблицы: там он ничего не закроет.
fn is_beside(item: &Place, table: &Place, size: (f64, f64)) -> bool {
    let is_after = item.x >= table.x && item.y >= table.y;
    is_after && (item.x >= table.x + size.0 || item.y >= table.y + size.1)
}

/// Книга, замечания и таблицы, из которых получились её листы.
pub type Read = (Ledger, Vec<Phrase>, Vec<Source>);

/// За несколькими вкладками редактора может стоять один лист Numbers.
pub struct Source {
    pub sheet: u64,
    pub table: Option<u64>,
}

pub fn read(file: &File, language: Language) -> Result<Read, IworkError> {
    let root = file.get(Some(1), &[ids::DOCUMENT]);
    let root = root.ok_or(IworkError::Damaged)?;
    let mut lost = Lost::default();
    let mut texts = Texts::new(file);
    let mut tables: Vec<Table> = Vec::new();
    let mut grids: Vec<Grid> = Vec::new();
    // Номера таблиц в файле и таблицы по листам книги.
    let mut numbers: Vec<u64> = Vec::new();
    let mut places = Vec::new();
    let mut pages: Vec<Page> = Vec::new();
    for id in root.references(1) {
        let Some(own) = sheet(file, id) else {
            lost.add(Loss::Damaged);
            continue;
        };
        let mut page = Page {
            id,
            name: own.text(1).unwrap_or_default(),
            is_hidden: own.flag(25).unwrap_or(false),
            tables: Vec::new(),
            items: Vec::new(),
        };
        let first = tables.len();
        for id in own.references(2) {
            let mut scene = Scene {
                file,
                texts: &mut texts,
                keeper: &mut lost,
            };
            let Some(item) = scene.item(id) else {
                continue;
            };
            let Kind::Table(id) = item.kind else {
                page.items.push(item);
                continue;
            };
            let Some(table) = Table::read(file, id, &mut lost) else {
                lost.add(Loss::Damaged);
                continue;
            };
            page.tables.push((tables.len(), item.place));
            tables.push(table);
            numbers.push(id);
        }
        for table in &tables[first..] {
            let name = match page.tables.len() {
                1 => page.name.clone(),
                _ => format!("{} – {}", page.name, table.name),
            };
            grids.push(table.grid(name));
        }
        pages.push(page);
    }
    if pages.is_empty() {
        return Err(IworkError::Damaged);
    }
    unique(&mut grids);
    let mut ledger = Ledger::default();
    for page in pages {
        let visibility = match page.is_hidden {
            true => SheetVisibility::Hidden,
            false => SheetVisibility::Visible,
        };
        let mut items = page.items;
        for (order, (index, place)) in page.tables.iter().enumerate() {
            let table = &mut tables[*index];
            let books = (grids.as_slice(), *index);
            let mut own = sheet::fill(&mut ledger, (file, &mut texts), table, books, &mut lost);
            own.visibility = visibility;
            // Рядом с первой таблицей остаётся то, что стояло возле неё.
            if order == 0 {
                let width = (0..table.columns).map(|own| table.width(own)).sum();
                let height = (0..table.rows).map(|own| table.height(own)).sum();
                let beside: Vec<Item>;
                (beside, items) = items
                    .into_iter()
                    .partition(|own| is_beside(&own.place, place, (width, height)));
                let origin = (place.x, place.y);
                put(
                    &mut own,
                    &beside,
                    (file, &mut texts),
                    origin,
                    &mut lost,
                    &ledger,
                );
            }
            ledger.sheets.push(own);
            places.push(Source {
                sheet: page.id,
                table: Some(numbers[*index]),
            });
        }
        if items.is_empty() && !page.tables.is_empty() {
            continue;
        }
        let mut own = Sheet {
            name: match page.tables.is_empty() {
                true => page.name,
                false => format!("{} – {}", page.name, tr!(language, "объекты", "objects")),
            },
            visibility,
            hides_grid: true,
            ..Sheet::default()
        };
        put(
            &mut own,
            &items,
            (file, &mut texts),
            (0.0, 0.0),
            &mut lost,
            &ledger,
        );
        ledger.sheets.push(own);
        places.push(Source {
            sheet: page.id,
            table: None,
        });
    }
    if file.has_damage {
        lost.add(Loss::Damaged);
    }
    // Хотя бы один лист должен быть виден.
    let mut sheets = ledger.sheets.iter();
    match sheets.position(|own| own.visibility == SheetVisibility::Visible) {
        Some(index) => ledger.active = index,
        None => ledger.sheets[0].visibility = SheetVisibility::Visible,
    }
    ledger.fit_names();
    Ok((ledger, lost.phrases(), places))
}

/// Одинаковые имена листов различаются номером ещё до формул: иначе ссылка
/// привела бы на чужую таблицу.
fn unique(grids: &mut [Grid]) {
    let mut taken = std::collections::HashSet::new();
    for grid in grids {
        let mut name = grid.sheet.clone();
        let mut number = 2;
        while !taken.insert(name.to_lowercase()) {
            name = format!("{} {number}", grid.sheet);
            number += 1;
        }
        grid.sheet = name;
    }
}

fn put<'a>(
    sheet: &mut Sheet,
    items: &[Item],
    (file, texts): (&'a File, &mut Texts<'a>),
    origin: (f64, f64),
    lost: &mut Lost,
    ledger: &Ledger,
) {
    let mut drawing = Drawing {
        file,
        texts,
        keeper: lost,
        origin,
        index: ledger.sheets.len(),
    };
    for item in items {
        drawing.put(sheet, item);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn repeated_table_names_stay_apart() {
        let grid = |name: &str| Grid {
            sheet: name.to_owned(),
            ..Grid::default()
        };
        let mut grids = [grid("Лист – Таблица"), grid("Лист – таблица")];
        unique(&mut grids);
        assert_eq!(grids[1].sheet, "Лист – таблица 2");
    }
}
