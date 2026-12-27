# STATUS — SigmaOS-simple-scan

## State: Beta (implemented)

Real Rust implementation of a SANE scanner frontend. Verified end-to-end
against the host's live `/etc/sane.d` (77 backends enabled, 66 backend confs
parsed, `scanimage` located, `v4l:/dev/video0` discovered via scanimage).

## What works

- `dll.conf` + `dll.d/*.conf` backend enumeration with dedupe
- Per-backend `.conf` device/option extraction and `backend:` URI
  normalization
- Three-source device inventory: scanimage list + config + USB sysfs hints
- `status` / `doctor` / `check` diagnostics (config_check_at for fixtures)
- `options DEVICE` parsing of `scanimage --help-device`
- `scan DEVICE OUT` orchestration with `--resolution/--mode/--source/--format`
  and typed errors
- 11 integration tests on fixture trees; clippy `-D warnings` clean; fmt clean

## Known limits

- Pixel acquisition delegates to `scanimage` (libsane) — no wire protocols here
- Backend conf parsing is heuristic (no formal SANE conf grammar)
- USB VID:PID table is small/built-in
- No GUI, no network-scanner (saned) management beyond `net` backend listing

## Next milestones

- AirScan/eSCL network scanner discovery (mDNS/HTTP probe)
- PNM→PDF/JPEG post-processing pipeline
- sane-find-scanner parity checks
