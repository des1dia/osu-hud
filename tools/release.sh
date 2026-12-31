#!/bin/sh
# Makes dist/osu-HUD.zip for a GitHub release: tools/release.sh <sign.key>
set -e
key=$(realpath "${1:?usage: tools/release.sh <sign.key>}")
cd "$(dirname "$0")/.."
version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
grep -Eq '^[A-Za-z0-9_.-]+/[A-Za-z0-9_.-]+$' src/repo.txt || { echo "Write owner/name of the repository to src/repo.txt. Without it this version will never find updates."; exit 1; }

./xb.sh
rm -rf dist
mkdir dist
cp -r package dist/osu-HUD
cp target/x86_64-pc-windows-gnu/release/osu-hud.exe dist/osu-HUD/
printf '%s\r\n' "$version" > dist/osu-HUD/version.txt
python3 tools/licenses.py > dist/osu-HUD/overlay/THIRD-PARTY.txt
cargo run --quiet --example sign dist/osu-HUD "$key"
(cd dist && zip -qr osu-HUD.zip osu-HUD)
HUD_ZIP="$PWD/dist/osu-HUD.zip" cargo test --quiet release_is_signed
echo
echo "dist/osu-HUD.zip is ready. On GitHub make a release with the tag v$version and attach this file."
echo "The name must stay osu-HUD.zip: the launcher looks for it."
