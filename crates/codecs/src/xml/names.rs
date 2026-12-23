/// Приводит пространство имён ISO Strict к варианту Transitional.
///
/// Адаптеры сравнивают имена в одном виде, а при записи используют префиксы
/// исходного файла, поэтому сам документ остаётся в своём варианте.
pub fn normalize_namespace(uri: &str) -> &str {
    match uri {
        "http://purl.oclc.org/ooxml/wordprocessingml/main" => {
            "http://schemas.openxmlformats.org/wordprocessingml/2006/main"
        }
        "http://purl.oclc.org/ooxml/spreadsheetml/main" => {
            "http://schemas.openxmlformats.org/spreadsheetml/2006/main"
        }
        "http://purl.oclc.org/ooxml/presentationml/main" => {
            "http://schemas.openxmlformats.org/presentationml/2006/main"
        }
        "http://purl.oclc.org/ooxml/drawingml/main" => {
            "http://schemas.openxmlformats.org/drawingml/2006/main"
        }
        "http://purl.oclc.org/ooxml/drawingml/chart" => {
            "http://schemas.openxmlformats.org/drawingml/2006/chart"
        }
        "http://purl.oclc.org/ooxml/officeDocument/relationships" => {
            "http://schemas.openxmlformats.org/officeDocument/2006/relationships"
        }
        "http://purl.oclc.org/ooxml/officeDocument/math" => {
            "http://schemas.openxmlformats.org/officeDocument/2006/math"
        }
        other => other,
    }
}
