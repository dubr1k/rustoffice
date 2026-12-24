# Сборка RustOffice by dubr1k для Windows

Архив для Windows x64 собирается на Linux в контейнере Docker:

```sh
sh packaging/windows/build.sh
```

Если `cargo xwin` уже доступен, например в задании CI, скрипт собирает без Docker. Иначе он создаёт образ из [Dockerfile](Dockerfile) с Rust 1.100.1 и cargo-xwin 0.25.0, собирает release по Cargo.lock для `x86_64-pc-windows-msvc` и складывает в новый каталог `artifacts/windows` папку и ZIP с тремя программами, значком и сценарием установки. При первой сборке cargo-xwin загружает заголовки и библиотеки Windows SDK и MSVC CRT. Их использование регулирует лицензия Microsoft. Кэш зависимостей хранится в `target/windows-cache`, промежуточная сборка — в `target/windows`. Каталоги можно сменить переменными `RUSTOFFICE_WINDOWS_CACHE` и `RUSTOFFICE_WINDOWS_TARGET`. Скрипт отказывается писать в существующий каталог результата.

Программы не подписаны. При первом запуске SmartScreen может предупредить о неизвестном издателе. Публикация, подпись Authenticode и установщик MSI не выполняются.

## Установка

Распакуйте архив и в его папке выполните

```powershell
powershell -NoProfile -ExecutionPolicy Bypass -File install.ps1
```

Сценарий ставит программы в `%LOCALAPPDATA%\Programs\RustOffice`, создаёт ярлык в меню «Пуск», добавляет RustOffice в «Открыть с помощью» для [13 форматов](../document-icons.txt) и Markdown и записывает удаление в «Параметры → Приложения». Права администратора не нужны. Программы по умолчанию не меняются.

У DOCX, DOC, ODT, RTF, TXT, XLSX, XLS, ODS, CSV, PPTX, PPT, ODP и PDF свои [значки ICO](DocumentIcons) по 16 размеров. Сценарий регистрирует отдельные идентификаторы `RustOffice.Document.<расширение>` и значения `DefaultIcon` в профиле пользователя. Для проверки выберите RustOffice в параметрах приложений по умолчанию и отключите миниатюры Проводника. Если до обновления был выбран общий `RustOffice.Document`, прежний значок может сохраняться до повторного выбора приложения. Общая запись остаётся для совместимости и Markdown.

- Папку с тем же именем, в которой нет отметки установки RustOffice, сценарий не трогает.
- Повторный запуск обновляет установленные файлы.
- Удаление — из «Параметры → Приложения» или командой с ключом `-Uninstall`. Убираются только файлы, ярлык и записи реестра, созданные установкой. Настройки и черновики в `%LOCALAPPDATA%\RustOffice` остаются.

Если RustOffice уже открыт, документ из Проводника становится новой вкладкой в том же окне. [Устройство и ограничения](../../docs/decisions/0008-single-window.md). Перед обновлением и удалением закройте программу, иначе сценарий остановится.

Если видеокарта не поддерживает OpenGL 2.0, окно открывается через Direct3D 12. Способ можно задать переменной `RUSTOFFICE_RENDERER` со значением `opengl` или `directx`. [Подробности](../../docs/decisions/0009-windows-rendering.md).

CLI и сервер MCP лежат в той же папке: `rustoffice.exe` и `rustoffice-mcp.exe`. Подключение к Claude Code и Codex описано в [руководстве для агентов](../../skills/README.ru.md).

## Распознавание сканов

Для OCR установите [Tesseract](https://github.com/UB-Mannheim/tesseract/wiki) с русским и английским языками. RustOffice ищет программу в `PATH` и в `C:\Program Files\Tesseract-OCR`. Другой путь задаёт переменная `RUSTOFFICE_TESSERACT`, каталог словарей — `TESSDATA_PREFIX`. Без Tesseract просмотр PDF и обычные правки работают.
