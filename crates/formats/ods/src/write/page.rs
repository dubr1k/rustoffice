//! Страницы для печати.

use ro_codecs::xml::escape_text;
use ro_sheets::{BandFields, Paper, PrintScale, PrintSetup, band_sections};

use super::Writer;
use super::look::size;
use crate::FIELDS;

/// Знаки из области частного использования на месте полей колонтитула. Так код
/// Excel разбирает тот же код, что рисует страницу.
const MARK: u32 = 0xE000;

fn inches(size: f64) -> String {
    self::size(size * 72.0)
}

impl Writer<'_> {
    /// Стиль страницы листа. Возвращает имя образца.
    pub(super) fn master(&mut self, index: usize) -> String {
        let setup = &self.ledger.sheets[index].extras.print;
        let paper = Paper::of(setup.paper).or_else(|| Paper::of(Paper::A4));
        let (mut width, mut height) = paper.map_or((595.3, 841.9), |own| (own.width, own.height));
        if setup.is_landscape {
            (width, height) = (height, width);
        }
        let [left, right, mut top, mut bottom, header, footer] = setup.margins;
        // Расстояние от края до колонтитула — поле страницы, остальное место до
        // ячеек занимает сам колонтитул.
        let mut bands = [0.0; 2];
        if !setup.header.is_empty() {
            bands[0] = (top - header).max(0.2);
            top = header;
        }
        if !setup.footer.is_empty() {
            bands[1] = (bottom - footer).max(0.2);
            bottom = footer;
        }
        let mut look = format!(
            " fo:page-width=\"{}\" fo:page-height=\"{}\" style:print-orientation=\"{}\" \
             fo:margin-left=\"{}\" fo:margin-right=\"{}\" fo:margin-top=\"{}\" fo:margin-bottom=\"{}\"",
            size(width),
            size(height),
            if setup.is_landscape {
                "landscape"
            } else {
                "portrait"
            },
            inches(left),
            inches(right),
            inches(top),
            inches(bottom)
        );
        look += &match setup.scale {
            PrintScale::Percent(share) => format!(" style:scale-to=\"{share}%\""),
            PrintScale::Fit { wide, tall } => {
                format!(" style:scale-to-X=\"{wide}\" style:scale-to-Y=\"{tall}\"")
            }
        };
        look += match setup.is_centered {
            [true, true] => " style:table-centering=\"both\"",
            [true, false] => " style:table-centering=\"horizontal\"",
            [false, true] => " style:table-centering=\"vertical\"",
            _ => " style:table-centering=\"none\"",
        };
        look += match setup.goes_across {
            true => " style:print-page-order=\"ltr\"",
            false => " style:print-page-order=\"ttb\"",
        };
        // Чего здесь нет, того LibreOffice не печатает, в том числе нулей.
        let mut shown = String::from("objects charts drawings zero-values");
        for (name, is_on) in [("grid", setup.has_grid), ("headers", setup.has_headings)] {
            if is_on {
                shown += &format!(" {name}");
            }
        }
        look += &format!(" style:print=\"{shown}\"");
        let number = index + 1;
        self.layouts += &format!(
            "<style:page-layout style:name=\"pm{number}\"><style:page-layout-properties{look}/>"
        );
        let mut content = String::new();
        let texts = [("header", &setup.header), ("footer", &setup.footer)];
        for ((name, code), height) in texts.into_iter().zip(bands) {
            self.layouts += &format!(
                "<style:{name}-style><style:header-footer-properties fo:min-height=\"{0}\" svg:height=\"{0}\" fo:margin=\"0pt\"/></style:{name}-style>",
                inches(height)
            );
            // Без явного отказа LibreOffice поставит свой колонтитул.
            content += &match code.is_empty() {
                true => format!("<style:{name} style:display=\"false\"/>"),
                false => format!("<style:{name}>{}</style:{name}>", band(code)),
            };
        }
        self.layouts += "</style:page-layout>";
        self.masters += &format!(
            "<style:master-page style:name=\"Page{number}\" style:page-layout-name=\"pm{number}\">{content}</style:master-page>"
        );
        format!("Page{number}")
    }
}

/// Колонтитул тремя частями. Поля страницы остаются полями.
fn band(code: &str) -> String {
    let mark = |index: usize| {
        char::from_u32(MARK + index as u32)
            .unwrap_or(' ')
            .to_string()
    };
    // Номера страниц — числа, поэтому их места отмечаются раньше разбора.
    let mut marked = String::new();
    let mut symbols = code.chars().take(PrintSetup::MAX_BAND);
    while let Some(symbol) = symbols.next() {
        if symbol != '&' {
            marked.push(symbol);
            continue;
        }
        let Some(own) = symbols.next() else { break };
        match own {
            'P' => marked += &mark(0),
            'N' => marked += &mark(1),
            own => {
                marked.push('&');
                marked.push(own);
            }
        }
    }
    let fields = BandFields {
        page: 0,
        pages: 0,
        date: mark(2),
        time: mark(3),
        sheet: mark(4),
        file: mark(5),
        folder: mark(6),
    };
    let sections = band_sections(&marked, &fields);
    let names = ["region-left", "region-center", "region-right"];
    let parts = names.iter().zip(sections).map(|(name, runs)| {
        let text: String = runs.iter().map(|run| run.text.as_str()).collect();
        let lines = text
            .split('\n')
            .map(|line| format!("<text:p>{}</text:p>", fields_in(line)));
        format!("<style:{name}>{}</style:{name}>", lines.collect::<String>())
    });
    parts.collect()
}

fn fields_in(line: &str) -> String {
    let mut output = String::new();
    for symbol in line.chars() {
        let field = u32::from(symbol).checked_sub(MARK);
        let field = field.and_then(|index| FIELDS.get(index as usize));
        output += &match field {
            Some((_, name)) => format!("<text:{name}/>"),
            None if symbol.is_control() => String::new(),
            None => escape_text(symbol.encode_utf8(&mut [0; 4])),
        };
    }
    output
}
