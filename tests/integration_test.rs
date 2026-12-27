//! Integration tests for sigmaos-simple-scan.
//!
//! Exercises config parsing against fixture `sane.d` trees via
//! `SIGMAOS_SANE_ETC` and pure functions that don't need real hardware.

use sigmaos_simple_scan_lib as ss;
use std::fs;
use std::path::PathBuf;

fn fixture(files: &[(&str, &str)]) -> PathBuf {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let dir = std::env::temp_dir().join(format!("sane-test-{}-{nanos}", std::process::id(),));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    for (name, content) in files {
        let p = dir.join(name);
        if let Some(parent) = p.parent() {
            fs::create_dir_all(parent).unwrap();
        }
        fs::write(&p, content).unwrap();
    }
    dir
}

const DLL: &str = "# comment\nnet\n# pixma disabled\n\nairscan\n";

#[test]
fn enabled_backends_parses_dll_conf() {
    let dir = fixture(&[("dll.conf", DLL)]);
    let bs = ss::enabled_backends(&dir).unwrap();
    let names: Vec<_> = bs.iter().map(|b| b.name.as_str()).collect();
    assert_eq!(names, ["net", "airscan"]);
    assert!(bs.iter().all(|b| b.source == "dll.conf"));
    fs::remove_dir_all(&dir).ok();
}

#[test]
fn enabled_backends_reads_dll_d_snippets() {
    let dir = fixture(&[
        ("dll.conf", "net\n"),
        ("dll.d/airscan.conf", "airscan\n"),
        ("dll.d/README.txt", "ignored\n"),
    ]);
    let bs = ss::enabled_backends(&dir).unwrap();
    let names: Vec<_> = bs.iter().map(|b| b.name.as_str()).collect();
    assert_eq!(names, ["net", "airscan"]);
    fs::remove_dir_all(&dir).ok();
}

#[test]
fn enabled_backends_dedupes() {
    let dir = fixture(&[
        ("dll.conf", "net\nairscan\n"),
        ("dll.d/airscan.conf", "airscan\n"),
    ]);
    let bs = ss::enabled_backends(&dir).unwrap();
    assert_eq!(bs.len(), 2);
    fs::remove_dir_all(&dir).ok();
}

#[test]
fn enabled_backends_missing_dll_conf_is_empty() {
    let dir = fixture(&[]);
    let bs = ss::enabled_backends(&dir).unwrap();
    assert!(bs.is_empty());
    fs::remove_dir_all(&dir).ok();
}

#[test]
fn parse_backend_conf_extracts_devices_and_options() {
    let dir = fixture(&[(
        "pixma.conf",
        "# Canon PIXMA backend\n\
         option buffermemory 8388608\n\
         pixma:04a9163b_210_1\n\
         pixma:04a9163b_240_1 # trailing comment\n",
    )]);
    let (devices, options, issues) = ss::parse_backend_conf(&dir.join("pixma.conf"));
    assert_eq!(devices.len(), 2);
    assert!(devices[0].starts_with("pixma:"));
    assert_eq!(options, 1);
    assert!(issues.is_empty());
    fs::remove_dir_all(&dir).ok();
}

#[test]
fn parse_backend_conf_missing_file_is_empty() {
    let (d, o, i) = ss::parse_backend_conf(std::path::Path::new("/nonexistent.conf"));
    assert!(d.is_empty() && o == 0 && i.is_empty());
}

#[test]
fn config_devices_prefixes_bare_names() {
    let dir = fixture(&[
        ("dll.conf", "m\ncanon_pp\n"),
        ("m.conf", "some_scanner_name\n"),
        ("canon_pp.conf", "canon_pp:0000_1\n"),
    ]);
    let es = ss::config_devices(&dir).unwrap();
    let uris: Vec<_> = es.iter().map(|e| e.uri.as_str()).collect();
    assert!(uris.contains(&"m:some_scanner_name"));
    assert!(uris.contains(&"canon_pp:0000_1"));
    fs::remove_dir_all(&dir).ok();
}

#[test]
fn config_check_reports_empty_backends() {
    let dir = fixture(&[("dll.conf", "# only comments\n")]);
    let (checked, problems) = ss::config_check_at(&dir);
    assert_eq!(checked, 0);
    assert!(problems.iter().any(|p| p.contains("no backends")));
    fs::remove_dir_all(&dir).ok();
}

#[test]
fn config_check_counts_backend_confs() {
    let dir = fixture(&[
        ("dll.conf", "pixma\nnet\n"),
        ("pixma.conf", "pixma:dev1\n"),
        ("sane-net.conf", "192.168.1.10 scanner\n"),
    ]);
    let (checked, problems) = ss::config_check_at(&dir);
    assert!(checked >= 2);
    assert!(problems.is_empty());
    fs::remove_dir_all(&dir).ok();
}

#[test]
fn status_mentions_missing_scanimage_gracefully() {
    // status() reads real env — just assert it doesn't panic and has keys
    let s = ss::status();
    assert!(s.contains("sane_etc:"));
    assert!(s.contains("scanimage:"));
}

#[test]
fn usb_scanner_table_has_major_vendors() {
    // table sanity — Canon/Epson/HP present
    assert!(ss::usb_scanner_hints().len() >= 5);
    assert!(ss::usb_scanner_hints().iter().any(|(v, _, _)| *v == "04a9"));
}
