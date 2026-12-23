//! Макеты новой презентации. Размеры — как в стандартной теме PowerPoint
//! для слайда 16:9.

use ro_i18n::Language;

use super::{BODY, placeholder, root, tree};

/// Имя, атрибуты заполнителя, рамка и свойства текста.
type Held = (&'static str, &'static str, Option<[i64; 4]>, &'static str);

struct Known {
    kind: &'static str,
    russian: &'static str,
    english: &'static str,
    holders: &'static [Held],
}

const TITLE: Held = ("Title", "type=\"title\"", None, BODY);

const KNOWN: [Known; 9] = [
    Known {
        kind: "title",
        russian: "Титульный слайд",
        english: "Title Slide",
        holders: &[
            (
                "Title",
                "type=\"ctrTitle\"",
                Some([1_524_000, 1_122_363, 9_144_000, 2_387_600]),
                "<a:bodyPr anchor=\"b\"/><a:lstStyle><a:lvl1pPr algn=\"ctr\"><a:defRPr sz=\"6000\"/></a:lvl1pPr></a:lstStyle>",
            ),
            (
                "Subtitle",
                "type=\"subTitle\" idx=\"1\"",
                Some([1_524_000, 3_602_038, 9_144_000, 1_655_762]),
                "<a:bodyPr/><a:lstStyle><a:lvl1pPr marL=\"0\" indent=\"0\" algn=\"ctr\"><a:buNone/><a:defRPr sz=\"2400\"/></a:lvl1pPr></a:lstStyle>",
            ),
        ],
    },
    Known {
        kind: "obj",
        russian: "Заголовок и текст",
        english: "Title and Content",
        holders: &[TITLE, ("Content", "idx=\"1\"", None, BODY)],
    },
    Known {
        kind: "secHead",
        russian: "Раздел",
        english: "Section Header",
        holders: &[
            (
                "Title",
                "type=\"title\"",
                Some([831_850, 1_709_738, 10_515_600, 2_852_737]),
                "<a:bodyPr anchor=\"b\"/><a:lstStyle><a:lvl1pPr><a:defRPr sz=\"6000\"/></a:lvl1pPr></a:lstStyle>",
            ),
            (
                "Text",
                "type=\"body\" idx=\"1\"",
                Some([831_850, 4_589_463, 10_515_600, 1_500_187]),
                "<a:bodyPr/><a:lstStyle><a:lvl1pPr marL=\"0\" indent=\"0\"><a:buNone/><a:defRPr sz=\"2400\"/></a:lvl1pPr></a:lstStyle>",
            ),
        ],
    },
    Known {
        kind: "twoObj",
        russian: "Два столбца",
        english: "Two Content",
        holders: &[
            TITLE,
            (
                "Content Left",
                "sz=\"half\" idx=\"1\"",
                Some([838_200, 1_825_625, 5_181_600, 4_351_338]),
                BODY,
            ),
            (
                "Content Right",
                "sz=\"half\" idx=\"2\"",
                Some([6_172_200, 1_825_625, 5_181_600, 4_351_338]),
                BODY,
            ),
        ],
    },
    Known {
        kind: "twoTxTwoObj",
        russian: "Сравнение",
        english: "Comparison",
        holders: &[
            TITLE,
            (
                "Text Left",
                "type=\"body\" idx=\"1\"",
                Some([839_788, 1_681_163, 5_157_787, 823_912]),
                CAPTION,
            ),
            (
                "Content Left",
                "sz=\"half\" idx=\"2\"",
                Some([839_788, 2_505_075, 5_157_787, 3_684_588]),
                BODY,
            ),
            (
                "Text Right",
                "type=\"body\" sz=\"quarter\" idx=\"3\"",
                Some([6_172_200, 1_681_163, 5_183_188, 823_912]),
                CAPTION,
            ),
            (
                "Content Right",
                "sz=\"quarter\" idx=\"4\"",
                Some([6_172_200, 2_505_075, 5_183_188, 3_684_588]),
                BODY,
            ),
        ],
    },
    Known {
        kind: "titleOnly",
        russian: "Только заголовок",
        english: "Title Only",
        holders: &[TITLE],
    },
    Known {
        kind: "blank",
        russian: "Пустой слайд",
        english: "Blank",
        holders: &[],
    },
    Known {
        kind: "objTx",
        russian: "Содержимое с подписью",
        english: "Content with Caption",
        holders: &[
            (
                "Title",
                "type=\"title\"",
                Some([839_788, 457_200, 3_932_237, 1_600_200]),
                SIDE_TITLE,
            ),
            (
                "Content",
                "idx=\"1\"",
                Some([5_183_188, 987_425, 6_172_200, 4_873_625]),
                BODY,
            ),
            (
                "Text",
                "type=\"body\" sz=\"half\" idx=\"2\"",
                Some([839_788, 2_057_400, 3_932_237, 3_811_588]),
                SIDE_TEXT,
            ),
        ],
    },
    Known {
        kind: "picTx",
        russian: "Рисунок с подписью",
        english: "Picture with Caption",
        holders: &[
            (
                "Title",
                "type=\"title\"",
                Some([839_788, 457_200, 3_932_237, 1_600_200]),
                SIDE_TITLE,
            ),
            (
                "Picture",
                "type=\"pic\" idx=\"1\"",
                Some([5_183_188, 987_425, 6_172_200, 4_873_625]),
                "<a:bodyPr/><a:lstStyle><a:lvl1pPr marL=\"0\" indent=\"0\"><a:buNone/><a:defRPr sz=\"3200\"/></a:lvl1pPr></a:lstStyle>",
            ),
            (
                "Text",
                "type=\"body\" sz=\"half\" idx=\"2\"",
                Some([839_788, 2_057_400, 3_932_237, 3_811_588]),
                SIDE_TEXT,
            ),
        ],
    },
];

const CAPTION: &str = "<a:bodyPr anchor=\"b\"/><a:lstStyle><a:lvl1pPr marL=\"0\" indent=\"0\"><a:buNone/><a:defRPr sz=\"2400\" b=\"1\"/></a:lvl1pPr></a:lstStyle>";
const SIDE_TITLE: &str = "<a:bodyPr anchor=\"b\"/><a:lstStyle><a:lvl1pPr><a:defRPr sz=\"3200\"/></a:lvl1pPr></a:lstStyle>";
const SIDE_TEXT: &str = "<a:bodyPr/><a:lstStyle><a:lvl1pPr marL=\"0\" indent=\"0\"><a:buNone/><a:defRPr sz=\"1600\"/></a:lvl1pPr></a:lstStyle>";

pub(super) const COUNT: usize = KNOWN.len();

/// XML всех макетов по порядку.
pub(super) fn all(language: Language) -> impl Iterator<Item = String> {
    KNOWN.iter().map(move |known| {
        let holders = known.holders.iter().zip(2..);
        let shapes: String = holders
            .map(|((name, kind, frame, body), id)| placeholder(id, name, kind, *frame, "", body))
            .collect();
        let name = language.pick(known.russian, known.english);
        let body = format!(
            "<p:cSld name=\"{name}\">{}</p:cSld><p:clrMapOvr><a:masterClrMapping/></p:clrMapOvr>",
            tree(&shapes)
        );
        let kind = known.kind;
        root(
            "sldLayout",
            &format!(" type=\"{kind}\" preserve=\"1\""),
            &body,
        )
    })
}
