/// Пределы разбора одного файла. Значения по умолчанию рассчитаны на обычные
/// документы и отсекают архивные бомбы до распаковки в память.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Limits {
    pub max_file_bytes: u64,
    pub max_parts: usize,
    pub max_part_bytes: u64,
    pub max_total_bytes: u64,
    /// Наибольшее отношение распакованного размера к сжатому для частей
    /// крупнее 1 МиБ.
    pub max_ratio: u64,
    pub max_xml_depth: usize,
    pub max_xml_nodes: usize,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            max_file_bytes: 512 << 20,
            max_parts: 20_000,
            max_part_bytes: 256 << 20,
            max_total_bytes: 1 << 30,
            max_ratio: 400,
            max_xml_depth: 256,
            max_xml_nodes: 24_000_000,
        }
    }
}
