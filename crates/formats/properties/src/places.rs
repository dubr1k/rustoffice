//! Где в пакете лежит каждое свойство.

use ro_properties::Property;

/// Окончания типов отношений, по которым находятся части.
pub const CORE: &str = "core-properties";
pub const APP: &str = "extended-properties";
pub const CUSTOM: &str = "custom-properties";
pub const THUMBNAIL: &str = "thumbnail";

pub const CORE_XML: &str =
    "http://schemas.openxmlformats.org/package/2006/metadata/core-properties";
pub const DUBLIN: &str = "http://purl.org/dc/elements/1.1/";
pub const TERMS: &str = "http://purl.org/dc/terms/";
pub const APP_XML: &str =
    "http://schemas.openxmlformats.org/officeDocument/2006/extended-properties";

/// Элемент одной из частей.
#[derive(Clone, Copy)]
pub struct Place {
    pub part: &'static str,
    pub namespace: &'static str,
    pub name: &'static str,
}

const fn core(namespace: &'static str, name: &'static str) -> Place {
    Place {
        part: CORE,
        namespace,
        name,
    }
}

const fn app(name: &'static str) -> Place {
    Place {
        part: APP,
        namespace: APP_XML,
        name,
    }
}

pub const TEXTS: [(Property, Place); 9] = [
    (Property::Title, core(DUBLIN, "title")),
    (Property::Subject, core(DUBLIN, "subject")),
    (Property::Author, core(DUBLIN, "creator")),
    (Property::Keywords, core(CORE_XML, "keywords")),
    (Property::Description, core(DUBLIN, "description")),
    (Property::Category, core(CORE_XML, "category")),
    (Property::LastAuthor, core(CORE_XML, "lastModifiedBy")),
    (Property::Manager, app("Manager")),
    (Property::Company, app("Company")),
];

pub const CREATED: Place = core(TERMS, "created");
pub const MODIFIED: Place = core(TERMS, "modified");

/// Сведения, которые можно только убрать.
pub const TECHNICAL: [Place; 10] = [
    app("Application"),
    app("AppVersion"),
    app("Template"),
    app("TotalTime"),
    app("HyperlinkBase"),
    core(CORE_XML, "revision"),
    core(CORE_XML, "lastPrinted"),
    core(CORE_XML, "contentStatus"),
    core(CORE_XML, "version"),
    core(DUBLIN, "identifier"),
];
