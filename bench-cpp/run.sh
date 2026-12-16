#!/bin/sh
# Builds and runs the C++ contestants (simdjson, yyjson) against datasets
# dumped by `VEIL_DUMP_DATASETS=<dir> cargo bench --bench compare`.
#
# usage: bench-cpp/run.sh <datasets-dir> <runs>
#
# Sources are downloaded once into bench-cpp/.deps (git-ignored) at pinned
# versions and verified against the SHA-256 sums below before compiling.
set -eu

DATASETS="${1:?usage: run.sh <datasets-dir> <runs>}"
RUNS="${2:-5}"
HERE="$(cd "$(dirname "$0")" && pwd)"
DEPS="$HERE/.deps"

SIMDJSON_VERSION=v5.4.1
YYJSON_VERSION=0.13.0

sha256() {
  if command -v sha256sum >/dev/null 2>&1; then sha256sum "$1" | cut -d' ' -f1
  else shasum -a 256 "$1" | cut -d' ' -f1; fi
}

fetch() { # file url sha256
  if [ ! -f "$DEPS/$1" ] || [ "$(sha256 "$DEPS/$1")" != "$3" ]; then
    curl -fsSL -o "$DEPS/$1" "$2"
  fi
  if [ "$(sha256 "$DEPS/$1")" != "$3" ]; then
    echo "checksum mismatch for $1" >&2
    rm -f "$DEPS/$1"
    exit 1
  fi
}

mkdir -p "$DEPS"
SJ="https://github.com/simdjson/simdjson/releases/download/$SIMDJSON_VERSION"
YY="https://raw.githubusercontent.com/ibireme/yyjson/$YYJSON_VERSION/src"
fetch simdjson.h   "$SJ/simdjson.h"   c2bd73e053456b3095dfa583c599ae223c17a5c980932ba3ab9b2ff8ddf48560
fetch simdjson.cpp "$SJ/simdjson.cpp" f22871a7a0205bceb721620015e616bfad571f110f1b35e4bc1c65d459c55302
fetch yyjson.h     "$YY/yyjson.h"     ef803cda5c06b8962face6dfa39c3284b3bcf3e73f4d7317664690cc779679ca
fetch yyjson.c     "$YY/yyjson.c"     d2d58ef0a3b2267862dc363832c4f3185fd375aea933d5d3419d1a940d6ece2e

BIN="$DEPS/bench-cpp"
if [ ! -x "$BIN" ] || [ "$HERE/main.cpp" -nt "$BIN" ]; then
  cc -O3 -DNDEBUG -c -o "$DEPS/yyjson.o" "$DEPS/yyjson.c" -I"$DEPS"
  c++ -O3 -DNDEBUG -std=c++17 -I"$DEPS" -o "$BIN" "$HERE/main.cpp" "$DEPS/simdjson.cpp" "$DEPS/yyjson.o"
fi

echo "simdjson $SIMDJSON_VERSION, yyjson $YYJSON_VERSION"
exec "$BIN" "$DATASETS" "$RUNS"
