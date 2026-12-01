#!/bin/sh
# Builds the gallery with its Xcode project, installs it on the booted iOS simulator and starts
# it:
#   scripts/ios-sim.sh
#   CPUI_TRACE=1 scripts/ios-sim.sh   # with the frame and event log in the terminal
# Needs Xcode, XcodeGen and `rustup target add aarch64-apple-ios-sim`; docs/distribution.md
# lists them. Boot a simulator first: `xcrun simctl boot "iPhone 17"`.
set -eu
cd "$(dirname "$0")/../tools/mobile-gallery/ios"
id=dev.cpui.gallery

xcodegen generate --quiet
# The simulator of this Mac only, so that one Rust target is enough.
xcodebuild -quiet -project CpuiGallery.xcodeproj -scheme CpuiGallery -configuration Release \
    -sdk iphonesimulator -destination 'generic/platform=iOS Simulator' -derivedDataPath build \
    ARCHS="$(uname -m)" ONLY_ACTIVE_ARCH=NO build
xcrun simctl install booted build/Build/Products/Release-iphonesimulator/CpuiGallery.app
if [ -n "${CPUI_TRACE:-}" ]; then
    SIMCTL_CHILD_CPUI_TRACE=1 xcrun simctl launch --console-pty --terminate-running-process booted $id
else
    xcrun simctl launch --terminate-running-process booted $id
fi
