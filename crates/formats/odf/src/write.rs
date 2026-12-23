//! Сборка нового файла.

use std::collections::HashMap;
use std::sync::Arc;

use ro_codecs::xml::{escape_attribute, escape_text};
use ro_opc::build_archive;
use ro_properties::Properties;

use crate::{Family, OdfError, meta, names};

/// Объявления всех пространств для корня части.
pub static NAMESPACES: std::sync::LazyLock<String> = std::sync::LazyLock::new(|| {
    let known = names::KNOWN.iter();
    // Префикс `xml` объявлен самим языком.
    let known = known.filter(|(prefix, _)| !["xml", "manifest"].contains(prefix));
    known
        .map(|(prefix, address)| format!(" xmlns:{prefix}=\"{address}\""))
        .collect()
});

/// ` имя="значение"` с экранированием.
pub fn attribute(name: &str, value: &str) -> String {
    format!(" {name}=\"{}\"", escape_attribute(value))
}

/// Текст так, чтобы пробелы, табуляции и строки пережили чтение: подряд идущие
/// пробелы OpenDocument схлопывает. Управляющие знаки отбрасываются.
pub fn text(text: &str, is_after_space: bool) -> String {
    let mut output = String::new();
    let mut plain = String::new();
    let mut spaces = 0;
    let mut is_after = is_after_space;
    let flush = |output: &mut String, spaces: &mut usize, is_after: &mut bool| {
        if *spaces == 0 {
            return;
        }
        // Первый пробел обычный, если перед ним стоит знак.
        if !*is_after {
            output.push(' ');
            *spaces -= 1;
        }
        match *spaces {
            0 => {}
            1 => output.push_str("<text:s/>"),
            count => output.push_str(&format!("<text:s text:c=\"{count}\"/>")),
        }
        *spaces = 0;
        *is_after = true;
    };
    for symbol in text.chars() {
        if symbol == ' ' {
            output.push_str(&escape_text(&std::mem::take(&mut plain)));
            spaces += 1;
            continue;
        }
        flush(&mut output, &mut spaces, &mut is_after);
        match symbol {
            '\t' | '\n' => {
                output.push_str(&escape_text(&std::mem::take(&mut plain)));
                output.push_str(if symbol == '\t' {
                    "<text:tab/>"
                } else {
                    "<text:line-break/>"
                });
                is_after = true;
            }
            _ if symbol.is_control() => {}
            _ => {
                plain.push(symbol);
                is_after = false;
            }
        }
    }
    output.push_str(&escape_text(&plain));
    flush(&mut output, &mut spaces, &mut is_after);
    output
}

/// Целая часть файла с объявлениями пространств.
fn document(root: &str, inner: &str) -> String {
    format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<office:{root}{} office:version=\"1.3\">{inner}</office:{root}>",
        *NAMESPACES
    )
}

/// Одна настройка вида. Тип — `int`, `short`, `string` или `boolean`.
pub fn setting(name: &str, kind: &str, value: &str) -> String {
    format!(
        "<config:config-item{} config:type=\"{kind}\">{}</config:config-item>",
        attribute("config:name", name),
        escape_text(value)
    )
}

/// Собираемый файл.
#[derive(Debug, Default)]
pub struct Bundle {
    parts: Vec<(String, &'static str, Vec<u8>)>,
    pictures: HashMap<Arc<[u8]>, String>,
    charts: usize,
}

impl Bundle {
    /// Кладёт рисунок и возвращает его адрес. Одинаковые лежат один раз.
    pub fn picture(&mut self, data: &Arc<[u8]>, extension: &str) -> String {
        if let Some(name) = self.pictures.get(data) {
            return name.clone();
        }
        let kind = match extension {
            "png" => "image/png",
            "jpeg" => "image/jpeg",
            "gif" => "image/gif",
            "bmp" => "image/bmp",
            "tiff" => "image/tiff",
            "wmf" => "image/x-wmf",
            "emf" => "image/x-emf",
            "svg" => "image/svg+xml",
            _ => "application/octet-stream",
        };
        let name = format!("Pictures/image{}.{extension}", self.pictures.len() + 1);
        self.pictures.insert(Arc::clone(data), name.clone());
        self.add(&name, kind, data.to_vec());
        name
    }

    pub fn add(&mut self, name: &str, kind: &'static str, data: Vec<u8>) {
        self.parts.push((name.to_owned(), kind, data));
    }

    /// Кладёт вложенную диаграмму и возвращает её адрес.
    pub fn chart(&mut self, content: &str) -> String {
        self.charts += 1;
        let name = format!("Object {}", self.charts);
        // Папка объекта называет его вид, самой записи в архиве у неё нет.
        self.add(
            &format!("{name}/"),
            "application/vnd.oasis.opendocument.chart",
            Vec::new(),
        );
        let text = document("document-content", content);
        self.add(
            &format!("{name}/content.xml"),
            "text/xml",
            text.into_bytes(),
        );
        format!("./{name}")
    }

    /// Настройки вида.
    pub fn settings(&mut self, inner: &str) {
        let inner = format!("<office:settings>{inner}</office:settings>");
        let text = document("document-settings", &inner);
        self.add("settings.xml", "text/xml", text.into_bytes());
    }

    /// Готовый архив. `content` и `styles` — содержимое корневых элементов.
    pub fn finish(
        self,
        family: Family,
        content: &str,
        styles: &str,
        properties: &Properties,
    ) -> Result<Vec<u8>, OdfError> {
        let mut manifest = format!(
            "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<manifest:manifest \
             xmlns:manifest=\"urn:oasis:names:tc:opendocument:xmlns:manifest:1.0\" \
             manifest:version=\"1.3\"><manifest:file-entry manifest:full-path=\"/\" \
             manifest:version=\"1.3\" manifest:media-type=\"{}\"/>",
            family.kind()
        );
        let mut parts = vec![("mimetype".to_owned(), family.kind().as_bytes().to_vec())];
        let xml = [
            ("content.xml", document("document-content", content)),
            ("styles.xml", document("document-styles", styles)),
            (
                "meta.xml",
                document("document-meta", &meta::write(properties)),
            ),
        ];
        let own = xml.map(|(name, text)| (name.to_owned(), "text/xml", text.into_bytes()));
        for (name, kind, data) in own.into_iter().chain(self.parts) {
            manifest += &format!(
                "<manifest:file-entry{}{}/>",
                attribute("manifest:full-path", &name),
                attribute("manifest:media-type", kind)
            );
            if !name.ends_with('/') {
                parts.push((name, data));
            }
        }
        manifest += "</manifest:manifest>";
        parts.push(("META-INF/manifest.xml".to_owned(), manifest.into_bytes()));
        Ok(build_archive(parts)?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spaces_survive() {
        assert_eq!(text("a b", false), "a b");
        assert_eq!(
            text(" a  b\t c", true),
            "<text:s/>a <text:s/>b<text:tab/><text:s/>c"
        );
        assert_eq!(text("a   ", false), "a <text:s text:c=\"2\"/>");
        assert_eq!(text("<\n&", false), "&lt;<text:line-break/>&amp;");
    }
}
