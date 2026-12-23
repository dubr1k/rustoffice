//! Встроенные стили сводных. В файле лежит только имя стиля, поэтому вид
//! строится по цветам темы, как у таблиц.

use ro_calc::CellKey;

use super::{LineKind, PivotTable};
use crate::table::{line, mix};
use crate::{BorderLine, RuleFormat, Workbook};

impl Workbook {
    /// Что стиль сводной добавляет к ячейке.
    pub(crate) fn pivot_format(&self, key: CellKey) -> Option<RuleFormat> {
        let pivot = self.pivot_at(key)?;
        let style = pivot.style.as_deref()?;
        let (is_light, number) = match style.strip_prefix("PivotStyleLight") {
            Some(number) => (true, number),
            None => {
                let rest = style.strip_prefix("PivotStyleMedium");
                (
                    false,
                    rest.or_else(|| style.strip_prefix("PivotStyleDark"))?,
                )
            }
        };
        let number: usize = number.parse().ok()?;
        let theme = &self.theme;
        let color = number.checked_sub(1)? % 7;
        let accent = match color {
            0 => theme.dark,
            _ => theme.accents[color - 1],
        };
        let pale = mix(accent, theme.light, if color == 0 { 0.85 } else { 0.8 });
        let edge = mix(accent, theme.light, 0.4);
        let mut output = RuleFormat::default();
        match pivot.part(key) {
            Part::Header if is_light => {
                output.bold = Some(true);
                output.fill = Some(pale);
                output.borders[3] = line(BorderLine::Thin, edge);
            }
            Part::Header => {
                output.bold = Some(true);
                output.fill = Some(accent);
                output.color = Some(theme.light);
            }
            Part::Grand => {
                output.bold = Some(true);
                output.fill = is_light.then_some(pale);
                output.borders[2] = line(BorderLine::Thin, edge);
            }
            Part::Group => output.bold = Some(true),
            Part::Body => return None,
        }
        Some(output)
    }
}

enum Part {
    Header,
    Grand,
    /// Строка с итогом группы.
    Group,
    Body,
}

impl PivotTable {
    fn part(&self, key: CellKey) -> Part {
        if !self.range.contains(key.cell) {
            return Part::Body;
        }
        let row = (key.cell.row - self.range.start.row).checked_sub(self.header_rows);
        let Some(line) = row.map(|row| self.row_lines.get(row as usize)) else {
            return Part::Header;
        };
        match line {
            Some(line) if line.kind == LineKind::Grand => Part::Grand,
            Some(line) if line.path.len() < self.rows.len() => Part::Group,
            _ => Part::Body,
        }
    }
}
