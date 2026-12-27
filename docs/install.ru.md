# Установка RustOffice by dubr1k 0.1.0

[English](install.md) · [На главную](../README.ru.md) · [macOS](#macos) · [Windows](#windows) · [Linux](#linux) · [Обновление и откат](#обновление-и-откат)

В каждом архиве есть настольное приложение с пятью редакторами, утилита `rustoffice` и сервер `rustoffice-mcp`. Для установки готовой сборки не нужны Rust, Docker, Microsoft Office или подключение к ИИ. Словари проверки правописания включены. Распознавание сканов подключается отдельно.

## Где скачать

1. Войдите в GitHub и откройте [Build RustOffice для ветки main](https://github.com/dubr1k/rustoffice/actions/workflows/build.yml?query=branch%3Amain+is%3Asuccess). Выберите успешный запуск с зелёной отметкой. В [справке GitHub](https://docs.github.com/en/actions/how-tos/manage-workflow-runs/download-workflow-artifacts) описаны права на скачивание.
2. Перейдите к **Summary → Artifacts** и нажмите на имя файла для вашей системы. **Code → Download ZIP** скачивает исходный код. Для установки нужен файл с номером версии и названием ОС.
3. Сохраните архив, номер запуска, идентификатор коммита и SHA-256 из сводки. Срок хранения в Actions — 14 дней. Разные сборки 0.1.0 могут иметь одинаковые имена файлов. Если срок истёк, выберите более свежий запуск или [соберите из исходников](../README.ru.md#запуск-из-исходников).
4. **До распаковки** выполните проверку из раздела своей ОС. Сравните все 64 символа полученной суммы со значением SHA-256 для того же файла и запуска. Регистр букв не важен. Если суммы различаются, не запускайте содержимое архива.

Если RustOffice уже установлен, сначала [сохраните резервную копию](#обновление-и-откат). Команды ниже предполагают, что архив лежит в папке «Загрузки». При другом расположении откройте терминал в папке с архивом.

## macOS

В меню **Apple → Об этом Mac** посмотрите название чипа. Для Apple M1, M2 и следующих поколений нужен `RustOffice-0.1.0-macos-arm64.zip`. Для процессора Intel нужен `RustOffice-0.1.0-macos-x86_64.zip`. Если Safari распаковывает ZIP автоматически, сохраните исходный ZIP для проверки.

В Терминале выполните команды и проверьте строку с именем своего архива.

```sh
cd "$HOME/Downloads"
shasum -a 256 RustOffice-0.1.0-macos-*.zip
```

1. Дважды нажмите на проверенный ZIP в Finder. Перенесите весь пакет `RustOffice.app` в «Программы» (`/Applications`). Для установки только себе можно использовать `~/Applications`. Тогда замените `/Applications` на `$HOME/Applications` и в командах ниже.
2. Проверьте целостность подписи. При успехе команда завершается без сообщения.

```sh
codesign --verify --deep --strict "/Applications/RustOffice.app"
```

3. Откройте RustOffice из «Программ». Пакет подписан локально (ad hoc), без Developer ID и нотаризации. Если macOS не может подтвердить разработчика, для проверенного файла из доверенного источника следуйте [инструкции Apple](https://support.apple.com/ru-ru/102445) в разделе «Конфиденциальность и безопасность». При сообщении о повреждении или вредоносном ПО остановитесь.
4. Проверьте версию. Ожидается `rustoffice 0.1.0 (RustOffice by dubr1k)`.

```sh
"/Applications/RustOffice.app/Contents/MacOS/rustoffice" --version
```

**Удаление.** Закройте приложение и переместите `RustOffice.app` в корзину. Профиль хранится отдельно.

## Windows

Выберите `RustOffice-0.1.0-windows-x64.zip` для 64-разрядной Windows на Intel или AMD. Откройте папку с ZIP в Проводнике и запустите в ней PowerShell. Проверьте архив.

```powershell
Get-FileHash -Algorithm SHA256 -LiteralPath .\RustOffice-0.1.0-windows-x64.zip
```

1. В Проводнике выберите **Извлечь все**. Откройте вложенную папку, где рядом лежат `install.ps1` и `rustoffice-desktop.exe`. Для запуска без установки оставьте всю папку вместе и откройте EXE. Программы без подписи Authenticode, поэтому возможна проверка SmartScreen.
2. Для установки откройте PowerShell **в папке с install.ps1**. Права администратора не нужны. Проверьте источник архива и содержимое сценария. Параметр [ExecutionPolicy](https://learn.microsoft.com/en-us/powershell/module/microsoft.powershell.core/about/about_powershell_exe?view=powershell-5.1#-executionpolicy) действует только в этом процессе. Если установка запрещена политикой организации, обратитесь к администратору.

```powershell
powershell.exe -NoProfile -ExecutionPolicy Bypass -File .\install.ps1
```

3. Откройте **Пуск → RustOffice by dubr1k**. Сценарий устанавливает программы в `%LOCALAPPDATA%\Programs\RustOffice` и добавляет пункт «Открыть с помощью». Выбор программ по умолчанию сохраняется. Проверьте версию.

```powershell
& "$env:LOCALAPPDATA\Programs\RustOffice\rustoffice.exe" --version
```

**Удаление.** Закройте программу и откройте **Параметры → Приложения → Установленные приложения → RustOffice by dubr1k → Удалить**. Для переносной копии достаточно удалить распакованную папку, предварительно сохранив свои файлы.

## Linux

Архив `rustoffice-0.1.0-linux-x86_64.tar.gz` собран на Ubuntu 24.04 для x86-64. Нужны glibc 2.39 или новее, библиотеки OpenSSL 3 (`libssl.so.3` и `libcrypto.so.3`) и графический сеанс Wayland или X11. Команда `uname -m` показывает архитектуру, `getconf GNU_LIBC_VERSION` — версию glibc.

```sh
cd "$HOME/Downloads"
sha256sum rustoffice-0.1.0-linux-x86_64.tar.gz
```

Распакуйте архив в пустую папку. Выполните установку от своего пользователя без `sudo`.

```sh
work=$(mktemp -d "$HOME/rustoffice-install.XXXXXXXX") &&
tar -xzf rustoffice-0.1.0-linux-x86_64.tar.gz -C "$work" &&
cd "$work/rustoffice-0.1.0-linux-x86_64" &&
sh install.sh &&
"$HOME/.local/bin/rustoffice" --version
```

Откройте RustOffice в меню приложений или выполните `"$HOME/.local/bin/rustoffice-desktop"`. Для пробного запуска из распакованной папки до установки подойдёт `./bin/rustoffice-desktop`. Если отсутствуют значки, проверьте наличие пакетов `shared-mime-info` и `desktop-file-utils`. При ошибке `GLIBC_… not found` используйте [сборку на своей системе](../packaging/linux/README.md).

**Удаление.** Сохраните архив или папку с `install.sh`. Установщик не копирует себя в `~/.local`. Из распакованного каталога выполните `sh install.sh --uninstall`. Если вы передавали `--prefix /абсолютный/путь`, укажите тот же префикс при обновлении и удалении.

## Первая проверка и OCR

Создайте тестовый документ, введите фразу, сохраните его, закройте и откройте снова. Начните со своих копий. [Матрица совместимости](compatibility.md) описывает ограничения форматов. Для правописания нажмите **F7**.

Для распознавания сканов установите Tesseract 5 и языки `rus` и `eng`. Эти компоненты устанавливаются отдельно от архивов GitHub Actions.

- На Mac с [Homebrew](https://formulae.brew.sh/formula/tesseract-lang) выполните `brew install tesseract tesseract-lang`.
- В Ubuntu выполните `sudo apt install tesseract-ocr tesseract-ocr-rus tesseract-ocr-eng`.
- В Windows [выберите установщик Tesseract](https://github.com/UB-Mannheim/tesseract/wiki) и добавьте оба языка.

Перезапустите RustOffice. В команде проверки версии замените `--version` на `capabilities --json`. Если `features.ocr.available` равно `true`, но в `features.ocr.languages` нет `rus`, установите русские языковые данные. Другой путь к программе задаёт `RUSTOFFICE_TESSERACT`, к языковым данным — `TESSDATA_PREFIX`. Для подключения [CLI и MCP](../skills/README.ru.md) используйте исполняемые файлы из той же папки.

## Обновление и откат

1. Сохраните документы и завершите приложение, CLI и сервер MCP. Сохраните прежний архив, отдельную копию документов и копию папки профиля, если она уже создана.

| Система | Настройки, черновики и история версий |
|---|---|
| macOS | `~/Library/Application Support/RustOffice` |
| Windows | `%LOCALAPPDATA%\RustOffice` |
| Linux | `~/.local/state/rustoffice` или `$XDG_STATE_HOME/rustoffice`, если задан абсолютный путь |

2. Для обновления проверьте и распакуйте новый архив отдельно. На Mac замените приложение целиком. В Windows запустите сценарий из **новой распакованной папки**. В Linux повторите установку с прежним префиксом.
3. Проверьте версию, откройте тестовую копию и убедитесь, что доступны нужные настройки и история. История связана с путём к документу.
4. Для отката закройте приложение и повторите установку из сохранённого прежнего архива. Если нужен старый профиль, сначала скопируйте текущий в отдельное место. Затем верните резервную копию профиля. Удаление приложения оставляет профиль на диске. Перенос профиля между разными версиями ещё не проверен.
