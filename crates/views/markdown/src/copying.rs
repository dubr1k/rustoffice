//! Формулы в скопированном тексте.
//!
//! В надписи формулу держит один пробел, и при копировании от неё ничего не
//! осталось бы. Копии надписи для выделения достаются особые символы, а перед
//! отдачей в буфер обмена они заменяются записями формул.

use std::sync::Arc;

use egui::epaint::text::Galley;
use egui::{Context, FullOutput, OutputCommand, Plugin, Ui};

/// Символы для частного использования: в обычном тексте их нет.
const FIRST: u32 = 0xF_0000;
const MOST: usize = 0xFFFD;

/// Записи формул, показанных в этом кадре.
#[derive(Default)]
struct Notations(Vec<String>);

impl Plugin for Notations {
    fn debug_name(&self) -> &'static str {
        "markdown formulas"
    }

    fn on_begin_pass(&mut self, _: &mut Ui) {
        self.0.clear();
    }

    fn output_hook(&mut self, _: &Context, output: &mut FullOutput) {
        for command in &mut output.platform_output.commands {
            if let OutputCommand::CopyText(text) = command
                && text.chars().any(|symbol| self.find(symbol).is_some())
            {
                *text = self.restored(text);
            }
        }
    }
}

impl Notations {
    fn find(&self, symbol: char) -> Option<&str> {
        let at = u32::from(symbol).checked_sub(FIRST)?;
        self.0.get(at as usize).map(String::as_str)
    }

    fn restored(&self, text: &str) -> String {
        let mut output = String::with_capacity(text.len());
        for symbol in text.chars() {
            match self.find(symbol) {
                Some(notation) => output.push_str(notation),
                None => output.push(symbol),
            }
        }
        output
    }
}

/// Та же надпись, в тексте которой места формул помечены. Рисунок букв и число
/// символов не меняются.
pub(crate) fn marked<'a>(
    ctx: &Context,
    galley: &Arc<Galley>,
    formulas: impl Iterator<Item = (usize, &'a str)>,
) -> Arc<Galley> {
    let known = ctx.plugin_or_default::<Notations>();
    let mut known = known.lock();
    let mut symbols: Vec<char> = galley.job.text.chars().collect();
    for (at, notation) in formulas {
        let number = known.0.len();
        let mark = char::from_u32(FIRST + number as u32).filter(|_| number < MOST);
        if let (Some(mark), Some(symbol)) = (mark, symbols.get_mut(at)) {
            *symbol = mark;
            known.0.push(notation.to_owned());
        }
    }
    let mut output = Galley::clone(galley);
    Arc::make_mut(&mut output.job).text = symbols.into_iter().collect();
    Arc::new(output)
}
