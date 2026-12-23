//! Знаки документа и участки их оформления.

/// Участок до указанного знака и его правки.
pub type Span = (u32, Vec<u8>);

#[derive(Debug, Default)]
pub struct Text {
    pub units: Vec<u16>,
    pub runs: Vec<Span>,
    /// Абзацы. У каждого первыми двумя байтами стоит номер стиля.
    pub paragraphs: Vec<Span>,
}

impl Text {
    /// Номер следующего знака.
    pub fn at(&self) -> u32 {
        self.units.len() as u32
    }

    pub fn put(&mut self, units: &[u16], look: &[u8]) {
        if units.is_empty() {
            return;
        }
        self.units.extend_from_slice(units);
        let end = self.at();
        match self.runs.last_mut() {
            Some((last, own)) if own == look => *last = end,
            _ => self.runs.push((end, look.to_vec())),
        }
    }

    /// Знак, которым кончается абзац, и оформление этого абзаца.
    pub fn end(&mut self, mark: u16, look: &[u8], paragraph: Vec<u8>) {
        self.put(&[mark], look);
        self.paragraphs.push((self.at(), paragraph));
    }
}
