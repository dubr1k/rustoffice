//! Адрес этого компьютера в сети.

use std::net::{IpAddr, Ipv4Addr, UdpSocket};

/// Адрес, с которого компьютер выходит в сеть. Пакеты при этом не
/// отправляются: система только выбирает сетевое подключение.
pub fn own_address() -> Option<IpAddr> {
    let socket = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0)).ok()?;
    // Адрес из промежутка для документации (RFC 5737), за ним никого нет.
    socket.connect((Ipv4Addr::new(192, 0, 2, 1), 9)).ok()?;
    let address = socket.local_addr().ok()?.ip();
    (!address.is_unspecified() && !address.is_loopback()).then_some(address)
}
