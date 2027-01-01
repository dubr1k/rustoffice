#!/usr/bin/env bash
# Порядок для выпусков от 0.1.3. Сверяем семь файлов с GitHub и сборкой.
set -euo pipefail
for id in "$DRAFT" "$BUILD" "$SETUP"; do [[ $id =~ ^[0-9]+$ ]]; done
[[ $METADATA =~ ^[0-9a-f]{64}$ ]]
repo="repos/$GITHUB_REPOSITORY"
release="$repo/releases/$DRAFT"
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
cd "$work"
gh api "$release" > draft.json
tag=$(jq -er 'select(.draft and (.prerelease | not) and .name == .tag_name) | .tag_name' draft.json)
[[ $tag =~ ^v(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)$ ]]
version=${tag#v}
jq -en --arg version "$version" '
  ($version | split(".") | map(tonumber)) as $v |
  $v >= [0,1,3] and all($v[]; . <= 4294967295)' >/dev/null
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
assets=("${packages[@]}" SHA256SUMS THIRD-PARTY-NOTICES.txt)
test "$(jq '.assets | length' draft.json)" = "${#assets[@]}"
mkdir clean
for name in "${assets[@]}"; do
  id=$(jq -er --arg n "$name" '.assets[] | select(.name == $n and .state == "uploaded") | .id' draft.json)
  [[ $id =~ ^[0-9]+$ ]]
  gh api -H 'Accept: application/octet-stream' "$repo/releases/assets/$id" > "clean/$name"
  digest="sha256:$(sha256sum "clean/$name" | cut -d' ' -f1)"
  size=$(wc -c < "clean/$name" | tr -d '[:space:]')
  jq -e --arg n "$name" --arg d "$digest" --argjson size "$size" '
    $size > 0 and any(.assets[]; .name == $n and .digest == $d and .size == $size)' draft.json >/dev/null
done
test "$( { jq -j .body draft.json; cat clean/THIRD-PARTY-NOTICES.txt; } | sha256sum | cut -d' ' -f1)" = "$METADATA"
(
  cd clean
  sha256sum "${packages[@]}" > ../expected
  cmp ../expected SHA256SUMS
  sha256sum -c SHA256SUMS
  for name in "${packages[@]}"; do
    printf '%s\tsha256:%s\n' "$name" "$(sha256sum "$name" | cut -d' ' -f1)"
  done | sort > ../actual.tsv
)
sort artifacts.tsv | cmp - actual.tsv
gh run view "$SETUP" --repo "$GITHUB_REPOSITORY" --log > setup.log
grep -Eq "RUN_ID: $BUILD[[:space:]]*$" setup.log
grep -Fq "Source $sha / sha256:$(cut -d' ' -f1 expected | sed -n '3p')" setup.log
grep -Fq "DIGEST: $(tail -1 expected | cut -d' ' -f1)" setup.log

# Повторно проверяем идентичность черновика непосредственно перед публикацией.
snapshot() {
  jq -Sc '[.draft,.prerelease,.tag_name,.name,.target_commitish,.body,
           (.assets | map([.id,.name,.digest,.size,.state]) | sort)]'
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
  curl -fsS --proto '=https' "https://api.github.com/$repo/releases/latest" -o latest.json || return 1
  jq -e --slurpfile before ../draft.json '
    def assets: .assets | map([.id,.name,.digest,.size,.state]) | sort;
    .draft == false and .prerelease == false and .id == $before[0].id and
    .tag_name == $before[0].tag_name and .name == .tag_name and
    assets == ($before[0] | assets)' latest.json >/dev/null || return 1
  curl -fsSL --proto '=https' --proto-redir '=https' \
    "https://github.com/$GITHUB_REPOSITORY/releases/download/$tag/SHA256SUMS" -o SHA256SUMS || return 1
  cmp ../clean/SHA256SUMS SHA256SUMS
}
for attempt in {1..15}; do
  if check_public; then exit 0; fi
  sleep 10
done
echo "::error::Release published, public update check failed"
exit 1
