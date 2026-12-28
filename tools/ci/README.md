# Сборки RustOffice by dubr1k

## GitHub Actions

[Build RustOffice](https://github.com/dubr1k/rustoffice/actions/workflows/build.yml) выпускает временные архивы для установки и проверки. [Инструкция для пользователя](../../docs/install.ru.md) доступна также [на английском](../../docs/install.md). Права токена ограничены чтением содержимого репозитория. Сценарий не создаёт тегов, GitHub Releases или ключей подписи.

### Запуск

Изменения в `main`, затрагивающие исходники приложения и библиотек, Cargo, упаковку или сам сценарий, запускают сборку. Точный список путей находится в [build.yml](../../.github/workflows/build.yml). Для повторной сборки текущего кода выберите **Actions → Build RustOffice → Run workflow → main**. При наличии GitHub CLI и права записи можно выполнить из корня проекта

```sh
gh workflow run build.yml --ref main
gh run list --workflow build.yml --branch main --limit 5
```

Для наблюдения используйте `gh run watch НОМЕР_ЗАПУСКА --exit-status`, подставив числовой ID из списка. Новый запуск для той же ветки отменяет незавершённый. Ошибка одной платформы не останавливает остальные. Для повтора неудачных заданий в том же запуске выберите **Re-run jobs → Re-run failed jobs**.

Для повторной упаковки Windows и Linux включите **Windows и Linux из тега текущей версии с упаковкой из main** или выполните `gh workflow run build.yml --ref main -f repackage=true`. В отдельном каталоге Actions берёт код и `Cargo.lock` из тега `v<версия Cargo.toml>`, проверив, что тег указывает на предка `main`. Из текущего коммита берутся `packaging`, `tools/ci`, сценарий встраивания значка `apps/desktop/build.rs`, LICENSE и NOTICE. В сводке видны оба коммита. Этот режим и обычная сборка не отменяют друг друга.

### Что проверяется

Используются [стандартные машины GitHub](https://docs.github.com/en/actions/reference/runners/github-hosted-runners), Rust 1.100.1, профиль release и `Cargo.lock`. Версию пакета задаёт `[workspace.package]` в [Cargo.toml](../../Cargo.toml). Сборка CLI и MCP должна сообщить ту же версию, что и пакет приложения. Версия 0.1.1 даёт четыре отдельных архива.

| Машина | Платформа | Дополнительные проверки |
|---|---|---|
| `macos-26-intel` | Apple Silicon, цель `aarch64-apple-darwin` | Подпись ad hoc после распаковки ZIP, архитектура трёх программ, версия приложения и версии пакетов CLI и MCP |
| `macos-26-intel` | Mac x86-64 | Подпись, архитектура, версия приложения и запуск CLI и MCP |
| `windows-2025` | Windows x64, MSVC | Таблица импорта трёх EXE. В одноразовом профиле проверяются установка, повторная установка, сохранение метки NTFS постороннего файла и удаление |
| `ubuntu-24.04` | Linux x86-64 | [Значки меню GTK и окна X11 в Xvfb](linux-icon.py), набор значков, desktop-файл, динамические библиотеки, установка, повторная установка и удаление с временным HOME |

[Сценарий упаковки](package.sh) распаковывает архив, проверяет наличие трёх программ и побайтно сверяет [LICENSE](../../LICENSE) и [NOTICE](../../NOTICE) с исходными файлами. В Linux проверяются файлы после установки, в Windows дополнительно сверяются их хеши после повторной установки. При совпадении архитектуры запускает CLI и MCP с `--version` и сверяет данные `capabilities --json`. Для Apple Silicon на Intel используется кросс-сборка из-за нехватки свободных машин arm64. Запуск этого архива проверяется на отдельном Mac с чипом Apple. Полный прогон тестов workspace и визуальная проверка окна выполняются отдельно.

В [upload-artifact](https://github.com/actions/upload-artifact) передаётся по одному готовому файлу с `archive: false`. Это сохраняет структуру пакета и права исполнения. После загрузки задание сравнивает SHA-256 исходного архива с суммой, которую вернуло действие. Успешное задание выводит ссылку, SHA-256 и коммит в **Summary**. Срок хранения — 14 дней.

### Установщик Windows

После успешного **Build RustOffice** на `main` запускается [Windows Setup](../../.github/workflows/windows-setup.yml). Для повторной упаковки выберите **Actions → Windows Setup → Run workflow** и укажите номер успешного запуска **Build RustOffice** на `main`. ZIP должен быть доступен в артефактах и соответствовать версии в Cargo.toml.

Сценарий сверяет источник и SHA-256 ZIP. [Мастер](../../packaging/windows/README.md#установщик-exe) собирается на Windows из готовых программ. [Тест](windows-setup/test.ps1) в одноразовом профиле проходит кнопки установки и запуска, проверяет отказ для занятой папки и запущенной программы, ярлык, версии CLI и MCP, повторную установку, сохранность чужих данных и удаление. [Проверка значков](windows-setup/icons.ps1) охватывает мастер, установленный EXE, ярлык, регистрацию и оба размера значка открытого окна. В артефакты попадает проверенный EXE. Сводка содержит ссылку на исходную сборку и контрольные суммы ZIP и EXE. Публикация в Releases выполняется отдельно.

Для упаковки выбран [NSIS 3.13](https://nsis.sourceforge.io/Docs/AppendixF.html) с Modern UI 2 и [сжатием zlib](https://nsis.sourceforge.io/License). Он позволяет использовать существующий сценарий установки без дублирования работы с реестром и без новых библиотек в приложении. Мастер запускается в Windows x64 как 32-разрядная программа, все три программы RustOffice остаются 64-разрядными. Сборка ZIP и встроенные обновления работают независимо от мастера.

### Локальная проверка

Из корня репозитория выполните `bash tools/ci/package.sh` на целевой ОС. Нужны Bash, Python 3 и инструменты сборки для [Mac](../../packaging/macos/README.md), [Linux](../../packaging/linux/README.md) или [Windows](../../packaging/windows/README.md). На Linux установите также `desktop-file-utils` и `shared-mime-info`. Для нативной сборки Windows в Git Bash нужны Rust MSVC x64, Visual Studio Build Tools с компонентами C++ и Windows SDK, LLVM (`llvm-objdump`, `llvm-rc`) и команда `python`. Проверка, меняющая реестр Windows, при обычном локальном запуске пропускается.

Результат попадает в новый каталог `artifacts/package`. Для повтора укажите другое имя, например `bash tools/ci/package.sh artifacts/check-2`. Для проверки самого файла workflow можно использовать `actionlint .github/workflows/build.yml`.

## CI в GitLab

Основной репозиторий проекта находится на GitHub. Для отдельных установок GitLab сохранён [пример конвейера](../../.gitlab-ci.yml). Он требует Docker-раннера с тегом `rustoffice`, локальными образами и кэшем. Отправка изменений на GitHub этот конвейер не запускает.

| Задание | Что делает |
|---|---|
| `linux` | `cargo fmt`, `clippy` и `cargo test --workspace` с Tesseract rus и eng, затем `ro-compat` с LibreOffice на копии эталонов. Отчёт — артефакт `compat.md` |
| `windows-build` | `clippy` для `x86_64-pc-windows-msvc` и сборка всех тестовых программ через cargo-xwin |
| `windows-wine` | Тестовые программы для Windows под Wine. Журналы и `summary.tsv` — артефакт `wine/` |
| `package-linux` | Архив `packaging/linux` |
| `package-windows` | ZIP `packaging/windows` |

Wine ловит ошибки путей, процессов, кодировок и формата файлов до проверки в Windows, но Windows не заменяет. В нём нет потоков NTFS, а dwrite при параллельном освобождении системной коллекции шрифтов падает, поэтому тесты окна под Wine идут по одному. Окончательная проверка — в Windows 11 в Docker-ВМ на той же машине.

### Подготовка машины раннера GitLab

Образы собираются на машине раннера и в реестр не выкладываются:

```sh
sh tools/ci/images.sh
```

Сценарий создаёт `rustoffice-ci-linux:1.100.1`, `rustoffice-ci-wine:11` и `rustoffice-windows-build:1.100.1-xwin0.25.0`. После смены версии Rust или Dockerfile запустите его снова и обновите имена образов в `.gitlab-ci.yml`.

Раннер работает в контейнере `gitlab/gitlab-runner` с исполнителем Docker. Его `config.toml` подключает папку кэша как `/ci-cache` и разрешает образы, которые уже есть на машине: `pull_policy = ["if-not-present"]`. Токен раннера хранится только в этом файле.

Задания работают от root внутри контейнера, поэтому файлы в кэше принадлежат root. Кэш можно удалить целиком между запусками конвейера. Первая сборка после очистки загружает зависимости и SDK Windows заново.
