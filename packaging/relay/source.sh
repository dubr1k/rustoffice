#!/bin/sh
# Архив для сборки на VPS. Нужен локальный кэш Cargo этой версии проекта.
set -eu
cd "$(dirname "$0")/../.."
out=${1:-artifacts/relay}
mkdir -p "$out"
out=$(cd "$out" && pwd)
tmp=$(mktemp -d)
trap 'rm -r "$tmp"' EXIT
id=$(cargo pkgid --locked --offline -p rustoffice-relay)
name=rustoffice-relay-${id##*@}
root=$tmp/$name
mkdir -p "$root/apps/relay" "$root/crates/services/relay" "$root/packaging/relay"

# Берём только исходники сервера, без местных конфигураций и профилей.
cp LICENSE NOTICE Cargo.lock "$root/"
for dir in apps/relay crates/services/relay; do
    cp "$dir/Cargo.toml" "$root/$dir/"
    for sub in src src/server src/tui tests; do
        [ -d "$dir/$sub" ] || continue
        mkdir -p "$root/$dir/$sub"
        cp "$dir/$sub/"*.rs "$root/$dir/$sub/"
    done
done
cp packaging/relay/README.md packaging/relay/README.en.md "$root/"
cp packaging/relay/README.md packaging/relay/README.en.md packaging/relay/rustoffice-relay.service packaging/relay/install.sh "$root/packaging/relay/"
awk '
/^members = / { print "members = [\"apps/relay\", \"crates/services/relay\"]"; skip=1; next }
skip && /^\]/ { skip=0; next }
/^\[workspace.dependencies\]/ { deps=1; print; next }
/^\[/ { deps=0 }
!skip && (!deps || /^(ro-relay|snow|getrandom|ratatui) = /) { print }
' Cargo.toml > "$root/Cargo.toml"

# Cargo убирает из копии lock-файла редакторы и их зависимости.
cd "$root"
cargo tree --offline --target all --prefix none --format '{p} | {l} | {r}' > "$tmp/deps"
cargo tree --offline --locked -p rustoffice-relay > /dev/null
{
    echo 'RustOffice Relay — dependencies fetched by Cargo when building from source.'
    echo 'Package | License | Upstream repository'
    sed -e '/^rustoffice-relay /d' -e '/^ro-relay /d' -e 's/ (\*)$//' "$tmp/deps" | LC_ALL=C sort -u
} > THIRD-PARTY-NOTICES.txt
cd "$tmp"
COPYFILE_DISABLE=1 tar --no-xattrs -czf "$out/$name-source.tar.gz" "$name"
echo "$out/$name-source.tar.gz"
