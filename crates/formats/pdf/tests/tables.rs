//! Таблицы страниц: с сеткой, без неё и с продолжением на другой странице.
//! Образец сохранил LibreOffice из книги с двумя листами.

use ro_codecs::Limits;
use ro_pdf_format::{FoundTable, PdfFile, TableOptions};

fn read(sample: &str, options: &TableOptions) -> Vec<FoundTable> {
    let path = format!("{}/tests/samples/{sample}", env!("CARGO_MANIFEST_DIR"));
    let (file, _) = PdfFile::open(std::fs::read(path).unwrap(), Limits::default()).unwrap();
    file.tables(options).unwrap()
}

fn tables(options: &TableOptions) -> Vec<FoundTable> {
    let mut all = read("tables.pdf", options);
    all.retain(|own| !own.is_page);
    all
}

#[test]
fn a_drawn_grid_keeps_merged_cells() {
    let all = read("tables.pdf", &TableOptions::default());
    assert!(all[0].is_page && all[0].rows[0][0] == "Price list");
    let wanted = [
        ["Item", "Price", ""],
        ["", "Old", "New"],
        ["Green tea", "5", "6"],
        ["Coffee beans", "12.5", "14"],
    ];
    assert_eq!(all[1].rows, wanted);
}

#[test]
fn a_table_without_lines_goes_on_to_the_next_page() {
    let all = tables(&TableOptions::default());
    assert_eq!(all.len(), 2);
    let long = &all[1];
    assert_eq!((long.first, long.last, long.rows.len()), (1, 2, 70));
    assert_eq!(long.rows[0], ["Date", "City", "Total"]);
    assert_eq!(long.rows[1], ["3/3/2026", "Pskov", "14"]);
    assert_eq!(long.rows[46], ["20/12/2026", "Pskov", "329"]);
}

#[test]
fn options_choose_pages_and_kinds() {
    let apart = TableOptions {
        joins_pages: false,
        ..TableOptions::default()
    };
    assert_eq!(tables(&apart).len(), 3);
    let drawn = TableOptions {
        needs_borders: true,
        ..TableOptions::default()
    };
    assert_eq!(tables(&drawn).len(), 1);
    let second = TableOptions {
        first: 1,
        last: 2,
        ..TableOptions::default()
    };
    let pages: Vec<usize> = read("tables.pdf", &second)
        .iter()
        .map(|own| own.first)
        .collect();
    assert_eq!(pages, [1, 1]);
}

#[test]
fn text_in_columns_stays_text() {
    let all = read("columns.pdf", &TableOptions::default());
    assert_eq!(all.len(), 1);
    assert!(all[0].is_page);
}
