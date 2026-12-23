//! Начало нового документа.

use ro_i18n::Language;

/// Статья без текста. Кириллица работает в любой поставке TeX.
pub fn blank(language: Language) -> String {
    let (fonts, own) = match language {
        Language::Russian => ("T2A", "english,russian"),
        Language::English => ("T1", "english"),
    };
    format!(
        "\\documentclass[a4paper,12pt]{{article}}\n\
         \\usepackage[{fonts}]{{fontenc}}\n\
         \\usepackage[utf8]{{inputenc}}\n\
         \\usepackage[{own}]{{babel}}\n\
         \\usepackage{{amsmath}}\n\
         \\usepackage{{graphicx}}\n\n\
         \\begin{{document}}\n\n\n\n\
         \\end{{document}}\n"
    )
}
