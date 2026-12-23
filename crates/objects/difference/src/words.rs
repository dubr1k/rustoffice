/// Слова, промежутки между ними и знаки препинания по одному. Вместе они
/// составляют исходный текст.
pub fn words(text: &str) -> Vec<&str> {
    let mut output = Vec::new();
    let mut start = 0;
    let mut previous = None;
    for (at, letter) in text.char_indices() {
        let class = match letter {
            letter if letter.is_alphanumeric() => 0,
            letter if letter.is_whitespace() => 1,
            _ => 2,
        };
        if previous.is_some_and(|known| known != class || class == 2) {
            output.push(&text[start..at]);
            start = at;
        }
        previous = Some(class);
    }
    if start < text.len() {
        output.push(&text[start..]);
    }
    output
}
