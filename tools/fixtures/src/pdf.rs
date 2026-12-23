//! Файлы PDF: страница скана и смешанный документ из четырёх страниц.

use ro_i18n::Language;

const SCAN_RU: &[u8] = include_bytes!("../assets/scan-ru.png");
const SCAN_EN: &[u8] = include_bytes!("../assets/scan-en.png");
/// Страница A4 в пунктах.
const PAGE: &str = "/MediaBox[0 0 595 842]";

#[derive(Default)]
struct Writer {
    objects: Vec<Vec<u8>>,
}

impl Writer {
    /// Добавляет объект и возвращает его номер.
    fn add(&mut self, body: impl Into<Vec<u8>>) -> usize {
        self.objects.push(body.into());
        self.objects.len()
    }

    fn stream(&mut self, entries: &str, data: &[u8]) -> usize {
        let head = format!("<<{entries}/Length {}>>\nstream\n", data.len());
        let body = [head.as_bytes(), data, b"\nendstream"].concat();
        self.add(body)
    }

    /// Картинка PNG в оттенках серого. Её сжатые строки PDF читает без
    /// перекодирования.
    fn scan(&mut self, png: &[u8]) -> usize {
        let number =
            |at: usize| u32::from_be_bytes([png[at], png[at + 1], png[at + 2], png[at + 3]]);
        let (width, height) = (number(16), number(20));
        let (mut at, mut data) = (8, Vec::new());
        while at < png.len() {
            let length = number(at) as usize;
            if &png[at + 4..at + 8] == b"IDAT" {
                data.extend_from_slice(&png[at + 8..at + 8 + length]);
            }
            at += length + 12;
        }
        let entries = format!(
            "/Type/XObject/Subtype/Image/Width {width}/Height {height}/ColorSpace/DeviceGray/BitsPerComponent 8\
             /Filter/FlateDecode/DecodeParms<</Predictor 15/Colors 1/BitsPerComponent 8/Columns {width}>>"
        );
        self.stream(&entries, &data)
    }

    /// Цветной рисунок вместо фотографии.
    fn photo(&mut self) -> usize {
        let (width, height) = (48u32, 32u32);
        let points = (0..height).flat_map(|y| (0..width).map(move |x| (x, y)));
        let data: Vec<u8> = points
            .flat_map(|(x, y)| {
                let sun = (x as i32 - 36).pow(2) + (y as i32 - 8).pow(2) < 25;
                match (sun, y > 20 + (x / 6) % 4) {
                    (true, _) => [250, 210, 80],
                    (_, true) => [60, 120 + x as u8, 70],
                    _ => [120, 170, 220 - y as u8],
                }
            })
            .collect();
        let entries = format!(
            "/Type/XObject/Subtype/Image/Width {width}/Height {height}/ColorSpace/DeviceRGB/BitsPerComponent 8"
        );
        self.stream(&entries, &data)
    }

    fn page(&mut self, parent: usize, extra: &str, resources: &str, content: &str) -> usize {
        let content = self.stream("", content.as_bytes());
        self.add(format!(
            "<</Type/Page/Parent {parent} 0 R{PAGE}{extra}/Resources<<{resources}>>/Contents {content} 0 R>>"
        ))
    }

    /// Пишет файл. Каталог — первый объект, дерево страниц — второй.
    fn finish(mut self, pages: &[usize]) -> Vec<u8> {
        let kids: Vec<String> = pages.iter().map(|page| format!("{page} 0 R")).collect();
        let (count, kids) = (pages.len(), kids.join(" "));
        self.objects[0] = b"<</Type/Catalog/Pages 2 0 R>>".to_vec();
        self.objects[1] = format!("<</Type/Pages/Count {count}/Kids[{kids}]>>").into_bytes();
        let mut output = b"%PDF-1.7\n%\xE2\xE3\xCF\xD3\n".to_vec();
        let size = self.objects.len() + 1;
        let mut table = format!("xref\n0 {size}\n0000000000 65535 f \n");
        for (index, body) in self.objects.iter().enumerate() {
            table.push_str(&format!("{:010} 00000 n \n", output.len()));
            output.extend_from_slice(format!("{} 0 obj\n", index + 1).as_bytes());
            output.extend_from_slice(body);
            output.extend_from_slice(b"\nendobj\n");
        }
        let start = output.len();
        output.extend_from_slice(table.as_bytes());
        let tail = format!("trailer\n<</Size {size}/Root 1 0 R>>\nstartxref\n{start}\n%%EOF\n");
        output.extend_from_slice(tail.as_bytes());
        output
    }
}

fn writer() -> Writer {
    let mut writer = Writer::default();
    // Места каталога и дерева страниц.
    writer.add("");
    writer.add("");
    writer
}

pub fn report(language: Language) -> Vec<u8> {
    let mut writer = writer();
    let scan = writer.scan(language.pick(SCAN_RU, SCAN_EN));
    let resources = format!("/XObject<</S {scan} 0 R>>");
    let page = writer.page(2, "", &resources, "q 595 0 0 842 0 0 cm /S Do Q");
    writer.finish(&[page])
}

/// Текст, скан, фотография и повёрнутая страница с текстом и сканом.
pub fn f01() -> Vec<u8> {
    let mut writer = writer();
    let font =
        writer.add("<</Type/Font/Subtype/Type1/BaseFont/Helvetica/Encoding/WinAnsiEncoding>>");
    let font = format!("/Font<</F {font} 0 R>>");
    let scan = writer.scan(SCAN_RU);
    let photo = writer.photo();
    let images = format!("/XObject<</S {scan} 0 R/P {photo} 0 R>>");
    let text = "BT /F 24 Tf 72 740 Td (Delivery report) Tj /F 12 Tf 0 -40 Td (Quantity: 4) Tj \
                0 -20 Td (Price: 12.5) Tj 0 -20 Td (Total: 50) Tj ET";
    let mixed =
        "BT /F 14 Tf 72 780 Td (Attachment to the report) Tj ET q 297 0 0 421 149 300 cm /S Do Q";
    let pages = [
        writer.page(2, "", &font, text),
        writer.page(2, "", &images, "q 595 0 0 842 0 0 cm /S Do Q"),
        writer.page(2, "", &images, "q 432 0 0 288 81 277 cm /P Do Q"),
        writer.page(2, "/Rotate 90", &format!("{font}{images}"), mixed),
    ];
    writer.finish(&pages)
}

/// Страницы с сорока строками текста.
pub fn load(pages: usize) -> Vec<u8> {
    let mut writer = writer();
    let font =
        writer.add("<</Type/Font/Subtype/Type1/BaseFont/Helvetica/Encoding/WinAnsiEncoding>>");
    let font = format!("/Font<</F {font} 0 R>>");
    let pages: Vec<usize> = (1..=pages)
        .map(|page| {
            let lines: String = (1..=40)
                .map(|line| {
                    format!("0 -17 Td (Page {page}, line {line}: quantity {}, price 12.5, checked against the delivery note) Tj ", page * line)
                })
                .collect();
            writer.page(2, "", &font, &format!("BT /F 11 Tf 60 790 Td {lines}ET"))
        })
        .collect();
    writer.finish(&pages)
}
