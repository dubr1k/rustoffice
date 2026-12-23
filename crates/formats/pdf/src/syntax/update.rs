//! Новая редакция объектов в конце файла.

use std::io::Write;

use flate2::Compression;
use flate2::write::ZlibEncoder;

use super::{Entries, Trailer, TrailerKind};

/// Объекты, которые будут дописаны к файлу.
pub(crate) struct Update {
    objects: Vec<(u32, u16, Vec<u8>)>,
    next: u32,
}

impl Update {
    pub fn new(next: u32) -> Self {
        Self {
            objects: Vec::new(),
            next,
        }
    }

    pub fn is_empty(&self) -> bool {
        self.objects.is_empty()
    }

    /// Добавляет новый объект и возвращает ссылку на него.
    pub fn add(&mut self, body: impl Into<Vec<u8>>) -> String {
        let number = self.reserve();
        self.put(number, body.into());
        format!("{number} 0 R")
    }

    /// Занимает номер для объекта, который запишут позже.
    pub fn reserve(&mut self) -> u32 {
        let number = self.next;
        self.next += 1;
        number
    }

    pub fn put(&mut self, number: u32, body: Vec<u8>) {
        self.objects.push((number, 0, body));
    }

    pub fn add_stream(&mut self, mut entries: Entries, content: &[u8]) -> String {
        let mut encoder = ZlibEncoder::new(Vec::new(), Compression::default());
        // Запись в память не завершается ошибкой, но при сбое поток просто
        // остаётся несжатым.
        let packed = encoder.write_all(content).and_then(|()| encoder.finish());
        let content = match &packed {
            Ok(packed) => {
                entries.set("Filter", "/FlateDecode");
                packed.as_slice()
            }
            Err(_) => content,
        };
        self.add_body(entries, content)
    }

    /// Добавляет поток, который уже сжат указанным способом.
    pub fn add_packed(&mut self, mut entries: Entries, filter: &str, content: &[u8]) -> String {
        entries.set("Filter", filter);
        self.add_body(entries, content)
    }

    /// Добавляет поток без сжатия.
    pub fn add_plain(&mut self, entries: Entries, content: &[u8]) -> String {
        self.add_body(entries, content)
    }

    fn add_body(&mut self, mut entries: Entries, content: &[u8]) -> String {
        entries.set("Length", content.len().to_string());
        let mut body = entries.to_bytes();
        body.extend_from_slice(b"\nstream\n");
        body.extend_from_slice(content);
        body.extend_from_slice(b"\nendstream");
        self.add(body)
    }

    /// Заменяет существующий объект новой редакцией.
    pub fn replace(&mut self, (number, generation): (u32, u16), body: Vec<u8>) {
        self.objects.retain(|(known, ..)| *known != number);
        self.objects.push((number, generation, body));
    }

    pub fn replaces(&self, number: u32) -> bool {
        self.objects.iter().any(|(known, ..)| *known == number)
    }

    /// Дописывает объекты и таблицу того же вида, что и последняя в файле.
    pub fn append(mut self, source: &[u8], trailer: &Trailer) -> Vec<u8> {
        self.objects.sort_by_key(|(number, ..)| *number);
        let mut output = source.to_vec();
        if !output.ends_with(b"\n") {
            output.push(b'\n');
        }
        let mut places = Vec::with_capacity(self.objects.len() + 1);
        for (number, generation, body) in &self.objects {
            places.push((*number, *generation, output.len()));
            output.extend_from_slice(format!("{number} {generation} obj\n").as_bytes());
            output.extend_from_slice(body);
            output.extend_from_slice(b"\nendobj\n");
        }
        let mut entries = Entries::default();
        for key in ["Root", "Info", "ID"] {
            if let Some(value) = trailer.entries.get(key) {
                entries.set(key, value);
            }
        }
        entries.set("Prev", trailer.offset.to_string());
        let start = output.len();
        match trailer.kind {
            TrailerKind::Table => {
                entries.set("Size", self.next.to_string());
                output.extend_from_slice(b"xref\n");
                for group in runs(&places) {
                    let head = format!("{} {}\n", group[0].0, group.len());
                    output.extend_from_slice(head.as_bytes());
                    for (_, generation, at) in group {
                        output
                            .extend_from_slice(format!("{at:010} {generation:05} n \n").as_bytes());
                    }
                }
                output.extend_from_slice(b"trailer\n");
                output.extend_from_slice(&entries.to_bytes());
            }
            TrailerKind::Stream => {
                places.push((self.next, 0, start));
                let index: Vec<String> = runs(&places)
                    .map(|group| format!("{} {}", group[0].0, group.len()))
                    .collect();
                let mut table = Vec::with_capacity(places.len() * 11);
                for (_, generation, at) in &places {
                    table.push(1);
                    table.extend_from_slice(&(*at as u64).to_be_bytes());
                    table.extend_from_slice(&generation.to_be_bytes());
                }
                entries.set("Type", "/XRef");
                entries.set("Size", (self.next + 1).to_string());
                entries.set("W", "[1 8 2]");
                entries.set("Index", format!("[{}]", index.join(" ")));
                entries.set("Length", table.len().to_string());
                output.extend_from_slice(format!("{} 0 obj\n", self.next).as_bytes());
                output.extend_from_slice(&entries.to_bytes());
                output.extend_from_slice(b"\nstream\n");
                output.extend_from_slice(&table);
                output.extend_from_slice(b"\nendstream\nendobj");
            }
        }
        output.extend_from_slice(format!("\nstartxref\n{start}\n%%EOF\n").as_bytes());
        output
    }
}

impl Update {
    /// Собирает из объектов самостоятельный файл. Номера идут подряд с единицы.
    pub fn into_file(mut self, header: &[u8], mut trailer: Entries) -> Vec<u8> {
        self.objects.sort_by_key(|(number, ..)| *number);
        let mut output = header.to_vec();
        // Байты вне ASCII предупреждают программы, что файл двоичный.
        output.extend_from_slice(b"\n%\xE2\xE3\xCF\xD3\n");
        let mut table = format!("xref\n0 {}\n0000000000 65535 f \n", self.next);
        for (number, _, body) in &self.objects {
            table.push_str(&format!("{:010} 00000 n \n", output.len()));
            output.extend_from_slice(format!("{number} 0 obj\n").as_bytes());
            output.extend_from_slice(body);
            output.extend_from_slice(b"\nendobj\n");
        }
        let start = output.len();
        trailer.set("Size", self.next.to_string());
        output.extend_from_slice(table.as_bytes());
        output.extend_from_slice(b"trailer\n");
        output.extend_from_slice(&trailer.to_bytes());
        output.extend_from_slice(format!("\nstartxref\n{start}\n%%EOF\n").as_bytes());
        output
    }
}

/// Группы подряд идущих номеров.
fn runs(places: &[(u32, u16, usize)]) -> impl Iterator<Item = &[(u32, u16, usize)]> {
    places.chunk_by(|a, b| a.0 + 1 == b.0)
}

/// Текстовая строка в UTF-16 с меткой порядка байтов.
pub(crate) fn text_string(text: &str) -> String {
    let units: String = text
        .encode_utf16()
        .map(|unit| format!("{unit:04X}"))
        .collect();
    format!("<FEFF{units}>")
}

/// Имя объекта с косой чертой. Особые байты записываются кодом.
pub(crate) fn name(bytes: &[u8]) -> String {
    let mut output = String::from("/");
    for byte in bytes {
        match byte {
            b'0'..=b'9' | b'A'..=b'Z' | b'a'..=b'z' | b'-' | b'_' | b'.' | b'+' => {
                output.push(char::from(*byte));
            }
            byte => output.push_str(&format!("#{byte:02X}")),
        }
    }
    output
}
