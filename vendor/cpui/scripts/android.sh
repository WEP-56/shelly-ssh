#!/bin/sh
# Builds the gallery with its Gradle project, installs it on a running emulator or device and
# starts it:
#   scripts/android.sh
#   scripts/android.sh --log   # then show the app's log
# Needs the Android SDK and NDK, JDK 17, cargo-ndk and `rustup target add aarch64-linux-android`;
# docs/distribution.md lists them. ANDROID_HOME and JAVA_HOME are read if set.
set -eu
cd "$(dirname "$0")/../tools/mobile-gallery/android"

case $(uname) in
    Darwin) sdk=$HOME/Library/Android/sdk ;;
    *) sdk=$HOME/Android/Sdk ;;
esac
export ANDROID_HOME=${ANDROID_HOME:-$sdk}
adb=$ANDROID_HOME/platform-tools/adb
id=dev.cpui.gallery

./gradlew installDebug
"$adb" shell am start -n $id/dev.cpui.CpuiActivity
if [ "${1:-}" = --log ]; then
    sleep 1
    "$adb" logcat --pid="$("$adb" shell pidof $id)"
fi
