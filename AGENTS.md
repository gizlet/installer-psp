# Gizlet Store Installer — Agent Guide

- Reusable Rust + raylib 6.0 + `rayui` + `gizlet-device-input` binary (`bin/gizlet-installer`) for Gizlet OS (`--features gizlet-os`, Runtime 1 `libraylib.so.600`).
- Platform-specific content lives strictly in `gizlet.toml`, `rules/asset-rules.json`, and `store/*`.
- All host proxy RPCs (`apps.list`, `downloads.list`, `assets.volumes`, `assets.scan`, `assets.refresh_index`, `store.install`, `apps.launch`) communicate over `GIZLET_HOST_SOCK` on a background worker thread so the UI never stalls.
- Desktop development and Store screenshot capture (`./scripts/dev.sh shots`) run in built-in demo mode (`--demo` / `INSTALLER_DEMO=1`) using hidden windows (`INSTALLER_CAPTURE=FILE.png`).
- `scripts/pack.py` bundles `bin/gizlet-installer`, `rules/asset-rules.json`, `icon.png`, `licenses/*`, `manifest.json` (preserving `permissions` verbatim from `gizlet.toml`), and `CHECKSUMS`.
- Keep `gizlet.toml` and `Cargo.toml` aligned; pushing to `main` publishes a dev release, and pushing tag `vX.Y.Z` publishes the stable release via `.github/workflows/store-ci.yml`.
