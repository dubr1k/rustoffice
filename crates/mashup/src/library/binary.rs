//! Двоичные данные: части, сжатие, запись числами.

use std::io::Read;

use flate2::Compression;
use flate2::read::{DeflateDecoder, DeflateEncoder, MultiGzDecoder};
use flate2::write::GzEncoder;

use super::{Arguments, Row, values_of, wrong_type};
use crate::fault::Fault;
use crate::value::{Cell, Value};

/// Больше из архива не достаём: он может быть бомбой.
const MAX_UNPACKED: u64 = 256 * 1024 * 1024;

const NONE: f64 = -1.0;
const GZIP: f64 = 0.0;
const DEFLATE: f64 = 1.0;

pub(super) const TABLE: &[Row] = &[
    ("#binary", 1, 1, |e, a| match a.at(0) {
        Value::List(_) => call(e, "Binary.FromList", a),
        Value::Text(_) => call(e, "Binary.FromText", a),
        Value::Binary(_) | Value::Null => Ok(a.at(0).clone()),
        other => Err(wrong_type(other, "binary")),
    }),
    ("Binary.ApproximateLength", 1, 1, |_, a| {
        Ok(Value::Number(a.binary(0)?.len() as f64))
    }),
    ("Binary.Buffer", 1, 1, |_, a| Ok(a.at(0).clone())),
    ("Binary.Combine", 1, 1, |_, a| {
        let mut output = Vec::new();
        for item in values_of(a.list(0)?)? {
            match item {
                Value::Binary(bytes) => output.extend_from_slice(&bytes),
                other => return Err(wrong_type(&other, "binary")),
            }
        }
        Ok(Value::Binary(output.into()))
    }),
    ("Binary.Compress", 2, 2, |_, a| {
        if !a.has(0) {
            return Ok(Value::Null);
        }
        let bytes = a.binary(0)?;
        let mut output = Vec::new();
        let level = Compression::default();
        let done = match a.number(1)? {
            NONE => return Ok(a.at(0).clone()),
            GZIP => {
                let mut packer = GzEncoder::new(&mut output, level);
                std::io::Write::write_all(&mut packer, bytes)
                    .and_then(|()| packer.finish().map(|_| ()))
            }
            DEFLATE => DeflateEncoder::new(&bytes[..], level)
                .read_to_end(&mut output)
                .map(|_| ()),
            _ => return Err(unknown()),
        };
        done.map_err(|_| broken())?;
        Ok(Value::Binary(output.into()))
    }),
    ("Binary.Decompress", 2, 2, |_, a| {
        if !a.has(0) {
            return Ok(Value::Null);
        }
        let bytes = a.binary(0)?;
        match a.number(1)? {
            NONE => Ok(a.at(0).clone()),
            GZIP => unpacked(MultiGzDecoder::new(&bytes[..])),
            DEFLATE => unpacked(DeflateDecoder::new(&bytes[..])),
            _ => Err(unknown()),
        }
    }),
    ("Binary.FromList", 1, 1, |_, a| {
        let items = values_of(a.list(0)?)?;
        let bytes: Result<Vec<u8>, Fault> = (0..items.len())
            .map(|at| {
                let number = items.count(at)?;
                u8::try_from(number).map_err(|_| {
                    Fault::expression(
                        "байт — число от 0 до 255",
                        "a byte is a number from 0 to 255",
                    )
                })
            })
            .collect();
        Ok(Value::Binary(bytes?.into()))
    }),
    ("Binary.FromText", 1, 2, |_, a| {
        if !a.has(0) {
            return Ok(Value::Null);
        }
        let text = a.text(0)?;
        let bytes = if a.number_or(1, 0.0)? == 1.0 {
            hex(text)
        } else {
            ro_codecs::base64::decode(text)
        };
        bytes
            .map(|own: Vec<u8>| Value::Binary(own.into()))
            .ok_or_else(|| {
                Fault::format(
                    "двоичные данные записаны с ошибкой",
                    "invalid binary encoding",
                )
            })
    }),
    ("Binary.Length", 1, 1, |_, a| {
        Ok(Value::Number(a.binary(0)?.len() as f64))
    }),
    ("Binary.Range", 2, 3, |_, a| {
        let bytes = a.binary(0)?;
        let start = a.count(1)?.min(bytes.len());
        let count = a.count_or(2, usize::MAX)?.min(bytes.len() - start);
        Ok(Value::Binary(bytes[start..start + count].into()))
    }),
    ("Binary.Split", 2, 2, |_, a| {
        let size = a.count(1)?;
        if size == 0 {
            return Err(Fault::expression(
                "размер части должен быть больше нуля",
                "the page size must be positive",
            ));
        }
        let parts = a.binary(0)?.chunks(size);
        Ok(Value::list(parts.map(|own| Value::Binary(own.into()))))
    }),
    ("Binary.ToList", 1, 1, |_, a| {
        let bytes = a.binary(0)?.iter();
        Ok(Value::list(bytes.map(|own| Value::Number(f64::from(*own)))))
    }),
    ("Binary.ToText", 1, 2, |e, a| {
        if !a.has(0) {
            return Ok(Value::Null);
        }
        if a.number_or(1, 0.0)? == 1.0 {
            let digits = a.binary(0)?.iter().map(|own| format!("{own:02x}"));
            return Ok(Value::text(digits.collect::<String>()));
        }
        super::convert::to_text(a.at(0), e.culture).map(Value::text)
    }),
];

fn call(eval: &mut crate::eval::Eval<'_>, name: &str, a: &[Value]) -> Cell {
    eval.call(&super::find(name).unwrap_or_default(), a)
}

fn hex(text: &str) -> Option<Vec<u8>> {
    if !text.len().is_multiple_of(2) {
        return None;
    }
    (0..text.len() / 2)
        .map(|at| u8::from_str_radix(text.get(at * 2..at * 2 + 2)?, 16).ok())
        .collect()
}

fn unpacked(source: impl Read) -> Cell {
    let mut output = Vec::new();
    source
        .take(MAX_UNPACKED + 1)
        .read_to_end(&mut output)
        .map_err(|_| broken())?;
    if output.len() as u64 > MAX_UNPACKED {
        return Err(Fault::format(
            "распакованные данные больше 256 МБ",
            "the unpacked data is larger than 256 MB",
        ));
    }
    Ok(Value::Binary(output.into()))
}

fn broken() -> Fault {
    Fault::format("сжатые данные повреждены", "the compressed data is damaged")
}

fn unknown() -> Fault {
    Fault::expression(
        "поддерживается сжатие GZip и Deflate",
        "only GZip and Deflate compression is supported",
    )
}
