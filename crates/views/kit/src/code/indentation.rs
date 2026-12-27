//! Сдвиг строк одним проходом. Концы выделения в байтах от начала блока,
//! в том числе внутри отступов и сразу за последним переводом строки.
use super::Indent;

pub fn shift(block: &str, selection: [usize; 2], back: bool, step: Indent) -> (String, [usize; 2]) {
    let mut output = String::with_capacity(block.len());
    let mut shifted = selection;
    let mut start = 0;
    for line in block.split_inclusive('\n') {
        let skip = line.trim().is_empty() && block.len() != line.len();
        let remove = match (back && !skip, line.starts_with('\t')) {
            (false, _) => 0,
            (true, true) => 1,
            (true, false) => line
                .bytes()
                .take(step.width())
                .take_while(|&b| b == b' ')
                .count(),
        };
        let insert = if !back && !skip { step.step() } else { "" };
        for (i, at) in selection.into_iter().enumerate() {
            if at >= start {
                shifted[i] = shifted[i] - (at - start).min(remove) + insert.len();
            }
        }
        output.push_str(insert);
        output.push_str(&line[remove..]);
        start += line.len();
    }
    (output, shifted)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn mixed_indents_roundtrip_in_both_directions() {
        let input = "\tпример\r\n \tdata\n  value";
        for indent in [Indent::Tab, Indent::Two, Indent::Four] {
            for selection in [[0, input.len()], [input.len(), 0], [1, 1]] {
                let (shifted, next) = shift(input, selection, false, indent);
                assert_eq!(
                    shift(&shifted, next, true, indent),
                    (input.into(), selection)
                );
            }
        }
        let (_, next) = shift("a\n    b", [0, 3], true, Indent::Four);
        assert_eq!(next, [0, 2]);
    }
}
