//! Изменение областей перехода. Номера страниц и ссылок считаются с нуля.

use crate::{Document, EditError, Link, LinkTarget, Operation, PdfTransaction, Rect, Selection};
use ro_i18n::Phrase;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LinkAddress {
    Web(String),
    Page(usize),
}

#[derive(Debug, Clone, PartialEq)]
pub enum LinkEdit {
    Add {
        rect: Rect,
        to: LinkAddress,
    },
    Set {
        index: usize,
        rect: Option<Rect>,
        to: Option<LinkAddress>,
    },
    Remove(usize),
}

const INVALID: EditError = EditError::InvalidLink(Phrase::new(
    "укажите полный адрес сайта с http:// или https:// без пароля и пробелов",
    "enter a full http:// or https:// web address without credentials or spaces",
));
const UNKNOWN: EditError = EditError::InvalidLink(Phrase::new(
    "на странице нет такой ссылки",
    "no such link on this page",
));

/// URI в PDF — байтовая строка ASCII. В пути и запросе кодируем UTF-8 по байтам.
fn address(url: &str) -> Result<String, EditError> {
    let url = url.trim();
    let (scheme, rest) = url.split_once("://").ok_or(INVALID)?;
    let server = rest.split(['/', '?', '#']).next().unwrap_or_default();
    if !(scheme.eq_ignore_ascii_case("https") || scheme.eq_ignore_ascii_case("http"))
        || !valid_host(server)
        || url.contains('\\')
        || url.len() > 8192
        || url.chars().any(|c| c.is_control() || c.is_whitespace())
    {
        return Err(INVALID);
    }
    let mut output = String::new();
    for byte in url.bytes() {
        if byte.is_ascii() && !b"\"<>^\x60{|}".contains(&byte) {
            output.push(char::from(byte));
        } else {
            output.push_str(&format!("%{byte:02X}"));
        }
    }
    if output.len() > 8192 {
        return Err(INVALID);
    }
    Ok(output)
}

fn valid_host(server: &str) -> bool {
    if server.starts_with('[') {
        return server.parse::<std::net::SocketAddrV6>().is_ok()
            || server
                .strip_prefix('[')
                .and_then(|s| s.strip_suffix(']'))
                .is_some_and(|s| s.parse::<std::net::Ipv6Addr>().is_ok());
    }
    let name = match server.split_once(':') {
        Some((host, port)) if port.parse::<u16>().is_ok() => host,
        Some(_) => return false,
        None => server,
    };
    name.len() <= 254
        && name
            .strip_suffix('.')
            .unwrap_or(name)
            .split('.')
            .all(|part| {
                !part.is_empty()
                    && part.len() <= 63
                    && !part.starts_with('-')
                    && !part.ends_with('-')
                    && part.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'-')
            })
}

impl Document {
    fn link_target(&self, to: LinkAddress) -> Result<LinkTarget, EditError> {
        match to {
            LinkAddress::Web(url) => address(&url).map(LinkTarget::Web),
            LinkAddress::Page(index) => self.destination(index, None),
        }
    }

    /// Остальные ссылки сохраняют свои номера в исходном массиве Annots.
    pub fn edit_link(&self, page: usize, edit: LinkEdit) -> Result<PdfTransaction, EditError> {
        let mut links = self.page(page)?.links.clone();
        let area = |rect: Rect| {
            if !rect.is_finite() || rect.width < 2.0 || rect.height < 2.0 {
                return Err(EditError::InvalidRegion);
            }
            self.region(page, rect)
        };
        let (label, region) = match edit {
            LinkEdit::Add { rect, to } => {
                let rect = area(rect)?;
                links.push(Link {
                    rect,
                    target: Some(self.link_target(to)?),
                    is_named: false,
                    origin: None,
                });
                (Phrase::new("Добавление ссылки", "Add link"), Some(rect))
            }
            LinkEdit::Set { index, rect, to } => {
                if rect.is_none() && to.is_none() {
                    return Err(EditError::InvalidLink(Phrase::new(
                        "укажите новую область или адрес ссылки",
                        "specify a new link region or destination",
                    )));
                }
                let link = links.get_mut(index).ok_or(UNKNOWN)?;
                if let Some(rect) = rect {
                    link.rect = area(rect)?;
                }
                if let Some(to) = to {
                    link.target = Some(self.link_target(to)?);
                    link.is_named = false;
                }
                (
                    Phrase::new("Изменение ссылки", "Edit link"),
                    Some(link.rect),
                )
            }
            LinkEdit::Remove(index) => {
                if index >= links.len() {
                    return Err(UNKNOWN);
                }
                links.remove(index);
                (Phrase::new("Удаление ссылки", "Delete link"), None)
            }
        };
        Ok(
            PdfTransaction::single(label, Operation::SetLinks { page, links }).select(Selection {
                page,
                region,
                ..Selection::default()
            }),
        )
    }
}
