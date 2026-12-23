//! Формула после записи токенами и чтения остаётся прежней.

use ro_calc::Cell;
use ro_calc::syntax::{SheetSpec, StructuredRef};
use ro_ptg::{Body, Kind, Layout, Listed, NameLink, Names, Registry, Source, TableNames, Target};

/// Книга с двумя листами, таблицей и растущим списком имён.
struct Book {
    names: Vec<String>,
    table: TableNames,
}

impl Book {
    fn new() -> Self {
        Self {
            names: vec!["Ставка".to_owned()],
            table: TableNames {
                name: "Sales".to_owned(),
                columns: vec!["Item".to_owned(), "Price".to_owned(), "Total".to_owned()],
            },
        }
    }

    fn index(&mut self, name: &str) -> u32 {
        let known = self.names.iter().position(|own| own == name);
        let index = known.unwrap_or_else(|| {
            self.names.push(name.to_owned());
            self.names.len() - 1
        });
        index as u32 + 1
    }
}

impl Registry for Book {
    fn link(&mut self, sheets: &SheetSpec) -> Option<u16> {
        ["Data", "Итоги"]
            .iter()
            .position(|name| *name == sheets.first)
            .map(|index| index as u16)
    }

    fn name(&mut self, _: Option<&SheetSpec>, name: &str) -> Option<NameLink> {
        Some(NameLink::Own(self.index(name)))
    }

    fn function(&mut self, name: &str) -> Option<NameLink> {
        Some(NameLink::Own(self.index(name)))
    }

    fn table(&mut self, reference: &StructuredRef) -> Option<Listed> {
        let index = |name: &str| {
            let position = self.table.columns.iter().position(|own| own == name);
            position.map(|index| index as u16)
        };
        let columns = match &reference.columns {
            None => None,
            Some((first, last)) => {
                let first = index(first)?;
                Some((first, last.as_deref().map_or(Some(first), index)?))
            }
        };
        Some(Listed {
            link: 0,
            id: 1,
            columns,
        })
    }
}

impl Names for Book {
    fn sheets(&self, link: u16) -> Option<Option<SheetSpec>> {
        let name = *["Data", "Итоги"].get(usize::from(link))?;
        Some(Some(SheetSpec {
            book: None,
            first: name.to_owned(),
            last: None,
        }))
    }

    fn name(&self, index: u32) -> Option<(Option<SheetSpec>, String)> {
        let name = self.names.get(index as usize - 1)?;
        Some((None, name.clone()))
    }

    fn outer_name(&self, _: u16, _: u32) -> Option<(Option<SheetSpec>, String)> {
        None
    }

    fn table(&self, id: u32) -> Option<&TableNames> {
        (id == 1).then_some(&self.table)
    }
}

fn round(text: &str, layout: Layout, kind: Kind) -> Option<String> {
    let mut book = Book::new();
    let origin = Cell::new(4, 2);
    let encoded = Target {
        layout,
        registry: &mut book,
        kind,
        origin,
    }
    .write(text)?;
    let source = Source {
        layout,
        names: &book,
        origin,
        is_name: kind == Kind::Name,
    };
    match source.read(&encoded.tokens, &encoded.extra)? {
        Body::Text(text) => Some(text),
        _ => None,
    }
}

const COMMON: &[&str] = &[
    "1+2*3-4/5^2",
    "-A1%",
    "(A1+B2)*$C$3",
    "\"текст \"\"в кавычках\"\"\"&A1",
    "SUM(A1:B5,Data!C1,1.5)",
    "IF(A1>0,\"да\",\"нет\")",
    "IF(A1,B1)",
    "CHOOSE(A1,1,B2:B3,{1,2;3,\"x\"})",
    "VLOOKUP(A1,Итоги!$A:$C,3,FALSE)",
    "SUM(1:3)",
    "Ставка*2",
    "SUM((A1:B2,C3))",
    "SUM(A1:INDEX(B:B,3))",
    "PMT(0.05,12,,,1)",
    "TODAY()-#N/A",
    "Моя.Функция(A1,2)",
];

#[test]
fn keeps_common_formulas_in_both_layouts() {
    for layout in [Layout::Biff8, Layout::Biff12] {
        for kind in [Kind::Cell, Kind::Array, Kind::Name, Kind::Rule] {
            for text in COMMON {
                assert_eq!(
                    round(text, layout, kind).as_deref(),
                    Some(*text),
                    "{layout:?} {kind:?}"
                );
            }
        }
    }
}

#[test]
fn keeps_new_functions_and_tables_in_xlsb() {
    for text in [
        "_xlfn.XLOOKUP(A1,B1:B3,C1:C3)",
        "_xlfn.LET(_xlpm.x,A1,_xlpm.x*2)",
        "_xlfn.LAMBDA(_xlpm.a,_xlop.b,_xlpm.a+_xlpm.b)",
        "SUM(_xlfn.ANCHORARRAY(A1))",
        "_xlfn.SINGLE(A1:A3)",
        "SUM(Sales[Price])",
        "Sales[[#This Row],[Price]:[Total]]",
        "IFERROR(A1/B1,0)",
        "COUNTIFS(A1:A9,1,B1:B9,2)",
        "XFD1048576",
    ] {
        assert_eq!(
            round(text, Layout::Biff12, Kind::Cell).as_deref(),
            Some(text)
        );
    }
}

#[test]
fn refuses_addresses_outside_the_old_sheet() {
    assert_eq!(round("A65537", Layout::Biff8, Kind::Cell), None);
    assert_eq!(round("IW1", Layout::Biff8, Kind::Cell), None);
}

#[test]
fn writes_known_bytes() {
    let mut book = Book::new();
    let mut target = Target {
        layout: Layout::Biff8,
        registry: &mut book,
        kind: Kind::Cell,
        origin: Cell::new(0, 0),
    };
    // Запись SUM(A1:B2)*2 в Excel 97.
    let encoded = target.write("SUM(A1:B2)*2").unwrap();
    assert_eq!(
        encoded.tokens,
        [
            0x25, 0, 0, 1, 0, 0x00, 0xC0, 0x01, 0xC0, 0x42, 1, 4, 0, 0x1E, 2, 0, 0x05
        ]
    );
}

#[test]
fn long_sums_do_not_exhaust_the_stack() {
    let text = vec!["A1"; 2000].join("+");
    assert_eq!(
        round(&text, Layout::Biff12, Kind::Cell).as_deref(),
        Some(text.as_str())
    );
}

#[test]
fn damaged_tokens_are_refused() {
    let book = Book::new();
    let source = Source {
        layout: Layout::Biff12,
        names: &book,
        origin: Cell::new(0, 0),
        is_name: false,
    };
    for tokens in [
        &[][..],
        &[0x03],
        &[0x1E, 1],
        &[0x22, 200, 4, 0],
        &[0x20; 16],
        &[0x19, 0x04, 0xFF, 0xFF],
    ] {
        assert_eq!(source.read(tokens, &[]), None);
    }
}
