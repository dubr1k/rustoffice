"""Проверка комплекта RustOffice Ink без запуска приложения."""
from hashlib import sha256
from pathlib import Path
from struct import unpack_from

root = Path(__file__).resolve().parent
icons = root / "linux/icons"
ico = (root / "windows/rustoffice.ico").read_bytes()
# Эталонные файлы Ink. Одинаковая старая картинка на обеих ОС тоже ошибка.
if sha256(ico).hexdigest() != "0cb2e54b75e7e54566979a7494737e05d2d1e9510b306c508f6eb47852a0e7fa":
    raise SystemExit("Expected the RustOffice Ink application icon for Windows")
if sha256((icons / "512.png").read_bytes()).hexdigest() != "f3d7d564e4dba5314422ce49d57cf37a0de4fb0b97d009a39f89c5a30b5739f4":
    raise SystemExit("Unexpected 512px Linux icon")

# В ICO хранятся те же семь PNG, что в меню Linux, включая особый размер 16.
for i, size in enumerate((16, 24, 32, 48, 64, 128, 256)):
    length, offset = unpack_from("<II", ico, 6 + 16 * i + 8)
    if ico[offset:offset + length] != (icons / f"{size}.png").read_bytes():
        raise SystemExit(f"Windows and Linux icons differ at {size}px")
print("RustOffice Ink: Windows ICO and all eight Linux PNGs OK")
