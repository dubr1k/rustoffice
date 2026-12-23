//! Тема новых файлов. Без неё другие программы не знают, каким цветом рисовать
//! ряды диаграмм и фигуры без собственного цвета.

use ro_opc::ns;

/// Порядок цветов совпадает с [`ro_shapes::Theme`].
const SLOTS: [&str; 12] = [
    "dk1", "lt1", "dk2", "lt2", "accent1", "accent2", "accent3", "accent4", "accent5", "accent6",
    "hlink", "folHlink",
];

pub const THEME_TYPE: &str = "application/vnd.openxmlformats-officedocument.theme+xml";

/// Элемент `theme` без заголовка XML.
pub fn theme_xml(colors: &[[u8; 3]; 12]) -> String {
    let colors: String = SLOTS
        .iter()
        .zip(colors)
        .map(|(name, [red, green, blue])| {
            format!("<a:{name}><a:srgbClr val=\"{red:02X}{green:02X}{blue:02X}\"/></a:{name}>")
        })
        .collect();
    let font = "<a:latin typeface=\"Calibri\"/><a:ea typeface=\"\"/><a:cs typeface=\"\"/>";
    let fill = "<a:solidFill><a:schemeClr val=\"phClr\"/></a:solidFill>";
    let line = format!("<a:ln w=\"9525\">{fill}</a:ln>");
    let effect = "<a:effectStyle><a:effectLst/></a:effectStyle>";
    format!(
        "<a:theme xmlns:a=\"{}\" name=\"RustOffice\"><a:themeElements><a:clrScheme name=\"RustOffice\">{colors}</a:clrScheme>\
         <a:fontScheme name=\"RustOffice\"><a:majorFont>{font}</a:majorFont><a:minorFont>{font}</a:minorFont></a:fontScheme>\
         <a:fmtScheme name=\"RustOffice\"><a:fillStyleLst>{}</a:fillStyleLst><a:lnStyleLst>{}</a:lnStyleLst>\
         <a:effectStyleLst>{}</a:effectStyleLst><a:bgFillStyleLst>{}</a:bgFillStyleLst></a:fmtScheme></a:themeElements></a:theme>",
        ns::DRAWING,
        fill.repeat(3),
        line.repeat(3),
        effect.repeat(3),
        fill.repeat(3),
    )
}

/// Тема книг и документов: те же цвета программа берёт для файла без темы.
pub fn usual_theme_xml() -> String {
    theme_xml(&ro_shapes::Theme::default().colors)
}
