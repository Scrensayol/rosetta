#!/bin/sh
# Builds a compile-only Luau binary for each release the compiler matrix uses (see MATRIX in
# src/luau.rs), into compilers/bin/luauc-<luau version>. Needs cargo and a C++ compiler; each
# build fetches that luau0-src release from crates.io.
set -eu
# old releases lean on headers that pulled in <cstdint> before GCC 13 stopped doing it
export CXXFLAGS="${CXXFLAGS:-} -include cstdint"
cd "$(dirname "$0")"
mkdir -p bin
for v in "$@"; do
	luau=${v#*+luau}
	[ -x "bin/luauc-$luau" ] && continue
	dir=$(mktemp -d)
	cp -r luauc/. "$dir/"
	sed -i "s/LUAU_SRC_VERSION/$v/" "$dir/Cargo.toml"
	echo "== luau $luau ($v)"
	cargo build --release --quiet --manifest-path "$dir/Cargo.toml" --target-dir "${CARGO_TARGET_DIR:-target}/luau-$luau"
	cp "${CARGO_TARGET_DIR:-target}/luau-$luau/release/luauc" "bin/luauc-$luau"
	rm -rf "$dir"
done
