//! Высказывания обсуждения.

use std::fmt;
use std::ops::Range;

use crate::CommentError;

/// Автор, которым подписано примечание без имени.
const NOBODY: &str = "RustOffice";

/// Номер примечания или ответа. Счёт у них общий, в файл номер не попадает.
#[derive(
    Debug,
    Clone,
    Copy,
    PartialEq,
    Eq,
    Hash,
    PartialOrd,
    Ord,
    Default,
    serde::Serialize,
    serde::Deserialize,
)]
pub struct CommentId(pub u32);

impl fmt::Display for CommentId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "c{}", self.0)
    }
}

impl CommentId {
    /// Разбирает запись `c3`.
    pub fn parse(text: &str) -> Option<Self> {
        text.strip_prefix('c')?.parse().ok().map(Self)
    }
}

/// Кто и когда написал.
#[derive(Debug, Clone, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
pub struct Signature {
    pub author: String,
    /// Время в записи `xsd:dateTime`.
    pub created: String,
}

impl Signature {
    /// Подпись без управляющих символов. Без имени она называет программу.
    pub fn new(author: &str, created: String) -> Self {
        let author = clean(author).replace(['\n', '\t'], " ");
        let author = match author.trim() {
            "" => NOBODY,
            known => known,
        };
        Self {
            author: author.to_owned(),
            created,
        }
    }
}

/// Одно высказывание: само примечание или ответ на него.
#[derive(Debug, Clone, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
pub struct Remark {
    pub id: CommentId,
    /// Место в исходном файле. Оттуда берётся всё, чего модель не знает.
    pub source: Option<usize>,
    pub signature: Signature,
    pub text: String,
}

impl Remark {
    pub fn new(id: CommentId, signature: &Signature, text: &str) -> Result<Self, CommentError> {
        Ok(Self {
            id,
            source: None,
            signature: Signature::new(&signature.author, signature.created.clone()),
            text: body(text)?,
        })
    }
}

/// Примечание с ответами.
#[derive(Debug, Clone, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
pub struct Thread {
    pub remark: Remark,
    pub is_resolved: bool,
    pub replies: Vec<Remark>,
}

impl Thread {
    pub fn new(remark: Remark) -> Self {
        Self {
            remark,
            ..Self::default()
        }
    }

    pub fn id(&self) -> CommentId {
        self.remark.id
    }

    /// Примечание и ответы по порядку.
    pub fn remarks(&self) -> impl Iterator<Item = &Remark> {
        std::iter::once(&self.remark).chain(&self.replies)
    }

    pub fn remarks_mut(&mut self) -> impl Iterator<Item = &mut Remark> {
        std::iter::once(&mut self.remark).chain(&mut self.replies)
    }

    /// Высказывание этого обсуждения.
    pub fn find(&self, id: CommentId) -> Option<&Remark> {
        self.remarks().find(|remark| remark.id == id)
    }
}

/// Свободный номер из промежутка: следующий за наибольшим.
pub fn free_id<'a>(threads: impl IntoIterator<Item = &'a Thread>, range: &Range<u32>) -> CommentId {
    let remarks = threads.into_iter().flat_map(Thread::remarks);
    let known = remarks
        .map(|remark| remark.id.0)
        .filter(|id| range.contains(id));
    let last = known.max().unwrap_or(range.start);
    CommentId(last.saturating_add(1))
}

/// Текст высказывания без управляющих символов и пустых краёв.
pub(crate) fn body(text: &str) -> Result<String, CommentError> {
    match clean(text).trim() {
        "" => Err(CommentError::Empty),
        text => Ok(text.to_owned()),
    }
}

fn clean(text: &str) -> String {
    // Перенос строки внутри абзаца в примечании ничем не отличается от нового.
    let text = text.replace("\r\n", "\n").replace(['\r', '\u{B}'], "\n");
    let is_allowed = |c: &char| match *c {
        '\n' | '\t' => true,
        '\u{FFFC}' | '\u{FFFE}' | '\u{FFFF}' => false,
        c => !c.is_control(),
    };
    text.chars().filter(is_allowed).collect()
}
