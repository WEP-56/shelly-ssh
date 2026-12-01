//! Runs the gallery on Android and iOS. The projects beside this crate package it: `android/`
//! with Gradle, `ios/` with Xcode. Empty on other platforms.
#![cfg(any(target_os = "android", target_os = "ios"))]

#[path = "../../../crates/cpui/examples/common/gallery.rs"]
mod gallery;

use cpui::Options;

fn options() -> Options {
    Options::new("CPUI Gallery")
}

/// Called by the system once the activity exists.
#[cfg(target_os = "android")]
#[allow(unsafe_code)] // The entry point is exported by name.
#[unsafe(no_mangle)]
fn android_main(android: cpui::AndroidApp) {
    if let Err(error) = cpui::run(android, options(), gallery::Gallery::new()) {
        eprintln!("cpui: {error}");
    }
}

/// Called by `main` in `ios/main.m`; returns only if the app cannot start.
#[cfg(target_os = "ios")]
#[allow(unsafe_code)] // The entry point is exported by name.
#[unsafe(no_mangle)]
extern "C" fn cpui_gallery_main() {
    if let Err(error) = cpui::run(options(), gallery::Gallery::new()) {
        eprintln!("cpui: {error}");
    }
}
