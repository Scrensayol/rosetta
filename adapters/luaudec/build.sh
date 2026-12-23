#!/bin/sh
# Builds luauDec at a pinned commit, with luaudec.cpp in front of it, as adapters/luaudec/luaudec.
# Needs git, cmake and a C++ compiler. It changes most days: LUAUDEC_COMMIT picks another commit.
set -eu
cd "$(dirname "$0")"
commit=${LUAUDEC_COMMIT:-a903bb4}
[ -d src ] || git clone --quiet https://github.com/cl1ents/luauDec src
git -C src cat-file -e "$commit^{commit}" 2>/dev/null || git -C src fetch --quiet origin
git -C src checkout --quiet "$commit"
git -C src submodule update --init --recursive --quiet
cmake -S src -B build -DCMAKE_BUILD_TYPE=Release -DLUAUDEC_BUILD_CLI=OFF -DBUILD_TESTING=OFF >/dev/null
cmake --build build --target luaudec -j "$(nproc)" >/dev/null
${CXX:-c++} -std=c++17 -O2 -Isrc/include luaudec.cpp build/libluaudec.a -o luaudec
echo "adapters/luaudec/luaudec: luauDec $commit"
