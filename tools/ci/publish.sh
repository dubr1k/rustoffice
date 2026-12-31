#!/usr/bin/env bash
# Выпускаем только заранее подготовленный и подписанный комплект.
set -euo pipefail
for id in "$DRAFT" "$BUILD" "$SETUP"; do [[ $id =~ ^[0-9]+$ ]]; done
[[ $METADATA =~ ^[0-9a-f]{64}$ ]]
repo="repos/$GITHUB_REPOSITORY"
release="$repo/releases/$DRAFT"
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
# Заголовок SubjectPublicKeyInfo для открытого ключа P-256 в формате SEC1.
{ printf '3059301306072a8648ce3d020106082a8648ce3d030107034200' | xxd -r -p
  cat apps/desktop/src/updates/public.sec1
} | openssl pkey -pubin -inform DER -out "$work/key.pem"
cd "$work"
gh api "$release" > draft.json
tag=$(jq -er 'select(.draft and (.prerelease | not) and .name == .tag_name) | .tag_name' draft.json)
[[ $tag =~ ^v[0-9]+\.[0-9]+\.[0-9]+$ ]]
version=${tag#v}
sha=$(jq -er .target_commitish draft.json)
[[ $sha =~ ^[0-9a-f]{40}$ ]]
check_tag() {
  test "$(gh api "$repo/git/ref/tags/$tag" --jq .object.sha)" = "$sha"
}
check_tag

artifacts() {
  local id=$1 workflow=$2 count=$3
  gh api "$repo/actions/runs/$id" | jq -e --arg repo "$GITHUB_REPOSITORY" \
    --arg path ".github/workflows/$workflow.yml" --arg sha "$sha" '
    .head_repository.full_name == $repo and .head_branch == "main" and
    .path == $path and .conclusion == "success" and
    (if $path == ".github/workflows/build.yml" then .head_sha == $sha
     else (.event == "workflow_run" or .event == "workflow_dispatch") end)
  ' >/dev/null
  gh api "$repo/actions/runs/$id/artifacts" | jq -er --argjson count "$count" '
    select(.total_count == $count and (.artifacts | length) == $count) |
    .artifacts[] | select(.expired == false) | [.name, .digest] | @tsv'
}
artifacts "$BUILD" build 4 > artifacts.tsv
artifacts "$SETUP" windows-setup 1 >> artifacts.tsv
packages=("RustOffice-$version-macos-arm64.zip" "RustOffice-$version-macos-x86_64.zip"
          "RustOffice-$version-windows-x64.zip" "rustoffice-$version-linux-x86_64.tar.gz"
          "RustOffice-$version-windows-x64-Setup.exe")
assets=("${packages[@]}" SHA256SUMS SHA256SUMS.sig THIRD-PARTY-NOTICES.txt)
test "$(jq '.assets | length' draft.json)" = "${#assets[@]}"
mkdir clean
for name in "${assets[@]}"; do
  id=$(jq -er --arg n "$name" '.assets[] | select(.name == $n and .state == "uploaded") | .id' draft.json)
  [[ $id =~ ^[0-9]+$ ]]
  gh api -H 'Accept: application/octet-stream' "$repo/releases/assets/$id" > "clean/$name"
  digest="sha256:$(sha256sum "clean/$name" | cut -d' ' -f1)"
  jq -e --arg n "$name" --arg d "$digest" 'any(.assets[]; .name == $n and .digest == $d)' draft.json >/dev/null
done
test "$( { jq -j .body draft.json; cat clean/THIRD-PARTY-NOTICES.txt; } | sha256sum | cut -d' ' -f1)" = "$METADATA"
verify() {
  openssl dgst -sha256 -verify ../key.pem -signature SHA256SUMS.sig SHA256SUMS
}
(
  cd clean
  verify
  sha256sum "${packages[@]}" > ../expected
  cmp ../expected SHA256SUMS
  sha256sum -c SHA256SUMS
  for name in "${packages[@]}"; do
    printf '%s\tsha256:%s\n' "$name" "$(sha256sum "$name" | cut -d' ' -f1)"
  done | sort > ../actual.tsv
)
sort artifacts.tsv | cmp - actual.tsv
gh run view "$SETUP" --repo "$GITHUB_REPOSITORY" --log > setup.log
grep -Fq "RUN_ID: $BUILD" setup.log
grep -Fq "Source $sha / sha256:$(cut -d' ' -f1 expected | sed -n '3p')" setup.log
grep -Fq "$(tail -1 expected | cut -d' ' -f1)" setup.log

# Повторно проверяем идентичность черновика непосредственно перед публикацией.
snapshot() {
  jq -Sc '[.draft,.prerelease,.tag_name,.name,.target_commitish,.body,
           (.assets | map([.id,.name,.digest,.state]) | sort)]'
}
snapshot < draft.json > before
gh api "$release" | snapshot | cmp before -
check_tag
gh api -X PATCH "$release" -f tag_name="$tag" -f name="$tag" -F draft=false \
  -F prerelease=false -f make_latest=true | jq -e --arg tag "$tag" '
  select(.draft == false and .tag_name == $tag and .name == $tag) | .html_url'
mkdir public
cd public
check_public() {
  curl -fsSL "https://api.github.com/$repo/releases/latest" | jq -e --arg t "$tag" '.tag_name == $t' >/dev/null || return 1
  for f in SHA256SUMS SHA256SUMS.sig; do
    curl -fsSL "https://github.com/$GITHUB_REPOSITORY/releases/download/$tag/$f" -o "$f" || return 1
    cmp "../clean/$f" "$f" || return 1
  done
  verify
}
for attempt in {1..15}; do
  if check_public; then exit 0; fi
  sleep 10
done
echo "::error::Release published, public update check failed"
exit 1
