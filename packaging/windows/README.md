# Сборка RustOffice by dubr1k для Windows

Для установки готовой версии 0.1.3 скачайте [мастер EXE](https://github.com/dubr1k/rustoffice/releases/download/v0.1.3/RustOffice-0.1.3-windows-x64-Setup.exe) и следуйте [инструкции](../../docs/install.ru.md#windows). При [переходе с 0.1.3](../../docs/install.ru.md#переход-с-013) один раз запустите новый мастер вручную. Встроенная установка последующих обновлений рассчитана на штатный каталог `%LOCALAPPDATA%\Programs\RustOffice` с отметкой установщика. Для переносной копии распакуйте новый ZIP в отдельную папку.

В [GitHub Actions](../../.github/workflows/build.yml) архив собирается на Windows x64. Для повторения на Windows нужны Git Bash, Rust с целью `x86_64-pc-windows-msvc`, Visual Studio Build Tools с C++ и Windows SDK, LLVM с `llvm-objdump` и `llvm-rc` и Python 3 под именем `python`. Запустите из корня проекта в Git Bash

```sh
sh packaging/windows/build.sh
```

Сценарий собирает release по Cargo.lock, проверяет таблицу импорта DLL для каждой программы и создаёт в новом каталоге `artifacts/windows` папку и ZIP с тремя программами, значками, уведомлениями и сценарием установки. Чтобы сменить каталог результата, передайте новый путь первым аргументом. В Git Bash используйте относительный путь или путь вида `/d/build`.

На Linux та же команда запускает кросс-сборку. Если доступны `cargo xwin`, `llvm-rc` и `llvm-objdump`, скрипт обходится без Docker. Для сборки в контейнере используется [Dockerfile](Dockerfile) с Rust 1.100.1 и cargo-xwin 0.25.0. При первой сборке cargo-xwin загружает заголовки и библиотеки Windows SDK и MSVC CRT. Их использование регулирует лицензия Microsoft. Кэш контейнера хранится в `target/windows-cache`, промежуточная сборка — в `target/windows`. Каталоги можно сменить переменными `RUSTOFFICE_WINDOWS_CACHE` и `RUSTOFFICE_WINDOWS_TARGET`.

Программы не подписаны. При первом запуске SmartScreen может предупредить о неизвестном издателе. Публикация, подпись Authenticode и установщик MSI не выполняются.

## Значок приложения

В [rustoffice.ico](rustoffice.ico) семь размеров RustOffice Ink от 16 до 256 пикселей. [Общий сценарий сборки](icon.rs) встраивает их в `rustoffice-desktop.exe`, `rustoffice.exe` и `rustoffice-mcp.exe` для MSVC с помощью `llvm-rc` или `rc.exe` из Windows SDK. Мастер, ярлык, «Открыть с помощью» и список установленных программ используют тот же ICO. [Значок окна](../../apps/desktop/src/icon.rs) загружается из общего PNG размером 256 × 256. [Проверка комплекта](../test-app-icons.py) сверяет каждый размер ICO с оригинальными PNG.

## Установщик EXE

Старые ZIP с голубой буквой R не подходят для нового мастера. Версию берите из [Cargo.toml](../../Cargo.toml) той же сборки, что и ZIP. После сборки добавьте [NSIS 3.13](https://nsis.sourceforge.io/Download/) в PATH и выполните из корня проекта в Git Bash

```sh
version=$(sed -n 's/^version = "\([^"]*\)"[[:space:]]*$/\1/p' Cargo.toml | head -n 1)
bash tools/ci/windows-setup/build.sh "artifacts/windows/RustOffice-$version-windows-x64.zip" artifacts/setup
```

В новом каталоге появятся `RustOffice-<версия>-windows-x64-Setup.exe` и файл `.exe.sha256`. Для установки достаточно одного EXE. Запустите мастер, нажмите **Установить**, оставьте флажок запуска приложения и нажмите **Готово**. Для установки без окна и запуска приложения предусмотрен параметр `/S`.

[Сборщик](../../tools/ci/windows-setup/build.sh) берёт из проверенного ZIP три программы с точными именами. Значки, сценарий установки и уведомления, включая LICENSE и NOTICE, добавляет из исходников. Используйте архив того же выпуска и сверяйте SHA-256 до сборки. [Проверка на Windows](../../tools/ci/README.md#установщик-windows) проводится отдельно от сборки ZIP.

[Мастер](../../tools/ci/windows-setup/setup.nsi) работает с правами текущего пользователя. Он распаковывает файлы во временный каталог, выполняет штатный `install.ps1` в системном PowerShell x64, проверяет результат и предлагает открыть установленное приложение. В случае ошибки запуск пропускается. Для обновления и удаления остаются прежние путь установки и регистрация в Windows.

28 декабря 2026 года [мастер 0.1.1](https://github.com/dubr1k/rustoffice/actions/runs/52321431557) прошёл проверку на Windows Server 2025 x64. Программы взяты из [сборки MSVC release](https://github.com/dubr1k/rustoffice/actions/runs/52291594623) коммита `567c45c2`, мастер собран из `d6422fb9`. Проверены установка через окно, запуск и закрытие приложения, повторная установка, CLI, MCP, удаление и сохранность постороннего файла с меткой NTFS. Для Windows 11 нужна отдельная проверка мастера.

29 декабря 2026 года [мастер Ink для 0.1.1](https://github.com/dubr1k/rustoffice/actions/runs/52388352229) прошёл тот же сценарий на Windows Server 2025 x64. [Пакет MSVC release](https://github.com/dubr1k/rustoffice/actions/runs/52384595121/job/162033506259) собран из исходников тега `v0.1.1` (коммит `567c45c2`) с упаковкой из `7e6d5da9`. Проверены значки установщика и программы, ярлык «Пуск», регистрация в Windows и оба значка открытого окна (16 и 32 пикселя). Во время теста значок приложения заменили на значок DOCX. При повторной установке той же версии мастер восстановил RustOffice Ink.

## Установка из ZIP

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
