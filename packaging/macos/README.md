# Локальная сборка RustOffice для macOS

Для установки готового ZIP см. [инструкцию для Mac](../../docs/install.ru.md#macos). Файлы для Apple Silicon и Intel различаются.

В корне проекта выполните

```sh
sh packaging/macos/build.sh
open "artifacts/macos/RustOffice.app"
artifacts/macos/bin/rustoffice capabilities --json
```

Нужны Rust 1.95 или новее, Command Line Tools и системные утилиты macOS. По умолчанию пакет предназначен для текущего Mac. Указанная в Info.plist нижняя граница 11.2 отражает доступность системных API. Запуск на этой версии macOS не проверен.

[GitHub Actions](../../.github/workflows/build.yml) использует два отдельных задания macOS на Intel, чтобы сборка для Apple Silicon не зависела от очереди ARM-раннеров. Чтобы получить ZIP для Apple Silicon на Mac с SDK обеих архитектур, выполните

```sh
rustup target add aarch64-apple-darwin
CARGO_BUILD_TARGET=aarch64-apple-darwin bash tools/ci/package.sh artifacts/macos-arm64
```

Для Intel используйте цель `x86_64-apple-darwin` и другой каталог. При кросс-сборке проверяются подпись, архитектура всех трёх программ и версии пакетов. Запуск команд из архива проверяйте на Mac с соответствующим процессором.

Путь к новому каталогу можно передать первым аргументом, например `sh packaging/macos/build.sh artifacts/macos-2`. Относительные пути отсчитываются от корня проекта. Скрипт отказывается писать в существующий каталог. Он собирает release по Cargo.lock, проверяет размеры RustOffice Ink и копирует исходный RustOffice.icns, подписывает утилиты и пакет локальной подписью ad hoc, затем проверяет их и переносит в новый каталог. Для офлайн-сборки с уже загруженными зависимостями задайте `CARGO_NET_OFFLINE=true`. Публикация, подпись Developer ID и нотариальное заверение не выполняются.

При ошибке подготовки значка или подписи скрипт убирает свой временный каталог. Команда `sh packaging/macos/test-build.sh` воспроизводит отказ `iconutil` в отдельной временной папке и проверяет, что после сбоя в ней нет ни пакета, ни остатков сборки. Во время проверки выполняется обычная сборка программ. Принудительное завершение с SIGKILL не позволяет выполнить очистку.

Переносить можно один пакет. Утилиты находятся внутри в `Contents/MacOS/rustoffice` и `Contents/MacOS/rustoffice-mcp`. Ссылки из соседнего каталога `bin` сохранят работоспособность при переносе общего каталога целиком. Подключение сервера описано в [руководстве для агентов](../../skills/README.ru.md).

## Значок в Dock

При запуске из пакета `.app` macOS выбирает размер из `RustOffice.icns`. [Настройки окна](../../apps/desktop/src/icon.rs) оставляют системный значок без изменений. Для запуска исполняемого файла из Cargo вне пакета используется `Dock.png`. Сборка проверяет ссылку в `Info.plist` и совпадение PNG с размером 256 × 256 из ICNS.

Для проверки закрепите пакет в Dock и сравните значок до запуска, после появления окна и после выхода. Для отдельной проверки подмены значка запустите исполняемый файл из пакета под LLDB с точкой останова на `-[NSApplication setApplicationIconImage:]`. При открытии стартового окна RustOffice не должен вызывать этот метод.

## Открытие из Finder

Выберите файл в Finder и укажите RustOffice в меню «Открыть в программе». Пакет объявляет [типы документов](https://developer.apple.com/documentation/bundleresources/information-property-list/cfbundledocumenttypes) с приоритетом `Alternate`. Сборка не назначает RustOffice программой по умолчанию. Список и порядок программ определяет macOS.

- Для редактирования: DOCX, XLSX, PPTX, их шаблоны и варианты с макросами, PPSX, PPSM, Markdown, TXT, `.tex` и PDF. При открытии макросы не запускаются.
- Для импорта в новый документ: DOC, DOT, XLS, XLT, XLSB, PPT, POT, PPS, документы и шаблоны OpenDocument (ODT, OTT, ODS, OTS, ODP, OTP), RTF, CSV и TSV. Исходный файл при импорте не меняется.

Чтобы изменить приложение по умолчанию для одного формата, выделите файл в Finder, нажмите ⌘I, выберите RustOffice в разделе открытия файла и примените выбор ко всем документам этого типа.

Если в системе несколько сборок, передайте путь к нужной: `open -a "artifacts/macos/RustOffice.app" "/путь/к/файлу.docx"`. Для `.ltx` используйте диалог открытия в приложении или эту же команду. До проверки сохранности сложного документа работайте с копией.

### Значки документов

В [Info.plist](Info.plist) каждому из 13 форматов DOCX, DOC, ODT, RTF, TXT, XLSX, XLS, ODS, CSV, PPTX, PPT, ODP и PDF соответствует собственный `CFBundleTypeIconFile`. Сборка проверяет размеры и устанавливает [значки](DocumentIcons) и [лицензию шрифта](DocumentIcons/SPACE-GROTESK-LICENSE.txt) в `Contents/Resources`. Шаблоны и варианты с макросами сохраняют отдельные типы без подписи чужого расширения.

Значки собраны командой `iconutil -c icns` из PNG набора RustOffice File Icons. Для каждого формата в каталоге `.iconset` нужны файлы `icon_NxN.png` и `icon_NxN@2x.png` при N = 16, 32, 128, 256 и 512. Для @2x используйте исходный PNG удвоенного размера. При обновлении проверяйте и список Finder с размером 16, и крупные значки. На macOS 27.3 готовые ICNS из архива давали искажённые изображения в списке. Если в Finder включён показ миниатюр, вместо значка может отображаться содержимое документа.

## Локальный OCR

Сборка без языковых данных использует установленный Tesseract и его словари. Без самой программы работают просмотр PDF и обычное редактирование. Программа ищет Tesseract в том числе в `/opt/homebrew/bin` и `/usr/local/bin`. Для другого пути есть `RUSTOFFICE_TESSERACT`.

Для резервного набора `rus+eng` подготовьте отдельный каталог. Нужны четыре файла.

- [eng.traineddata](https://github.com/tesseract-ocr/tessdata_fast/blob/main/eng.traineddata) и [rus.traineddata](https://github.com/tesseract-ocr/tessdata_fast/blob/main/rus.traineddata) из tessdata_fast.
- [LICENSE](https://github.com/tesseract-ocr/tessdata_fast/blob/main/LICENSE) с условиями Apache 2.0.
- [configs/tsv](https://github.com/tesseract-ocr/tesseract/blob/5.5.5/tessdata/configs/tsv) из Tesseract 5.5.5.

```sh
RUSTOFFICE_OCR_DATA="/путь/к/tessdata" sh packaging/macos/build.sh artifacts/macos-ocr
```

Скрипт не загружает словари. Он сверяет [контрольные суммы](tessdata.sha256) до и после копирования. В пакет попадают только данные и лицензия. Сам Tesseract запускается отдельным процессом только для проверки возможностей и распознавания. Не подменяйте файлы внутри подписанного пакета.

Если система знает все запрошенные языки, используются они. Если для русского или пары `rus+eng` нет данных, используется полный комплект из приложения. Для одного вызова все языки должны быть в одном каталоге. При явном `TESSDATA_PREFIX` действует указанный каталог, без автоматического выбора. Настройки других программ не изменяются.
