# Contributing to CPUI

English | [简体中文](CONTRIBUTING.zh-CN.md)

Bug reports, fixes, documentation and new widgets are all welcome. For a larger change, such as a new widget or a change to the public API, open an issue first so the design can be agreed before you start.

Everyone taking part is expected to follow the [code of conduct](CODE_OF_CONDUCT.md). Security issues are reported privately, as described in [`SECURITY.md`](SECURITY.md).

## Reporting a bug

Use the bug report template. Include the CPUI version, the platform, and the shortest program or steps that reproduce the problem. A screenshot helps for drawing and layout bugs.

## Setup

- Rust 1.89 or later, as set by `rust-version` in `Cargo.toml`.
- For the iOS simulator: Xcode and `rustup target add aarch64-apple-ios-sim`.

## Checks

Every pull request must pass the checks that CI runs:

```bash
scripts/check.sh
```

The script runs the format check, Clippy with warnings treated as errors, and all tests with all features enabled.

Depending on what you change, also run the following:

| Change | Command |
|---|---|
| Platform code | `cargo clippy -p cpui --all-targets --target aarch64-apple-ios-sim -- -D warnings`<br>`cargo clippy -p cpui --all-targets --target x86_64-pc-windows-msvc -- -D warnings`<br>`cargo clippy -p cpui --lib --target aarch64-linux-android -- -D warnings` |
| Light and dark appearance on Linux | `scripts/portal-test.sh`, which needs `dbus`, `python3-dbus` and `python3-gi` |
| Windows, input or clipboard on Linux | `scripts/x11-test.sh`, which needs Xvfb, openbox, xdotool, xclip and ImageMagick |
| iOS or Android | `scripts/ios-sim.sh` or `scripts/android.sh`; the comment at the top of each script lists its requirements |
| Drawing or layout | `cargo test -p cpui --test snapshots -- --ignored`, then inspect the images in `target/tmp/cpui-snapshots/` |
| Code that runs every frame | `cargo build --release -p cpui --example hello` and `cargo run --release -p cpui-bench` |

The benchmark compares its results with the [performance budgets](../docs/performance.md). Its window measurements open a real window: keep the window in front, do not touch the pointer or keyboard during the run, and rerun any result marked as disturbed or covered.

## Pull requests

- Open pull requests against `dev`, the default branch. `main` holds released versions only.
- Keep each pull request to one change, with tests for new behavior and fixed bugs.
- Record user-visible changes under `[Unreleased]` in `CHANGELOG.md`: one sentence on what users notice, ending with the pull request number, such as `(#18)`. Causes and details belong in the pull request.
- Update the guides when behavior they describe changes.
- Sign the [Contributor License Agreement](CLA.md) once. On your first pull request, a bot asks you to sign it by commenting on the pull request; the "CLA" check passes when every commit author has signed.

## Conventions

### Code

- **Layout.** Published crates live in `crates/` and development tools in `tools/`. Each file covers one topic: one file per widget in `crates/cpui/src/ui/`, and platform code grouped by platform in `platform/`.
- **Tests.** Unit tests sit next to their module in `module/tests.rs`. Behavior tests live in `crates/cpui/tests/` and use the `Driver` in `tests/common` to run an application, click, type and find widgets through the accessibility tree. Helpers specific to one test file go in an `impl Driver<App>` block. Tests that need a clock, animation or a particular frame sequence use their own driver.
- **Dependencies.** Versions are declared once, in `[workspace.dependencies]` in the root `Cargo.toml`. A new dependency needs a reason, because executable size is a budget.
- **Unsafe code** is denied. A platform module that needs it allows it at the top of the module and documents every `unsafe` block with a `// SAFETY:` comment.
- **Comments** are in English and brief. They state what the code cannot: purpose, contract, limits and the reason for anything unobvious. They do not restate the code or record history, measurements or design discussions.

### Documentation

- Every public item has a documentation comment that starts with a one-line summary and ends with an `Examples` section. Functions start with a third-person verb (`Returns`, `Sets`); fields and constants take a noun phrase.
- Interface examples are wrapped in the hidden lines `# cpui::doctest::show(move |ui| {` and `# });`, with state declared in hidden lines. Renderer examples use `# cpui_render::doctest::frame(|frame| {`. All examples run offscreen under `cargo test --doc`.
- The guides are written in English in `docs/`, with Chinese versions in `docs/zh-CN/`, and are published at [cpui.io](https://cpui.io). Update both languages together. Their Rust code runs as tests.
- `CHANGELOG.md` is in English.
- Lines of code and comments are at most 100 columns.

### API

- **Naming.** Follow the names of existing widgets and options, and prefer names that interface developers already know, in snake case. See the [design document](../docs/design.md).
- **Compatibility.** Check each change against the [versioning policy](../docs/versioning.md). The `CHANGELOG.md` entry for a breaking change starts with **Breaking** and describes the migration. A renamed or replaced API is deprecated with `#[deprecated]` before it is removed. Public types that may gain fields or variants are `#[non_exhaustive]`.

### Commits

Commit subjects and pull request titles use `type: subject` in English, such as `feat: add password inputs` or `fix: keep the caret after a paste`. The type is one of `build`, `chore`, `ci`, `docs`, `feat`, `fix`, `perf`, `refactor`, `revert`, `style` and `test`; the subject is a short imperative phrase. When the reason for a change is not obvious, explain it in the body. A check on every pull request enforces the format.

## Releases

Releases are made by the maintainers:

1. On `dev`, raise `version` under `[workspace.package]` in `Cargo.toml`, and in `CHANGELOG.md` turn `[Unreleased]` into the version's section, with its date and a one-sentence summary, and update the links at the end. Do this in a pull request titled `chore: release <version>`.
2. Open a pull request from `dev` into `main`. Its checks confirm that it comes from `dev` and that the version is not released yet.
3. Merging it tags the commit `v<version>` and opens a draft GitHub release with the changelog section as its notes.
4. Publishing the draft uploads `cpui-icons`, `cpui-render` and `cpui` to crates.io.

## Licensing

By contributing, you agree to the [Contributor License Agreement](CLA.md), and your contributions are licensed under the [Apache License 2.0](../LICENSE). You keep the copyright to your contributions. By submitting, you confirm that you have the right to do so: you wrote the work, or the rights holder, such as your employer, has agreed.

Third-party code must be under a license compatible with Apache 2.0. Name its source and license in the pull request, and add any required notices to `NOTICE`.

The CPUI name and logo are not licensed with the code; see [`TRADEMARKS.md`](../TRADEMARKS.md).
