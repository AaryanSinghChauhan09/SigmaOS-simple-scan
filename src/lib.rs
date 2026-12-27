//! SigmaOS-simple-scan — SANE scanner frontend engine.
//!
//! SANE (Scanner Access Now Easy) discovery and orchestration without a GUI:
//! parses `/etc/sane.d/dll.conf` + `dll.d/` snippets for enabled backends,
//! reads per-backend `.conf` files for declared devices/options, detects
//! local USB scanners via sysfs, lists network backend config, validates
//! configuration, and shells out to `scanimage` for actual scanning.
//!
//! `SIGMAOS_SANE_ETC` overrides the sane config root (default `/etc/sane.d`)
//! for testing against fixture trees.

#![forbid(unsafe_code)]
#![warn(missing_docs)]

use std::collections::BTreeMap;
use std::fmt;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

/// Errors raised by the scanner frontend.
#[derive(Debug, Clone, PartialEq)]
pub enum ScanError {
    /// I/O failure.
    Io(String),
    /// `scanimage` binary missing.
    NoScanimage,
    /// `scanimage` exited non-zero.
    ScanFailed {
        /// Exit status.
        code: i32,
        /// stderr tail.
        stderr: String,
    },
    /// Device not found in any backend config or device list.
    UnknownDevice(String),
}

impl fmt::Display for ScanError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ScanError::Io(m) => write!(f, "io: {m}"),
            ScanError::NoScanimage => write!(f, "scanimage not found on PATH"),
            ScanError::ScanFailed { code, stderr } => {
                write!(f, "scanimage failed ({code}): {stderr}")
            }
            ScanError::UnknownDevice(d) => write!(f, "unknown device: {d}"),
        }
    }
}

impl std::error::Error for ScanError {}

/// Root of sane config (`/etc/sane.d` or `SIGMAOS_SANE_ETC`).
pub fn sane_etc() -> PathBuf {
    std::env::var_os("SIGMAOS_SANE_ETC")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("/etc/sane.d"))
}

/// An enabled SANE backend.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Backend {
    /// Backend name (e.g. `net`, `airscan`, `pixma`).
    pub name: String,
    /// Source: `dll.conf` or `dll.d/<file>`.
    pub source: String,
}

/// A device line parsed from a backend `.conf`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeviceEntry {
    /// Backend that declared it.
    pub backend: String,
    /// Device URI as written in config (e.g. `pixma:04a9163b_210_1`).
    pub uri: String,
}

/// A discovered scanner device.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Scanner {
    /// `backend:device` URI.
    pub uri: String,
    /// Backend name.
    pub backend: String,
    /// Device identifier within backend.
    pub device: String,
    /// Origin: `config`, `scanimage`, or `usb`.
    pub origin: String,
}

// ── config parsing ────────────────────────────────────────────────────────

/// Parse `dll.conf` (+ optional `dll.d/*.conf` snippets) into enabled backends.
/// Lines that are comments/blank are skipped; `net` is a normal backend name.
pub fn enabled_backends(etc: &Path) -> Result<Vec<Backend>, ScanError> {
    let mut out = Vec::new();
    let dll = etc.join("dll.conf");
    if dll.exists() {
        for line in read_lines(&dll)? {
            if let Some(name) = clean_line(&line) {
                out.push(Backend {
                    name,
                    source: "dll.conf".into(),
                });
            }
        }
    }
    let dll_d = etc.join("dll.d");
    if dll_d.is_dir() {
        let mut entries: Vec<_> = fs::read_dir(&dll_d)
            .map_err(|e| ScanError::Io(format!("{}: {e}", dll_d.display())))?
            .filter_map(|e| e.ok())
            .map(|e| e.path())
            .filter(|p| p.extension().map(|x| x == "conf").unwrap_or(false))
            .collect();
        entries.sort();
        for p in entries {
            // snippet files typically contain a single backend name
            for line in read_lines(&p)? {
                if let Some(name) = clean_line(&line) {
                    out.push(Backend {
                        name,
                        source: p
                            .file_name()
                            .map(|n| n.to_string_lossy().to_string())
                            .unwrap_or_default(),
                    });
                }
            }
        }
    }
    // dedupe by name keeping first source
    let mut seen = std::collections::BTreeSet::new();
    out.retain(|b| seen.insert(b.name.clone()));
    Ok(out)
}

fn read_lines(p: &Path) -> Result<Vec<String>, ScanError> {
    fs::read_to_string(p)
        .map(|s| s.lines().map(str::to_string).collect())
        .map_err(|e| ScanError::Io(format!("{}: {e}", p.display())))
}

/// Strip comments and whitespace; returns Some(token) for config lines.
fn clean_line(line: &str) -> Option<String> {
    let t = line.trim();
    if t.is_empty() || t.starts_with('#') {
        return None;
    }
    // dll.conf lines may have trailing comments: "backend # note"
    let first = t.split_whitespace().next()?;
    if first.starts_with('#') {
        return None;
    }
    Some(first.to_string())
}

/// Parse a backend `.conf` file: returns (device_uris, option_count, issues).
/// SANE conf format: `#` comments, `key value` pairs, device lines are
/// backend-specific — we treat non-option lines containing `:` or `/` as
/// device URIs, and everything else as options.
pub fn parse_backend_conf(path: &Path) -> (Vec<String>, usize, Vec<String>) {
    let mut devices = Vec::new();
    let mut options = 0usize;
    let issues: Vec<String> = Vec::new();
    let Ok(text) = fs::read_to_string(path) else {
        return (devices, options, issues);
    };
    for raw in text.lines() {
        let line = raw.trim();
        if line.is_empty() || line.starts_with('#') || line.starts_with(';') {
            continue;
        }
        // strip trailing comment (naive but matches sane conf style)
        let content = line.split('#').next().unwrap_or("").trim();
        if content.is_empty() {
            continue;
        }
        let mut parts = content.split_whitespace();
        let Some(key) = parts.next() else { continue };
        // known option keys across backends
        if matches!(
            key,
            "option"
                | "device"
                | "bus"
                | "port"
                | "ip"
                | "hostname"
                | "net"
                | "local"
                | "usb"
                | "scsi"
        ) {
            options += 1;
            continue;
        }
        // lines like "backend:device" or paths are device URIs
        if content.contains(':') || content.starts_with('/') || content.contains("@") {
            devices.push(content.to_string());
        } else if parts.next().is_some() {
            // key value option not in known list — count as option
            options += 1;
        } else {
            // bare token — likely a device name
            devices.push(content.to_string());
        }
    }
    (devices, options, issues)
}

/// List device URIs declared across all enabled backend confs.
pub fn config_devices(etc: &Path) -> Result<Vec<DeviceEntry>, ScanError> {
    let backends = enabled_backends(etc)?;
    let mut out = Vec::new();
    for b in backends {
        let conf = etc.join(format!("{}.conf", b.name));
        if !conf.exists() {
            continue;
        }
        let (devices, _, _) = parse_backend_conf(&conf);
        for d in devices {
            // normalize: prefix bare names with backend
            let uri = if d.contains(':') {
                d
            } else {
                format!("{}:{}", b.name, d)
            };
            out.push(DeviceEntry {
                backend: b.name.clone(),
                uri,
            });
        }
    }
    Ok(out)
}

// ── USB detection ─────────────────────────────────────────────────────────

/// Well-known USB scanner VID:PID -> name hints (small built-in table;
/// extend via /usr/share/sane/ or pci.ids-style files later).
const USB_SCANNER_HINTS: &[(&str, &str, &str)] = &[
    ("04a9", "172c", "Canon"),
    ("04b8", "*", "Seiko Epson"),
    ("03f0", "*", "HP"),
    ("138a", "*", "Lexmark"),
    ("04da", "*", "Panasonic"),
    ("055f", "*", "Canon (older)"),
    ("040b", "*", "General Imaging"),
    ("06bd", "*", "Primax"),
];

/// Public view of the built-in USB vendor hint table.
pub fn usb_scanner_hints() -> &'static [(&'static str, &'static str, &'static str)] {
    USB_SCANNER_HINTS
}

/// Scan `/sys/bus/usb/devices` for devices matching known scanner VIDs.
/// Returns (vid, pid, name_hint, sysfs_path).
pub fn usb_scanners() -> Vec<(String, String, String, PathBuf)> {
    let mut out = Vec::new();
    let Ok(rd) = fs::read_dir("/sys/bus/usb/devices") else {
        return out;
    };
    for e in rd.flatten() {
        let p = e.path();
        let Ok(vid) = fs::read_to_string(p.join("idVendor")) else {
            continue;
        };
        let Ok(pid) = fs::read_to_string(p.join("idProduct")) else {
            continue;
        };
        let vid = vid.trim().to_lowercase();
        let pid = pid.trim().to_lowercase();
        let vid = vid.trim_start_matches("0x").to_string();
        let pid = pid.trim_start_matches("0x").to_string();
        for (hvid, hpid, name) in USB_SCANNER_HINTS {
            let vid_ok = vid == hvid.trim_start_matches("0x");
            let pid_ok = *hpid == "*" || pid == hpid.trim_start_matches("0x");
            if vid_ok && pid_ok {
                let product = fs::read_to_string(p.join("product"))
                    .map(|s| s.trim().to_string())
                    .unwrap_or_default();
                out.push((vid.clone(), pid.clone(), format!("{name} {product}"), p));
                break;
            }
        }
    }
    out.sort();
    out
}

// ── device list ───────────────────────────────────────────────────────────

/// Locate `scanimage` on PATH.
pub fn find_scanimage() -> Option<PathBuf> {
    let path = std::env::var_os("PATH")?;
    for dir in std::env::split_paths(&path) {
        let cand = dir.join("scanimage");
        if cand.is_file() {
            return Some(cand);
        }
    }
    None
}

/// Run `scanimage --list-devices`; returns parsed `backend:device` URIs.
/// Lines look like `device `pixma:04a9163b_210_1' is a Canon...`.
pub fn scanimage_devices() -> Result<Vec<String>, ScanError> {
    let bin = find_scanimage().ok_or(ScanError::NoScanimage)?;
    let out = Command::new(&bin)
        .arg("--list-devices")
        .output()
        .map_err(|e| ScanError::Io(format!("scanimage: {e}")))?;
    if !out.status.success() {
        return Err(ScanError::ScanFailed {
            code: out.status.code().unwrap_or(-1),
            stderr: String::from_utf8_lossy(&out.stderr)
                .chars()
                .take(400)
                .collect(),
        });
    }
    let text = String::from_utf8_lossy(&out.stdout);
    let mut devs = Vec::new();
    for line in text.lines() {
        // `device `URI' is a ...` or bare `backend:dev` lines
        if let Some(start) = line.find('`') {
            if let Some(end) = line[start + 1..].find('\'') {
                devs.push(line[start + 1..start + 1 + end].to_string());
                continue;
            }
        }
        let t = line.trim();
        if t.contains(':') && !t.starts_with('#') {
            devs.push(t.split_whitespace().next().unwrap_or("").to_string());
        }
    }
    Ok(devs)
}

/// Full device inventory: scanimage-authoritative list merged with config
/// declarations and USB hints.
pub fn devices() -> Result<Vec<Scanner>, ScanError> {
    let etc = sane_etc();
    let mut out: Vec<Scanner> = Vec::new();
    let mut seen = std::collections::BTreeSet::new();

    // 1. scanimage --list-devices (authoritative when sane libs installed)
    if let Ok(devs) = scanimage_devices() {
        for uri in devs {
            if uri.is_empty() {
                continue;
            }
            let (backend, device) = uri.split_once(':').unwrap_or((uri.as_str(), ""));
            let backend = backend.to_string();
            let device = device.to_string();
            seen.insert(uri.clone());
            out.push(Scanner {
                uri,
                backend,
                device,
                origin: "scanimage".into(),
            });
        }
    }
    // 2. config-declared devices
    if let Ok(entries) = config_devices(&etc) {
        for e in entries {
            if seen.insert(e.uri.clone()) {
                let device = e.uri.split_once(':').map(|x| x.1).unwrap_or("").to_string();
                out.push(Scanner {
                    uri: e.uri,
                    backend: e.backend,
                    device,
                    origin: "config".into(),
                });
            }
        }
    }
    // 3. USB hints not already covered
    for (vid, pid, hint, _path) in usb_scanners() {
        let uri = format!("usb:{vid}:{pid}");
        if seen.insert(uri.clone()) {
            out.push(Scanner {
                uri,
                backend: "usb".into(),
                device: format!("{vid}:{pid} {hint}"),
                origin: "usb".into(),
            });
        }
    }
    Ok(out)
}

// ── status / doctor / config check ────────────────────────────────────────

/// Environment status report.
pub fn status() -> String {
    let etc = sane_etc();
    let dll = etc.join("dll.conf");
    let backends = enabled_backends(&etc).map(|b| b.len()).unwrap_or(0);
    let scanimage = find_scanimage().is_some();
    let usb = usb_scanners().len();
    format!(
        "sane_etc:   {}\ndll.conf:   {}\nbackends:   {}\nscanimage:  {}\nusb hints:  {}",
        etc.display(),
        if dll.exists() { "present" } else { "missing" },
        backends,
        if scanimage { "found" } else { "missing" },
        usb,
    )
}

/// Configuration validation against an explicit config root.
pub fn config_check_at(etc: &Path) -> (usize, Vec<String>) {
    let mut problems = Vec::new();
    let backends = match enabled_backends(etc) {
        Ok(b) => b,
        Err(e) => {
            problems.push(format!("dll.conf: {e}"));
            return (0, problems);
        }
    };
    if backends.is_empty() {
        problems.push("dll.conf: no backends enabled".into());
    }
    let mut checked = 0usize;
    for b in &backends {
        let conf = etc.join(format!("{}.conf", b.name));
        if conf.exists() {
            checked += 1;
            let (_, _, issues) = parse_backend_conf(&conf);
            for i in issues {
                problems.push(format!("{}: {i}", conf.display()));
            }
        }
        // 'net' backend uses sane-net.conf
        if b.name == "net" {
            let netconf = etc.join("sane-net.conf");
            if netconf.exists() {
                checked += 1;
            }
        }
    }
    (checked, problems)
}

/// Configuration validation against the active sane config root.
pub fn config_check() -> (usize, Vec<String>) {
    config_check_at(&sane_etc())
}

/// Doctor: actionable diagnostics.
pub fn doctor() -> Vec<String> {
    let mut out = Vec::new();
    let etc = sane_etc();
    if !etc.is_dir() {
        out.push(format!("{}: sane config dir missing", etc.display()));
        return out;
    }
    if !etc.join("dll.conf").exists() {
        out.push("dll.conf missing — no backends can load".into());
    }
    match find_scanimage() {
        Some(p) => out.push(format!("scanimage: {}", p.display())),
        None => out.push("scanimage not on PATH — install sane-utils".into()),
    }
    let (checked, problems) = config_check();
    out.push(format!("backend confs parsed: {checked}"));
    for p in problems {
        out.push(format!("problem: {p}"));
    }
    let usb = usb_scanners();
    if usb.is_empty() {
        out.push("no USB scanner hints detected (may still work via network/backend)".into());
    } else {
        for (vid, pid, hint, _) in usb {
            out.push(format!("usb scanner candidate: {hint} ({vid}:{pid})"));
        }
    }
    out
}

// ── scan orchestration ────────────────────────────────────────────────────

/// Options for a scan job.
#[derive(Debug, Clone, Default)]
pub struct ScanOpts {
    /// Output file path.
    pub output: PathBuf,
    /// Resolution in DPI.
    pub resolution: Option<u32>,
    /// Scan mode (e.g. `Color`, `Gray`, `Lineart`).
    pub mode: Option<String>,
    /// Scan source (ADF/flatbed) where supported.
    pub source: Option<String>,
    /// Extra raw scanimage args appended verbatim.
    pub extra_args: Vec<String>,
}

/// Validate that `device` is known (in devices() or config).
pub fn known_device(device: &str) -> bool {
    devices()
        .map(|ds| ds.iter().any(|s| s.uri == device))
        .unwrap_or(false)
        || config_devices(&sane_etc())
            .map(|es| es.iter().any(|e| e.uri == device))
            .unwrap_or(false)
}

/// Run a scan via `scanimage`. Returns the output path on success.
pub fn scan(device: &str, opts: &ScanOpts) -> Result<PathBuf, ScanError> {
    let bin = find_scanimage().ok_or(ScanError::NoScanimage)?;
    if !known_device(device) {
        return Err(ScanError::UnknownDevice(device.to_string()));
    }
    let mut cmd = Command::new(&bin);
    cmd.arg("--device").arg(device);
    if let Some(r) = opts.resolution {
        cmd.arg("--resolution").arg(r.to_string());
    }
    if let Some(m) = &opts.mode {
        cmd.arg("--mode").arg(m);
    }
    if let Some(s) = &opts.source {
        cmd.arg("--source").arg(s);
    }
    for a in &opts.extra_args {
        cmd.arg(a);
    }
    cmd.arg(&opts.output);
    let out = cmd
        .output()
        .map_err(|e| ScanError::Io(format!("scanimage: {e}")))?;
    if !out.status.success() {
        return Err(ScanError::ScanFailed {
            code: out.status.code().unwrap_or(-1),
            stderr: String::from_utf8_lossy(&out.stderr)
                .chars()
                .take(400)
                .collect(),
        });
    }
    Ok(opts.output.clone())
}

/// Options advertised for a device via `scanimage --help-device` (best effort).
pub fn device_options(device: &str) -> Result<BTreeMap<String, Vec<String>>, ScanError> {
    let bin = find_scanimage().ok_or(ScanError::NoScanimage)?;
    let out = Command::new(&bin)
        .arg("--help-device")
        .arg(device)
        .output()
        .map_err(|e| ScanError::Io(format!("scanimage: {e}")))?;
    if !out.status.success() {
        return Err(ScanError::ScanFailed {
            code: out.status.code().unwrap_or(-1),
            stderr: String::from_utf8_lossy(&out.stderr)
                .chars()
                .take(400)
                .collect(),
        });
    }
    // parse "Option X: ... Possible values: a b c" loosely
    let text = String::from_utf8_lossy(&out.stdout);
    let mut map: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for line in text.lines() {
        let t = line.trim();
        if let Some(rest) = t.strip_prefix("Option ") {
            if let Some(colon) = rest.find(':') {
                let name = rest[..colon].trim().to_string();
                let vals = rest[colon + 1..]
                    .split([',', ' ', '\t'])
                    .filter(|s| {
                        !s.is_empty()
                            && s.chars()
                                .next()
                                .map(|c| c.is_ascii_alphanumeric())
                                .unwrap_or(false)
                    })
                    .map(|s| s.trim_end_matches('.').to_string())
                    .collect();
                map.insert(name, vals);
            }
        }
    }
    Ok(map)
}
