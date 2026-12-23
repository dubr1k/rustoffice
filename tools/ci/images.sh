#!/bin/sh
# Собирает образы Docker для заданий CI на машине раннера. Повторный запуск
# пересобирает только изменившиеся слои.
set -eu
here=$(CDPATH='' cd "$(dirname "$0")" && pwd)
root=$here/../..
docker build -t rustoffice-ci-linux:1.100.1 -f "$here/linux.Dockerfile" "$here"
docker build -t rustoffice-ci-wine:11 -f "$here/wine.Dockerfile" "$here"
docker build -t rustoffice-windows-build:1.100.1-xwin0.25.0 "$root/packaging/windows"
