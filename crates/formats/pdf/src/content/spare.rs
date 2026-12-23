//! Встроенный шрифт для букв, которых нет в шрифте страницы. В файл входят
//! только использованные буквы.

use std::collections::BTreeMap;

use subsetter::{GlyphRemapper, subset};

use crate::PdfError;
use crate::syntax::{Entries, Update};

pub(super) struct Spare {
    /// Имя шрифта в ресурсах с косой чертой.
    font: Vec<u8>,
    glyphs: GlyphRemapper,
    /// Номер буквы в записанном шрифте, сама буква и её ширина.
    symbols: BTreeMap<u16, (char, f64)>,
}

impl Spare {
    pub fn new(name: &str) -> Self {
        Self {
            font: format!("/{name}").into_bytes(),
            glyphs: GlyphRemapper::new(),
            symbols: BTreeMap::new(),
        }
    }

    pub fn font(&self) -> &[u8] {
        &self.font
    }

    pub fn is_used(&self) -> bool {
        !self.symbols.is_empty()
    }

    /// Код буквы и её ширина в тысячных кегля.
    pub fn code(&mut self, symbol: char) -> Option<(u16, f64)> {
        let glyph = ro_lettering::glyph_number(symbol)?;
        let code = self.glyphs.remap(glyph);
        let mut buffer = [0; 4];
        let width = f64::from(ro_lettering::width(symbol.encode_utf8(&mut buffer), 1000.0));
        self.symbols.entry(code).or_insert((symbol, width));
        Some((code, width))
    }

    /// Записывает шрифт и возвращает ссылку на него.
    pub fn write(&self, update: &mut Update) -> Result<String, PdfError> {
        let failed = || PdfError::malformed("the bundled font");
        let program = subset(ro_lettering::FONT, 0, &self.glyphs).map_err(|_| failed())?;
        // Метка части по стандарту — шесть букв, своя у каждого набора.
        let seed = self.symbols.values().fold(7_u32, |seed, (symbol, _)| {
            seed.wrapping_mul(31).wrapping_add(u32::from(*symbol))
        });
        let tag = (0..6).map(|at| (b'A' + (seed.rotate_left(at * 5) % 26) as u8) as char);
        let name = format!("/{}+Ubuntu-Light", tag.collect::<String>());

        let mut file = Entries::default();
        file.set("Length1", program.len().to_string());
        let file = update.add_stream(file, &program);
        let mut look = Entries::default();
        look.set("Type", "/FontDescriptor");
        look.set("FontName", name.as_str());
        // Шрифт со знаками вне латиницы, прямой, без засечек.
        look.set("Flags", "4");
        // Рамка с запасом: по ней программы резервируют место.
        look.set("FontBBox", "[-200 -250 1200 1000]");
        look.set("ItalicAngle", "0");
        look.set("Ascent", "932");
        look.set("Descent", "-189");
        look.set("CapHeight", "693");
        look.set("StemV", "60");
        look.set("FontFile2", file);
        let look = update.add(look.to_bytes());

        let widths = self.symbols.iter();
        let widths = widths.map(|(code, (_, width))| format!("{code} [{width:.0}]"));
        let widths: Vec<String> = widths.collect();
        let mut inner = Entries::default();
        inner.set("Type", "/Font");
        inner.set("Subtype", "/CIDFontType2");
        inner.set("BaseFont", name.as_str());
        inner.set(
            "CIDSystemInfo",
            "<</Registry (Adobe) /Ordering (Identity) /Supplement 0>>",
        );
        inner.set("FontDescriptor", look);
        inner.set("DW", "500");
        inner.set("W", format!("[{}]", widths.join(" ")));
        inner.set("CIDToGIDMap", "/Identity");
        let inner = update.add(inner.to_bytes());

        let map = update.add_stream(Entries::default(), self.map().as_bytes());
        let mut font = Entries::default();
        font.set("Type", "/Font");
        font.set("Subtype", "/Type0");
        font.set("BaseFont", name.as_str());
        font.set("Encoding", "/Identity-H");
        font.set("DescendantFonts", format!("[{inner}]"));
        font.set("ToUnicode", map);
        Ok(update.add(font.to_bytes()))
    }

    /// Соответствие кодов буквам: по нему текст ищут и копируют.
    fn map(&self) -> String {
        let mut map = String::from(
            "/CIDInit /ProcSet findresource begin\n12 dict begin\nbegincmap\n\
             /CIDSystemInfo << /Registry (Adobe) /Ordering (UCS) /Supplement 0 >> def\n\
             /CMapName /Adobe-Identity-UCS def\n/CMapType 2 def\n\
             1 begincodespacerange\n<0000> <FFFF>\nendcodespacerange\n",
        );
        let symbols: Vec<(&u16, &(char, f64))> = self.symbols.iter().collect();
        // Один блок соответствий вмещает не больше ста строк.
        for group in symbols.chunks(100) {
            map.push_str(&format!("{} beginbfchar\n", group.len()));
            for (code, (symbol, _)) in group {
                let mut units = [0; 2];
                let units = symbol.encode_utf16(&mut units).iter();
                let units: String = units.map(|unit| format!("{unit:04X}")).collect();
                map.push_str(&format!("<{code:04X}> <{units}>\n"));
            }
            map.push_str("endbfchar\n");
        }
        map.push_str("endcmap\nCMapName currentdict /CMap defineresource pop\nend\nend\n");
        map
    }
}
