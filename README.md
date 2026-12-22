# PSP Installer (`io.gizlet.installer-psp`)

Controller-first Gizlet OS Store installer for **PSP** (18 catalog titles), built with Rust, `raylib`, `rayui`, and `gizlet-device-input`.

## Overview

- **Catalog**: `rules/asset-rules.json` (18 live Gizlet Store titles, formats: `.iso`, `.cso`, `.chd`, target runtime: `github.com/gizlet/runtime-ppsspp`).
- **Stateless L1 Scan**: Uses Gizlet OS `GIZLET_HOST_SOCK` (`assets.volumes`, `assets.refresh_index`, `assets.scan`) to match user-provided files strictly in memory against L1 volume indexes without writing to system asset databases.
- **Batch & Single Install**: Uses `store.install` to queue one or all matched Store launchers behind a single on-screen confirmation overlay, and `apps.launch` to start installed games directly.
- **Gizlet OS Exclusive**: Runs on Gizlet OS `v0.30.0+` (`aarch64-unknown-linux-gnu`, Runtime 1).

## Commands

```sh
./scripts/dev.sh run       # Desktop preview in --demo mode against rules/asset-rules.json
./scripts/dev.sh test      # Unit tests (cargo test --locked)
./scripts/dev.sh build     # Desktop release binary
./scripts/dev.sh package   # Cross-compile for Gizlet OS and pack dist/*.gzl
./scripts/dev.sh shots     # Capture 1024x768 Store screenshots into store/
```

No copyrighted ROMs, BIOS archives, or game data files are distributed in this repository.
