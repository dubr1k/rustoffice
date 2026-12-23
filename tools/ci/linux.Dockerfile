# Проверки RustOffice by dubr1k на Linux: сборка, тесты, OCR и обмен с LibreOffice.
FROM rust:1.100.1-slim-trixie
RUN apt-get update \
 && apt-get install -y --no-install-recommends \
      pkg-config libssl-dev ca-certificates git python3 desktop-file-utils \
      tesseract-ocr tesseract-ocr-rus tesseract-ocr-eng \
      libreoffice-writer-nogui libreoffice-calc-nogui libreoffice-impress-nogui \
      fonts-dejavu-core fonts-liberation2 strace \
 && rm -rf /var/lib/apt/lists/*
RUN rustup component add clippy rustfmt
ENV CARGO_TERM_COLOR=never LANG=C.UTF-8
