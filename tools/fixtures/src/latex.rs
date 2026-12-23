//! Файл LaTeX для измерений.

use crate::load::Prose;

/// Разделы с текстом, списком, таблицей, формулой и ссылками.
pub fn load(size: usize) -> Vec<u8> {
    let mut prose = Prose::new();
    let mut text = String::with_capacity(size + 4096);
    text.push_str("\\documentclass{article}\n\\begin{document}\n");
    let mut section = 0;
    while text.len() < size {
        section += 1;
        text.push_str(&format!(
            "\\section{{Раздел {section}}}\\label{{sec:{section}}}\n\n{}.\n\n",
            prose.words(60)
        ));
        text.push_str("\\begin{itemize}\n");
        for _ in 0..2 {
            text.push_str(&format!("  \\item {}\n", prose.words(6)));
        }
        text.push_str("\\end{itemize}\n\n");
        text.push_str(&format!(
            "\\begin{{tabular}}{{lr}}\n  {} & {section} \\\\\n\\end{{tabular}}\n\n",
            prose.words(2)
        ));
        text.push_str(&format!(
            "\\begin{{equation}}\n  s_{{{section}}} = \\frac{{q}}{{{section}}}\n\\end{{equation}}\n\n"
        ));
        text.push_str(&format!(
            "\\textbf{{{}.}} {}, см. раздел~\\ref{{sec:{section}}}.\n\n",
            prose.words(3),
            prose.words(40)
        ));
    }
    text.push_str("\\end{document}\n");
    text.into_bytes()
}
