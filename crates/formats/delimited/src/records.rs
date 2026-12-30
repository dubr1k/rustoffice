//! Деление текста на записи и поля, RFC 4180.

use crate::DelimitedError;

/// Разделители по порядку предпочтения. Запятая последняя: она встречается и
/// в тексте, и в числах.
pub const DELIMITERS: [char; 4] = ['\t', ';', '|', ','];
/// По стольким записям определяется разделитель.
const SAMPLE: usize = 64;
/// Доля записей с одинаковым числом полей, при которой разделитель верен.
const SURE: f64 = 0.9;

/// Записи по порядку. Пустая строка — запись с одним пустым полем.
pub fn records(text: &str, delimiter: char) -> Result<Vec<Vec<String>>, DelimitedError> {
    let mut output = Vec::new();
    let mut reader = Reader::new(text, delimiter);
    while let Some(record) = reader.next_record()? {
        output.push(record);
    }
    Ok(output)
}

struct Reader<'t> {
    rest: &'t str,
    delimiter: char,
    line: usize,
}

impl<'t> Reader<'t> {
    fn new(text: &'t str, delimiter: char) -> Self {
        Self {
            rest: text,
            delimiter,
            line: 1,
        }
    }

    fn next_record(&mut self) -> Result<Option<Vec<String>>, DelimitedError> {
        if self.rest.is_empty() {
            return Ok(None);
        }
        let mut record = Vec::new();
        loop {
            record.push(self.field()?);
            if let Some(rest) = self.rest.strip_prefix(self.delimiter) {
                self.rest = rest;
                continue;
            }
            let ends = ["\r\n", "\n", "\r"];
            if let Some(rest) = ends.iter().find_map(|end| self.rest.strip_prefix(end)) {
                self.rest = rest;
                self.line += 1;
            }
            return Ok(Some(record));
        }
    }

    fn field(&mut self) -> Result<String, DelimitedError> {
        let mut output = String::new();
        if let Some(quoted) = self.rest.strip_prefix('"') {
            let start = self.line;
            let mut rest = quoted;
            loop {
                let Some(end) = rest.find('"') else {
                    return Err(DelimitedError::OpenQuote(start));
                };
                let (text, after) = (&rest[..end], &rest[end + 1..]);
                let mut lines = text;
                while let Some((_, rest)) = split_line(lines) {
                    self.line += 1;
                    lines = rest;
                }
                output.push_str(text);
                match after.strip_prefix('"') {
                    Some(after) => {
                        output.push('"');
                        rest = after;
                    }
                    None => {
                        self.rest = after;
                        break;
                    }
                }
            }
        }
        // Обычное поле или текст после закрывающей кавычки.
        let ends = |symbol: char| symbol == self.delimiter || matches!(symbol, '\r' | '\n');
        let end = self.rest.find(ends).unwrap_or(self.rest.len());
        output.push_str(&self.rest[..end]);
        self.rest = &self.rest[end..];
        Ok(output)
    }
}

fn split_line(text: &str) -> Option<(&str, &str)> {
    let index = text.find(['\r', '\n'])?;
    let rest = &text[index..];
    let rest = rest.strip_prefix("\r\n").unwrap_or(&rest[1..]);
    Some((&text[..index], rest))
}

/// Первая строка `sep=;`, которой Excel сообщает разделитель.
pub(crate) fn declared(text: &str) -> Option<(char, &str)> {
    let (line, rest) = split_line(text).unwrap_or((text, ""));
    let mut symbols = line.strip_prefix("sep=")?.chars();
    let (delimiter, None) = (symbols.next()?, symbols.next()) else {
        return None;
    };
    Some((delimiter, rest))
}

/// Разделитель, который даёт ровные записи.
pub(crate) fn guess(text: &str) -> char {
    let mut best = (0.0, ',');
    for delimiter in DELIMITERS {
        let (share, fields) = regularity(text, delimiter);
        if fields < 2 {
            continue;
        }
        if share >= SURE {
            return delimiter;
        }
        if share > best.0 {
            best = (share, delimiter);
        }
    }
    best.1
}

/// Самое частое число полей и доля записей с ним.
fn regularity(text: &str, delimiter: char) -> (f64, usize) {
    let mut reader = Reader::new(text, delimiter);
    let mut counts: Vec<usize> = Vec::new();
    while counts.len() < SAMPLE {
        // Незакрытая кавычка: по прочитанному судить уже можно.
        let Ok(Some(record)) = reader.next_record() else {
            break;
        };
        if record.iter().any(|field| !field.is_empty()) {
            counts.push(record.len());
        }
    }
    let share = |fields: usize| {
        let same = counts.iter().filter(|count| **count == fields).count();
        same as f64 / counts.len() as f64
    };
    let known = counts.iter().filter(|count| **count > 1);
    let known = known.map(|count| (share(*count), *count));
    known
        .max_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)))
        .unwrap_or((0.0, 1))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quotes_and_line_ends() {
        let text = "a,\"b, \"\"c\"\"\",\r\n\"две\nстроки\",x\n\nпоследняя";
        let known = records(text, ',').unwrap();
        assert_eq!(known[0], ["a", "b, \"c\"", ""]);
        assert_eq!(known[1], ["две\nстроки", "x"]);
        assert_eq!(known[2], [""]);
        assert_eq!(known[3], ["последняя"]);
        let open = records("a\nb,\"c\n", ',');
        assert_eq!(open, Err(DelimitedError::OpenQuote(2)));
        for ending in ["\r", "\n", "\r\n"] {
            let input = format!("\"a{ending}b\"{ending}\"c");
            assert_eq!(records(&input, ','), Err(DelimitedError::OpenQuote(3)));
        }
    }

    #[test]
    fn delimiter_is_found() {
        assert_eq!(guess("Город;Сумма\nМосква;1,5\nКазань;2,5\n"), ';');
        assert_eq!(guess("a,b\n\"x;y\",2\n3,4\n"), ',');
        assert_eq!(guess("a\tb, c\n1\t2\n"), '\t');
        assert_eq!(guess("один столбец\nбез разделителя\n"), ',');
        assert_eq!(declared("sep=|\r\na|b"), Some(('|', "a|b")));
        assert_eq!(declared("sep=|\ra|b"), Some(('|', "a|b")));
        assert_eq!(declared("sep=;;\na"), None);
    }
}
