#!/bin/bash
# 构建 FoldCap.app（ad-hoc 签名）并打包为 dmg，产物在 dist/。
set -euo pipefail
cd "$(dirname "$0")/.."

version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
arch=$(uname -m)
build=$(git rev-list --count HEAD)
app=dist/FoldCap.app
dmg="dist/FoldCap-${version}-macos-${arch}.dmg"
staging=$(mktemp -d)
trap 'rm -rf "$staging"' EXIT

export MACOSX_DEPLOYMENT_TARGET=12.3
export RUSTFLAGS="--remap-path-prefix=$HOME=/builder --remap-path-prefix=$PWD=/foldcap"
cargo build --release --locked --bin foldcap

rm -rf "$app" "$dmg"
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"
cp target/release/foldcap "$app/Contents/MacOS/foldcap"
cp assets/icons/AppIcon.icns LICENSE "$app/Contents/Resources/"
scripts/third-party-notices.py "$(rustc -vV | sed -n 's/^host: //p')" \
  >"$app/Contents/Resources/THIRD_PARTY_NOTICES.txt"
# CFBundleShortVersionString 只接受数字版本号，预发布后缀留在文件名里
sed -e "s/@VERSION@/${version%%-*}/" -e "s/@BUILD@/${build}/" \
  packaging/macos/Info.plist >"$app/Contents/Info.plist"
plutil -lint -s "$app/Contents/Info.plist"

# 没有 Developer ID 证书，使用 ad-hoc 签名；不启用 hardened runtime
xattr -cr "$app"
codesign --force --sign - --identifier com.foldpoint.foldcap "$app"
codesign --verify --deep --strict "$app"
signature=$(codesign --display --verbose=4 "$app" 2>&1)
grep -Fxq 'Signature=adhoc' <<<"$signature"
grep -Fxq 'Identifier=com.foldpoint.foldcap' <<<"$signature"

cp -R "$app" "$staging/"
cp packaging/macos/首次打开说明.txt "$staging/"
ln -s /Applications "$staging/Applications"
hdiutil create -quiet -volname FoldCap -srcfolder "$staging" -fs HFS+ -format UDZO "$dmg"
hdiutil verify -quiet "$dmg"
(cd dist && shasum -a 256 "$(basename "$dmg")" >"$(basename "$dmg").sha256")
echo "$dmg"
