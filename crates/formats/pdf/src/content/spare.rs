//! Встроенный шрифт для букв, которых нет в шрифте страницы. В файл входят
//! только использованные буквы.

use std::collections::BTreeMap;

use subsetter::{GlyphRemapper, subset};

use crate::PdfError;
use crate::syntax::{Entries, Update};

pub(crate) struct Spare {
    /// Имя шрифта в ресурсах с косой чертой.
    font: Vec<u8>,
    glyphs: GlyphRemapper,
    codes: BTreeMap<char, u16>,
    /// Символы по порядку кодов PDF. Номер ноль зарезервирован для .notdef.
    symbols: Vec<Symbol>,
}

struct Symbol {
    value: char,
    glyph: u16,
    width: f64,
}

impl Spare {
    pub fn new(name: &str) -> Self {
        Self {
            font: format!("/{name}").into_bytes(),
            glyphs: GlyphRemapper::new(),
            codes: BTreeMap::new(),
            symbols: Vec::new(),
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
        if let Some(&code) = self.codes.get(&symbol) {
            return Some((code, self.symbols[usize::from(code) - 1].width));
        }
        let code = u16::try_from(self.symbols.len() + 1).ok()?;
        let glyph = self.glyphs.remap(ro_lettering::glyph_number(symbol)?);
        let mut buffer = [0; 4];
        let width = f64::from(ro_lettering::width(symbol.encode_utf8(&mut buffer), 1000.0));
        self.symbols.push(Symbol {
            value: symbol,
            glyph,
            width,
        });
        self.codes.insert(symbol, code);
        Some((code, width))
    }

    /// Записывает шрифт и возвращает ссылку на него.
    pub fn write(&self, update: &mut Update) -> Result<String, PdfError> {
        let failed = || PdfError::malformed("the bundled font");
        let program = subset(ro_lettering::FONT, 0, &self.glyphs).map_err(|_| failed())?;
        // Метка части по стандарту — шесть букв, своя у каждого набора.
        let seed = self.symbols.iter().fold(7_u32, |seed, symbol| {
            seed.wrapping_mul(31).wrapping_add(u32::from(symbol.value))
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
        let widths = widths
            .enumerate()
            .map(|(i, s)| format!("{} [{:.0}]", i + 1, s.width));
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
        // Обычный и неразрывные пробелы рисуются одним глифом. С разными
        // CID они остаются разными знаками в ToUnicode и при следующей правке.
        if self.symbols.len() + 1 == usize::from(self.glyphs.num_gids()) {
            inner.set("CIDToGIDMap", "/Identity");
        } else {
            let mut ids = vec![0, 0];
            for symbol in &self.symbols {
                ids.extend_from_slice(&symbol.glyph.to_be_bytes());
            }
            inner.set("CIDToGIDMap", update.add_stream(Entries::default(), &ids));
        }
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
        let mut code = 0;
        // Один блок соответствий вмещает не больше ста строк.
        for group in self.symbols.chunks(100) {
            map.push_str(&format!("{} beginbfchar\n", group.len()));
            for symbol in group {
                code += 1;
                let mut units = [0; 2];
                let units = symbol.value.encode_utf16(&mut units).iter();
                let units: String = units.map(|unit| format!("{unit:04X}")).collect();
                map.push_str(&format!("<{code:04X}> <{units}>\n"));
            }
            map.push_str("endbfchar\n");
        }
        map.push_str("endcmap\nCMapName currentdict /CMap defineresource pop\nend\nend\n");
        map
    }
}
