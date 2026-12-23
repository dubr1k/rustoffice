# Локальная сборка RustOffice для macOS

В корне проекта выполните

```sh
sh packaging/macos/build.sh
open "artifacts/macos/RustOffice.app"
artifacts/macos/bin/rustoffice capabilities --json
```

Нужны Rust 1.95 или новее, Command Line Tools и системные утилиты macOS. Проверили сборку на Apple Silicon с macOS 27.3. Пакет предназначен для текущего Mac. Указанная в Info.plist нижняя граница 11.2 отражает доступность системных API. Более ранние версии системы и Intel отдельно не проверяли.

Путь к новому каталогу можно передать первым аргументом, например `sh packaging/macos/build.sh artifacts/macos-2`. Относительные пути отсчитываются от корня проекта. Скрипт отказывается писать в существующий каталог. Он собирает release по Cargo.lock, проверяет размеры RustOffice Ink и копирует исходный RustOffice.icns, подписывает утилиты и пакет локальной подписью ad hoc, затем проверяет их и переносит в новый каталог. Для офлайн-сборки с уже загруженными зависимостями задайте `CARGO_NET_OFFLINE=true`. Публикация, подпись Developer ID и нотариальное заверение не выполняются.

При ошибке подготовки значка или подписи скрипт убирает свой временный каталог. Команда `sh packaging/macos/test-build.sh` воспроизводит отказ `iconutil` в отдельной временной папке и проверяет, что после сбоя в ней нет ни пакета, ни остатков сборки. Во время проверки выполняется обычная сборка программ. Принудительное завершение с SIGKILL не позволяет выполнить очистку.

Переносить можно один пакет. Утилиты находятся внутри в `Contents/MacOS/rustoffice` и `Contents/MacOS/rustoffice-mcp`. Ссылки из соседнего каталога `bin` сохранят работоспособность при переносе общего каталога целиком. Подключение сервера описано в [руководстве для агентов](../../skills/README.ru.md).

## Открытие из Finder

Выберите файл в Finder и укажите RustOffice в меню «Открыть в программе». Пакет объявляет [типы документов](https://developer.apple.com/documentation/bundleresources/information-property-list/cfbundledocumenttypes) с приоритетом `Alternate`. Сборка не назначает RustOffice программой по умолчанию. Список и порядок программ определяет macOS.

- Для редактирования: DOCX, XLSX, PPTX, их шаблоны и варианты с макросами, PPSX, PPSM, Markdown, `.tex` и PDF. При открытии макросы не запускаются.
- Для импорта в новый документ: DOC, DOT, XLS, XLT, XLSB, PPT, POT, PPS, документы и шаблоны OpenDocument (ODT, OTT, ODS, OTS, ODP, OTP), RTF, CSV и TSV. Исходный файл при импорте не меняется.

Если в системе несколько сборок, передайте путь к нужной: `open -a "artifacts/macos/RustOffice.app" "/путь/к/файлу.docx"`. Для `.ltx` используйте диалог открытия в приложении или эту же команду. До проверки сохранности сложного документа работайте с копией.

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
