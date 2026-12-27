#!/bin/sh
# Builds the Rust core as build/lib/libsaturn.a (and macsaturn-cli).
#   scripts/build-core.sh              this Mac's architecture
#   PROFILE=quick scripts/build-core.sh  the same, in seconds, and a little slower to run
#   UNIVERSAL=1 scripts/build-core.sh  Apple silicon and Intel
set -e
cd "$(dirname "$0")/.."
export MACOSX_DEPLOYMENT_TARGET=26.0
mkdir -p build/lib build/bin
if [ -n "$UNIVERSAL" ]; then
    for t in aarch64-apple-darwin x86_64-apple-darwin; do cargo build --release --target $t -p saturn-ffi -p macsaturn-cli; done
    lipo -create target/aarch64-apple-darwin/release/libsaturn.a target/x86_64-apple-darwin/release/libsaturn.a -output build/lib/libsaturn.new
    lipo -create target/aarch64-apple-darwin/release/macsaturn-cli target/x86_64-apple-darwin/release/macsaturn-cli -output build/bin/macsaturn-cli
else
    PROFILE=${PROFILE:-release}
    cargo build --profile "$PROFILE" -p saturn-ffi -p macsaturn-cli
    cp "target/$PROFILE/libsaturn.a" build/lib/libsaturn.new
    cp "target/$PROFILE/macsaturn-cli" build/bin/
fi
# SwiftPM doesn't notice when a library it links changes, so make it link again.
if cmp -s build/lib/libsaturn.new build/lib/libsaturn.a; then
    rm build/lib/libsaturn.new
else
    mv build/lib/libsaturn.new build/lib/libsaturn.a
    rm -f .build/out/Products/*/MacSaturn .build/out/Products/*/macsaturn-mcp
    rm -rf .build/out/Products/*/*.xctest
fi
