//! Цвета рядов диаграммы из темы документа.

use ro_charts::Chart;
use ro_codecs::Limits;
use ro_codecs::xml::XmlTree;
use ro_drawing::{Palette, Theme, chart};
use ro_opc::Package;

const MAIN: &str = "http://schemas.openxmlformats.org/drawingml/2006/main";
const CHART: &str = "http://schemas.openxmlformats.org/drawingml/2006/chart";

/// Тема эталонной презентации.
fn palette() -> Palette {
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../../fixtures/synthetic/P01.pptx"
    );
    let package = Package::open(std::fs::read(path).unwrap(), Limits::default()).unwrap();
    let theme = Theme::read(&package, "ppt/slideMasters/slideMaster1.xml").unwrap();
    Palette::new(theme, None)
}

fn read(kind: &str, series: &str, palette: &Palette) -> Chart {
    let text = format!(
        "<c:chartSpace xmlns:c=\"{CHART}\" xmlns:a=\"{MAIN}\"><c:chart><c:plotArea><c:{kind}><c:ser>{series}</c:ser></c:{kind}></c:plotArea></c:chart></c:chartSpace>"
    );
    let tree = XmlTree::parse("chart", text.as_bytes(), &Limits::default()).unwrap();
    chart::read(&tree, palette).unwrap()
}

#[test]
fn series_take_colors_of_the_theme() {
    let palette = palette();
    let accent = |name| palette.theme.named(name).unwrap();
    let chart = read("barChart", "", &palette);
    assert_eq!((chart.accents.len(), chart.series[0].color), (6, None));
    assert_eq!(chart.accents[0], accent("accent1"));
    // Без темы список пуст, и вид берёт собственную палитру.
    let plain = read("barChart", "", &Palette::default());
    assert_eq!(plain.accents, Vec::<[u8; 3]>::new());

    // Excel и PowerPoint записывают цвет ссылкой на тему.
    let fill = |color: &str| format!("<a:solidFill>{color}</a:solidFill>");
    let second = fill("<a:schemeClr val=\"accent2\"/>");
    let own = fill("<a:srgbClr val=\"102030\"/>");
    let color = |kind: &str, series: String| read(kind, &series, &palette).series[0].color;
    let shape = format!("<c:spPr>{second}</c:spPr>");
    assert_eq!(color("barChart", shape), Some(accent("accent2")));
    // Цвет графика задаёт линия, а не заливка, у точек без линии — маркер.
    let line = format!("<c:spPr>{own}<a:ln>{second}</a:ln></c:spPr>");
    assert_eq!(color("lineChart", line), Some(accent("accent2")));
    let dots = format!(
        "<c:spPr><a:ln><a:noFill/></a:ln></c:spPr><c:marker><c:spPr>{own}</c:spPr></c:marker>"
    );
    assert_eq!(color("scatterChart", dots), Some([0x10, 0x20, 0x30]));
}

/// У тёмных слайдов оси подписаны своим светлым цветом.
#[test]
fn labels_take_the_color_of_the_axis() {
    let ink = |axis: &str, whole: &str| {
        let look = |color: &str| {
            format!(
                "<c:txPr><a:bodyPr/><a:p><a:pPr><a:defRPr><a:solidFill><a:srgbClr val=\"{color}\"/>\
                 </a:solidFill></a:defRPr></a:pPr></a:p></c:txPr>"
            )
        };
        let axis = if axis.is_empty() {
            String::new()
        } else {
            look(axis)
        };
        let text = format!(
            "<c:chartSpace xmlns:c=\"{CHART}\" xmlns:a=\"{MAIN}\"><c:chart><c:plotArea><c:barChart><c:ser/>\
             <c:axId val=\"1\"/><c:axId val=\"2\"/></c:barChart><c:catAx><c:axId val=\"1\"/>{axis}</c:catAx>\
             <c:valAx><c:axId val=\"2\"/></c:valAx></c:plotArea></c:chart>{}</c:chartSpace>",
            look(whole)
        );
        let tree = XmlTree::parse("chart", text.as_bytes(), &Limits::default()).unwrap();
        chart::read(&tree, &palette()).unwrap().ink
    };
    assert_eq!(ink("FFFFFF", "000000"), Some([255; 3]));
    assert_eq!(ink("", "102030"), Some([0x10, 0x20, 0x30]));
}
