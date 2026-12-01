# Winc text and syntax components

Imported from DEEIX-AI/Winc commit 54717e6cc8f8dda670865df9bc976c5506d1efdb.
Preserved upstream core, emoji and syntax sources/tests, language definitions,
compiled DFA data, LICENSE and NOTICE. No GUI or filesystem editor components imported.

Shelly changes: minimal standalone workspace manifest and a syntax-only xtask
entry point. LF checkout rules preserve the upstream syntax snapshot format on Windows. Sources are otherwise unchanged. Regenerate/check grammar data:

```powershell
cargo run --manifest-path vendor/winc/Cargo.toml -p xtask -- --check
```

Upstream license: GPL-3.0-or-later; Shelly remains GPL-3.0-only.
