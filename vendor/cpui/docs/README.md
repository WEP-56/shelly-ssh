# Documentation

English | [简体中文](zh-CN/README.md)

## Using CPUI

If you are new to CPUI, read these in order.

| Document | What it covers |
|---|---|
| [Getting started](guide.md) | From an empty project to a first app, and the rules for writing an interface |
| [Layout](layout.md) | Sizing, alignment, wrapping, scrolling, overlays and page structure |
| [Theming](theming.md) | Theme tokens (the named colors and sizes of a theme), light and dark themes, custom themes |
| [Internationalization](i18n.md) | Text in any script, the framework's text in other languages, translating an app with Fluent files, dates and right-to-left text |
| [Custom widgets](widgets.md) | Three ways to write a widget: a function, a composition of existing widgets, or custom drawing |
| [Distribution](distribution.md) | Installers for macOS, Windows and Linux, code signing and notarization, app packages for iOS and Android |

The API reference is on [docs.rs](https://docs.rs/cpui); run `cargo doc -p cpui --open` for a
local copy. Every public type and method has an example, and every example runs as a test.

These guides are also published at [cpui.io](https://cpui.io).

## About the project

| Document | What it covers |
|---|---|
| [Design](design.md) | What CPUI is for, how a frame works, and the principles behind the API |
| [Performance](performance.md) | Performance budgets, memory use, and a comparison with other frameworks |
| [Roadmap](roadmap.md) | Platform support and planned work |
| [Versioning](versioning.md) | Version numbers, which changes are breaking, and how APIs are deprecated |

See also the [changelog](../CHANGELOG.md), the [contributing guide](../.github/CONTRIBUTING.md) and the
[trademark policy](../TRADEMARKS.md).
