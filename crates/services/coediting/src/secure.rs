//! Знакомство сторон и общий ключ соединения.
//!
//! Noise_NKpsk0: участник знает открытый ключ ведущего и секрет приглашения.
//! Без секрета ведущий не ответит, а без закрытого ключа ответ не подделать.

use std::io::{self, Read, Write};
use std::sync::Arc;

use snow::{Builder, HandshakeState, StatelessTransportState};

use crate::Invite;

const PATTERN: &str = "Noise_NKpsk0_25519_ChaChaPoly_SHA256";
/// Начало соединения: чужая программа на этом порту узнаётся сразу. Последний
/// знак — версия обмена.
const GREETING: &[u8; 8] = b"rustoff1";
/// Сообщения знакомства: ключ в 32 байта и метка в 16.
const STEP: usize = 48;

/// Закрытый ключ ведущего. Новый для каждого сеанса.
pub(crate) struct Keys {
    pub private: Vec<u8>,
    pub public: [u8; 32],
}

/// Приглашение, каким его знает ведущий.
#[derive(Clone)]
pub(crate) struct Pass {
    pub id: [u8; 8],
    pub secret: [u8; 32],
}

pub(crate) fn random<const N: usize>() -> io::Result<[u8; N]> {
    let mut bytes = [0; N];
    getrandom::fill(&mut bytes).map_err(io::Error::other)?;
    Ok(bytes)
}

fn builder<'a>() -> io::Result<Builder<'a>> {
    Ok(Builder::new(PATTERN.parse().map_err(io::Error::other)?))
}

impl Keys {
    pub fn new() -> io::Result<Self> {
        let pair = builder()?.generate_keypair().map_err(io::Error::other)?;
        let public = pair.public.try_into();
        Ok(Self {
            private: pair.private,
            public: public.map_err(|_| io::Error::other("ключ другой длины"))?,
        })
    }
}

/// Открытая часть знакомства входит в подпись обеих сторон.
fn prologue(id: &[u8; 8]) -> [u8; 16] {
    let mut output = [0; 16];
    output[..8].copy_from_slice(GREETING);
    output[8..].copy_from_slice(id);
    output
}

fn finish(state: HandshakeState) -> io::Result<Arc<StatelessTransportState>> {
    let state = state.into_stateless_transport_mode();
    state.map(Arc::new).map_err(io::Error::other)
}

fn send(state: &mut HandshakeState, stream: &mut impl Write) -> io::Result<()> {
    let mut bytes = [0; STEP];
    let length = state.write_message(&[], &mut bytes);
    match length.map_err(io::Error::other)? {
        STEP => stream.write_all(&bytes),
        _ => Err(io::Error::other("знакомство другой длины")),
    }
}

fn receive(state: &mut HandshakeState, stream: &mut impl Read) -> io::Result<()> {
    let mut bytes = [0; STEP];
    stream.read_exact(&mut bytes)?;
    let read = state.read_message(&bytes, &mut [0; STEP]);
    read.map(drop).map_err(io::Error::other)
}

/// Участник знакомится первым.
pub(crate) fn call(
    invite: &Invite,
    stream: &mut (impl Read + Write),
) -> io::Result<Arc<StatelessTransportState>> {
    let start = prologue(&invite.id);
    let state = builder()?
        .prologue(&start)
        .and_then(|own| own.psk(0, &invite.secret))
        .and_then(|own| own.remote_public_key(&invite.key))
        .and_then(Builder::build_initiator);
    let mut state = state.map_err(io::Error::other)?;
    stream.write_all(&start)?;
    send(&mut state, stream)?;
    receive(&mut state, stream)?;
    finish(state)
}

/// Ведущий отвечает тому, кто знает одно из приглашений. Возвращает его
/// номер.
pub(crate) fn answer(
    keys: &Keys,
    passes: &[Pass],
    stream: &mut (impl Read + Write),
) -> io::Result<(usize, Arc<StatelessTransportState>)> {
    let mut start = [0; 16];
    stream.read_exact(&mut start)?;
    let known = |pass: &Pass| prologue(&pass.id) == start;
    let index = passes.iter().position(known);
    let index = index.ok_or_else(|| io::Error::other("чужое приветствие"))?;
    let state = builder()?
        .prologue(&start)
        .and_then(|own| own.psk(0, &passes[index].secret))
        .and_then(|own| own.local_private_key(&keys.private))
        .and_then(Builder::build_responder);
    let mut state = state.map_err(io::Error::other)?;
    receive(&mut state, stream)?;
    send(&mut state, stream)?;
    Ok((index, finish(state)?))
}
