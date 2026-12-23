use crate::Package;

/// Чей архив, если это не OOXML.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Family {
    OpenDocument,
    IWork,
    Unknown,
}

/// Части, которые есть только у документов iWork.
const MARKS: [&str; 4] = [
    "Index.zip",
    "index.apxl",
    "index.apxl.gz",
    "buildVersionHistory.plist",
];

impl Family {
    pub(crate) fn of(package: &Package) -> Self {
        let kind = package.part("mimetype").unwrap_or_default();
        if kind.starts_with(b"application/vnd.oasis.opendocument") {
            return Self::OpenDocument;
        }
        // Части iWork сжаты внутри `.iwa`, до 2013 года документ был одним XML.
        let is_apple = package.part_names().any(|name| {
            // Почта и архиваторы кладут документ в папку с его именем.
            let last = name.rsplit('/').next().unwrap_or(name);
            name.ends_with(".iwa") || MARKS.contains(&last)
        });
        if is_apple { Self::IWork } else { Self::Unknown }
    }
}
