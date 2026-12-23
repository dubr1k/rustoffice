//! Параметры печати: `Worksheet.PageSetup`.

use ro_basic::value::Value;
use ro_basic::{Fault, Given};
use ro_calc::SheetId;
use ro_i18n::Phrase;
use ro_sheets::{Paper, PrintScale, PrintSetup, SheetLine};

use super::Excel;
use super::address::fixed;
use crate::given::nothing;

const AREA: Phrase = Phrase::new(
    "область печати и повторяемые строки записывают адресом этого листа",
    "the print area and the repeated rows take an address on this sheet",
);

/// Левая, средняя и правая части колонтитула в записи Excel.
fn sections(text: &str) -> [String; 3] {
    let mut output: [String; 3] = Default::default();
    let (mut part, mut letters) = (1, text.chars().peekable());
    while let Some(letter) = letters.next() {
        if letter != '&' {
            output[part].push(letter);
            continue;
        }
        match letters.next() {
            Some('L') => part = 0,
            Some('C') => part = 1,
            Some('R') => part = 2,
            Some(code) => {
                output[part].push('&');
                output[part].push(code);
                // Имя шрифта в кавычках кодов не содержит.
                if code == '"' {
                    for own in letters.by_ref() {
                        output[part].push(own);
                        if own == '"' {
                            break;
                        }
                    }
                }
            }
            None => output[part].push('&'),
        }
    }
    output
}

fn band([left, center, right]: &[String; 3]) -> String {
    let own = [('L', left), ('C', center), ('R', right)].into_iter();
    let own = own.filter(|(_, text)| !text.is_empty());
    own.map(|(code, text)| format!("&{code}{text}")).collect()
}

/// Какое из полей хранит свойство.
fn margin(member: &str) -> Option<usize> {
    let names = [
        "leftmargin",
        "rightmargin",
        "topmargin",
        "bottommargin",
        "headermargin",
        "footermargin",
    ];
    names.iter().position(|own| *own == member)
}

fn section(member: &str) -> Option<(bool, usize)> {
    Some(match member {
        "leftheader" => (true, 0),
        "centerheader" => (true, 1),
        "rightheader" => (true, 2),
        "leftfooter" => (false, 0),
        "centerfooter" => (false, 1),
        "rightfooter" => (false, 2),
        _ => return None,
    })
}

impl Excel {
    pub(super) fn of_page(
        &mut self,
        sheet: SheetId,
        member: &str,
        given: &[Given],
    ) -> Result<Value, Fault> {
        nothing(given)?;
        let own = &self.book().layout(sheet).ok_or(Fault::OBJECT)?.print;
        if let Some(index) = margin(member) {
            return Ok(Value::Double(own.margins[index] * 72.0));
        }
        if let Some((is_header, part)) = section(member) {
            let text = if is_header { &own.header } else { &own.footer };
            let parts = sections(text);
            return Ok(Value::from(parts[part].as_str()));
        }
        let count = |count: u32| match count {
            0 => Value::Boolean(false),
            count => Value::count(count as usize),
        };
        let titles = |line| {
            let text = own.titles_text(line);
            let range = ro_calc::Range::parse(&text);
            Value::text(range.map_or(text, |own| fixed(own, true, true)))
        };
        Ok(match member {
            "orientation" => Value::Long(if own.is_landscape { 2 } else { 1 }),
            "papersize" => Value::Long(own.paper as i32),
            "zoom" => match own.scale {
                PrintScale::Percent(own) => count(own),
                PrintScale::Fit { .. } => Value::Boolean(false),
            },
            "fittopageswide" | "fittopagestall" => match own.scale {
                PrintScale::Fit { wide, tall } => count(if member == "fittopageswide" {
                    wide
                } else {
                    tall
                }),
                PrintScale::Percent(_) => Value::Long(1),
            },
            "centerhorizontally" => Value::Boolean(own.is_centered[0]),
            "centervertically" => Value::Boolean(own.is_centered[1]),
            "printgridlines" => Value::Boolean(own.has_grid),
            "printheadings" => Value::Boolean(own.has_headings),
            "order" => Value::Long(if own.goes_across { 2 } else { 1 }),
            "printarea" => {
                let areas = own.areas.iter().map(|own| fixed(*own, true, true));
                Value::text(areas.collect::<Vec<_>>().join(","))
            }
            "printtitlerows" => titles(SheetLine::Rows),
            "printtitlecolumns" => titles(SheetLine::Columns),
            _ => return Err(Fault::MEMBER.about(member)),
        })
    }

    pub(super) fn set_page(
        &mut self,
        sheet: SheetId,
        member: &str,
        value: &Value,
    ) -> Result<(), Fault> {
        let mut own: PrintSetup = {
            let layout = self.book().layout(sheet);
            layout.ok_or(Fault::OBJECT)?.print.clone()
        };
        let value = self.plain(value)?;
        // `False` у масштаба и числа страниц значит «не ограничено».
        let count = |value: &Value| match value {
            Value::Boolean(false) => Ok(0),
            own => u32::try_from(own.whole()?).map_err(|_| Fault::ARGUMENT),
        };
        if let Some(index) = margin(member) {
            own.margins[index] = self.number(&value)? / 72.0;
        } else if let Some((is_header, part)) = section(member) {
            let text = if is_header {
                &mut own.header
            } else {
                &mut own.footer
            };
            let mut parts = sections(text);
            parts[part] = self.text(&value)?;
            *text = band(&parts);
        } else {
            match member {
                "orientation" => own.is_landscape = value.whole()? == 2,
                "papersize" => {
                    let code = count(&value)?;
                    own.paper = Paper::of(code).ok_or(Fault::ARGUMENT)?.code;
                }
                "zoom" => match count(&value)? {
                    // Число страниц могли задать раньше.
                    0 => {
                        if let PrintScale::Percent(_) = own.scale {
                            own.scale = PrintScale::Fit { wide: 1, tall: 1 };
                        }
                    }
                    percent => own.scale = PrintScale::Percent(percent),
                },
                "fittopageswide" | "fittopagestall" => {
                    let (mut wide, mut tall) = match own.scale {
                        PrintScale::Fit { wide, tall } => (wide, tall),
                        PrintScale::Percent(_) => (1, 1),
                    };
                    match member {
                        "fittopageswide" => wide = count(&value)?,
                        _ => tall = count(&value)?,
                    }
                    own.scale = match (wide, tall) {
                        (0, 0) => PrintScale::Percent(100),
                        _ => PrintScale::Fit { wide, tall },
                    };
                }
                "centerhorizontally" => own.is_centered[0] = self.truth(&value)?,
                "centervertically" => own.is_centered[1] = self.truth(&value)?,
                "printgridlines" => own.has_grid = self.truth(&value)?,
                "printheadings" => own.has_headings = self.truth(&value)?,
                "order" => own.goes_across = value.whole()? == 2,
                "printarea" | "printtitlerows" | "printtitlecolumns" => {
                    let text = match &value {
                        Value::Boolean(false) => String::new(),
                        own => self.text(own)?,
                    };
                    let text = text.replace('$', "");
                    let done = match member {
                        "printarea" => own.with_areas(&text),
                        "printtitlerows" => own.with_titles(SheetLine::Rows, &text),
                        _ => own.with_titles(SheetLine::Columns, &text),
                    };
                    own = done.ok_or_else(|| self.unsupported(AREA))?;
                }
                // Чёрно-белая печать, черновик и качество в модель не входят и
                // на содержимое не влияют.
                "blackandwhite"
                | "draft"
                | "printquality"
                | "firstpagenumber"
                | "printcomments"
                | "printerrors"
                | "scalewithdocheaderfooter"
                | "alignmarginsheaderfooter" => return Ok(()),
                _ => return Err(Fault::MEMBER.about(member)),
            }
        }
        let edit = self.book().set_print(sheet, own);
        self.commit(edit)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bands_are_split_and_joined() {
        let parts = sections("&LОтчёт&C&\"Arial,Bold\"&P&RR&&D");
        assert_eq!(parts, ["Отчёт", "&\"Arial,Bold\"&P", "R&&D"]);
        assert_eq!(band(&parts), "&LОтчёт&C&\"Arial,Bold\"&P&RR&&D");
    }
}
