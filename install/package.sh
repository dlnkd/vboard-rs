#!/bin/bash
# Build a release tarball (x86_64) into dist/: the binary, word list, install
# files, README and LICENSE, plus a .sha256. Build paths are remapped so the
# binary doesn't carry the builder's home directory in its panic locations.
set -euo pipefail
here="$(cd "$(dirname "$0")/.." && pwd)"
cd "$here"

version="$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)"
name="vboard-rs-$version-x86_64-linux"

RUSTFLAGS="--remap-path-prefix=$HOME/.cargo=/cargo --remap-path-prefix=$here=/vboard-rs ${RUSTFLAGS:-}" \
    CARGO_TARGET_DIR="$here/target/dist" cargo build --release --locked
bin="$here/target/dist/release/vboard-rs"
if strings "$bin" | grep -qF "$HOME"; then
    echo "package: the binary still contains $HOME" >&2
    exit 1
fi

stage="$(mktemp -d)"
trap 'rm -rf "$stage"' EXIT
mkdir -p "$stage/$name/data" "$stage/$name/install" dist
cp "$bin" README.md LICENSE "$stage/$name/"
cp data/words.txt data/next.txt "$stage/$name/data/"
cp install/install.sh install/70-vboard-rs-uinput.rules "$stage/$name/install/"
tar czf "dist/$name.tar.gz" -C "$stage" "$name"
(cd dist && sha256sum "$name.tar.gz" > "$name.tar.gz.sha256")
echo "dist/$name.tar.gz"
