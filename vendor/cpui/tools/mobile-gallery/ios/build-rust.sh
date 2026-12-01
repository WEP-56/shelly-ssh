#!/bin/sh
# Builds the Rust library for the platform and architectures Xcode is building, as a build
# phase of the app target. Leaves one static library where the linker looks for it.
set -eu

package=cpui-mobile-gallery
library=libcpui_gallery.a

# Xcode starts with a bare PATH.
PATH=$PATH:${CARGO_HOME:-$HOME/.cargo}/bin
workspace=$SRCROOT/../../..

case $CONFIGURATION in
    Debug) profile=debug; flag= ;;
    *) profile=release; flag=--release ;;
esac

# Cargo also compiles build scripts for this Mac: the iOS SDK must not leak into those.
unset SDKROOT

built=
for arch in $ARCHS; do
    case $PLATFORM_NAME-$arch in
        iphoneos-arm64) target=aarch64-apple-ios ;;
        iphonesimulator-arm64) target=aarch64-apple-ios-sim ;;
        iphonesimulator-x86_64) target=x86_64-apple-ios ;;
        *) echo "error: no Rust target for $PLATFORM_NAME on $arch" >&2; exit 1 ;;
    esac
    cargo build --manifest-path "$workspace/Cargo.toml" --package $package --lib \
        --target $target $flag
    built="$built $workspace/target/$target/$profile/$library"
done

mkdir -p "$RUST_LIBRARY_DIR"
# One file for every architecture built.
# shellcheck disable=SC2086
lipo -create $built -output "$RUST_LIBRARY_DIR/$library"
