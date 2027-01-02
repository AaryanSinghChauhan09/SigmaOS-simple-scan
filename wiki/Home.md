# SigmaOS-simple-scan

SANE scanner frontend

**Status:** Beta · stability `beta` · rust · GPL-3.0-or-later

## Component Contract

- **Provides:** `sane-frontend`, `scanner-discovery`, `scan-orchestration`
- **Depends on:** none declared
- **Test evidence:** `11 integration tests on fixture sane.d trees; live-verified on host /etc/sane.d (77 backends, 66 confs, v4l device discovered); clippy -D warnings clean`
- **Next milestone:** AirScan/eSCL network scanner discovery; PNM->PDF pipeline

## Overview

SANE (Scanner Access Now Easy) frontend for SigmaOS — command-line scanner
discovery, configuration validation, and scan orchestration. No GUI; wraps the
SANE ecosystem (`dll.conf`, backend `.conf` files, `scanimage`) with a typed
Rust engine and a small CLI.

## Features

- **Backend discovery** — parses `/etc/sane.d/dll.conf` plus `dll.d/*.conf`
  third-party snippets; dedupes by backend name.
- **Device inventory** — merges three sources:
  1. `scanimage --list-devices` (authoritative when sane-libs is installed)
  2. device URIs declared in per-backend `.conf` files (bare names get
     `backend:` prefix normalization)
  3. USB scanner hints from `/sys/bus/usb/devices` (built-in VID:PID table for
     Canon, Epson, HP, Lexmark, Panasonic, etc.)
- **Config validation** (`check`) — verifies `dll.conf` parses, backend confs
  exist, and reports problems; `doctor` gives actionable diagnostics.
- **Device options** (`options DEVICE`) — parses `scanimage --help-device`
  output into a name → values map.
- **Scan orchestration** (`scan DEVICE OUT`) — builds and runs `scanimage`
  with `--resolution`, `--mode`, `--source`, `--format`; validates the device
  is known before invoking; returns typed errors (`NoScanimage`,
  `ScanFailed`, `UnknownDevice`).

## Usage

```sh
sigmaos-simple-scan devices                  # all discovered scanners
sigmaos-simple-scan backends                 # enabled SANE backends
sigmaos-simple-scan config                   # devices declared in backend confs
sigmaos-simple-scan status                   # environment summary
sigmaos-simple-scan doctor                   # diagnostics
sigmaos-simple-scan check                    # validate /etc/sane.d
sigmaos-simple-scan options 'pixma:04a9...'
sigmaos-simple-scan scan 'v4l:/dev/video0' out.pnm --resolution 300 --mode Color
```

Exit codes: `0` success, `1` usage/config/scan failure.

## Environment

- `SIGMAOS_SANE_ETC` — override the sane config root (default `/etc/sane.d`).
  Used by tests and by distros with nonstandard sane layouts.
- `PATH` — `scanimage` is located via `PATH`; missing binary yields a clean
  `NoScanimage` error rather than a panic.

## Testing

```sh
cargo test                                  # 11 fixture-based tests
cargo clippy --all-targets --all-features -- -D warnings
cargo fmt --check
```

Tests use fixture `sane.d` trees (dll.conf, dll.d snippets, backend confs)
under temp dirs — no real scanner hardware required. On a machine with SANE
installed, `devices`/`check`/`status` also exercise the live config.

## Known limits

- Actual pixel acquisition is delegated to `scanimage` (libsane); this
  component does not implement SANE wire protocols itself.
- Backend `.conf` parsing is heuristic (SANE conf has no formal grammar);
  exotic backends may declare devices in forms not detected here — the
  `scanimage --list-devices` path is the authoritative fallback.
- USB hints are a small VID:PID table, not a full usb.ids lookup.

## See Also

- `SigmaOS-scanner` / imaging components in the SigmaOS fleet
- SANE project: https://www.sane-project.org/
- `scanimage(1)`, `sane-find-scanner(1)`, `dll.conf(5)`

## Links

- [Repository](https://github.com/AaryanSinghChauhan09/SigmaOS-simple-scan)
- [README](../README.md) · [AGENTS](../AGENTS.md) · [COMPONENT.toml](../COMPONENT.toml)
- [SigmaOS Fleet Registry](https://github.com/AaryanSinghChauhan09/SigmaOS)
- [SigmaOS Documentation](https://github.com/AaryanSinghChauhan09/SigmaOS/wiki)
