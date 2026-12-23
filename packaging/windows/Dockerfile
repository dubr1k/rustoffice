# Кросс-сборка RustOffice by dubr1k для Windows x64 (MSVC) на Linux.
# Заголовки и библиотеки Windows SDK и MSVC CRT cargo-xwin загружает при первой
# сборке в каталог /cargo-home/xwin. Их использование регулирует лицензия Microsoft.
FROM rust:1.100.1-slim-trixie
RUN apt-get update \
 && apt-get install -y --no-install-recommends clang lld llvm ca-certificates git python3 \
 && rm -rf /var/lib/apt/lists/*
RUN rustup target add x86_64-pc-windows-msvc && rustup component add clippy rustfmt
RUN cargo install --locked cargo-xwin --version 0.25.0
ENV XWIN_ACCEPT_LICENSE=1 XWIN_CACHE_DIR=/cargo-home/xwin CARGO_TERM_COLOR=never
WORKDIR /src
