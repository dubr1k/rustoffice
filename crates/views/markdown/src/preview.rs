//! Дерево предпросмотра. Большой документ разбирается в отдельном потоке,
//! до готовности показывается прежнее дерево.

use std::sync::mpsc::{Receiver, TryRecvError, channel};

use egui::Context;
use ro_markdown::{Block, MarkdownSession, preview};
use ro_session::{DocumentId, Revision};

use crate::stack::Stack;

/// До этого размера разбор занимает доли миллисекунды.
const INSTANT: usize = 64 << 10;

type Stamp = (DocumentId, Revision);

/// Готовое дерево вместе со своим текстом.
type Ready = (String, Vec<Block>);

#[derive(Default)]
pub(crate) struct Parsed {
    pub blocks: Vec<Block>,
    /// Текст, из которого построено дерево.
    pub text: String,
    /// Сколько раз дерево заменяли.
    pub count: u64,
    pub stack: Stack,
    /// Правка, для которой построено дерево.
    stamp: Option<Stamp>,
    pending: Option<(Stamp, Receiver<Ready>)>,
    width: f32,
}

impl Parsed {
    pub fn update(&mut self, ctx: &Context, session: &MarkdownSession, width: f32) {
        let stamp = (session.id(), session.revision());
        if let Some((wanted, receiver)) = &self.pending {
            match receiver.try_recv() {
                Ok((text, blocks)) => {
                    let wanted = *wanted;
                    self.pending = None;
                    self.replace(text, blocks, wanted);
                }
                Err(TryRecvError::Disconnected) => self.pending = None,
                Err(TryRecvError::Empty) => {
                    ctx.request_repaint_after(std::time::Duration::from_millis(30));
                }
            }
        }
        if self.stamp != Some(stamp) && self.pending.is_none() {
            let text = session.model().text();
            if text.len() <= INSTANT {
                self.replace(text.to_owned(), preview(text), stamp);
            } else {
                self.start(ctx, text.to_owned(), stamp);
            }
        }
        if self.width != width {
            self.width = width;
            self.estimate(0);
        }
    }

    fn start(&mut self, ctx: &Context, text: String, stamp: Stamp) {
        let (sender, receiver) = channel();
        let ctx = ctx.clone();
        let work = move || {
            let blocks = preview(&text);
            if sender.send((text, blocks)).is_ok() {
                ctx.request_repaint();
            }
        };
        let thread = std::thread::Builder::new().name("markdown preview".to_owned());
        if thread.spawn(work).is_ok() {
            self.pending = Some((stamp, receiver));
        }
    }

    fn replace(&mut self, text: String, blocks: Vec<Block>, stamp: Stamp) {
        // Блоки до правки сохраняют измеренную высоту.
        let pairs = self.blocks.iter().zip(&blocks);
        let same = pairs.take_while(|(old, new)| old == new).count();
        self.blocks = blocks;
        self.text = text;
        self.count += 1;
        self.stamp = Some(stamp);
        self.estimate(same);
    }

    fn estimate(&mut self, from: usize) {
        let columns = (self.width / 8.0).max(8.0);
        let heights = self.blocks[from..].iter().map(|block| {
            let rows = (block.range.len() as f32 / columns).ceil().max(1.0);
            rows * 22.0 + 12.0
        });
        let heights: Vec<f32> = heights.collect();
        let range = from.min(self.stack.len())..self.stack.len();
        self.stack.splice(range, heights.into_iter());
    }

    /// Блок верхнего уровня, в котором находится байт исходника.
    pub fn block_at(&self, offset: usize) -> Option<usize> {
        let after = self
            .blocks
            .partition_point(|block| block.range.start <= offset);
        after.checked_sub(1)
    }
}
