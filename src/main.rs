#![forbid(unsafe_code)]

//! SigmaOS-simple-scan — CLI entry point.
//!
//! Commands:
//!   sigmaos-simple-scan devices              list discovered scanners
//!   sigmaos-simple-scan backends             enabled SANE backends
//!   sigmaos-simple-scan config               backend conf device entries
//!   sigmaos-simple-scan status               environment status
//!   sigmaos-simple-scan doctor               diagnostics
//!   sigmaos-simple-scan check                validate configuration
//!   sigmaos-simple-scan options DEVICE       device options via scanimage
//!   sigmaos-simple-scan scan DEVICE OUT      run a scan (PNM default)
//!       [--resolution N] [--mode M] [--source S] [--format F]
//!   sigmaos-simple-scan --help
//!
//! Env: SIGMAOS_SANE_ETC overrides /etc/sane.d (testing).

use sigmaos_simple_scan_lib::{self as ss, ScanError, ScanOpts};
use std::path::PathBuf;
use std::process::ExitCode;

fn usage() -> &'static str {
    "usage:\n\
     \x20 sigmaos-simple-scan devices\n\
     \x20 sigmaos-simple-scan backends\n\
     \x20 sigmaos-simple-scan config\n\
     \x20 sigmaos-simple-scan status\n\
     \x20 sigmaos-simple-scan doctor\n\
     \x20 sigmaos-simple-scan check\n\
     \x20 sigmaos-simple-scan options DEVICE\n\
     \x20 sigmaos-simple-scan scan DEVICE OUT [--resolution N]\n\
     \x20       [--mode M] [--source S] [--format F]\n\
     \x20 sigmaos-simple-scan --help"
}

fn fail(msg: impl std::fmt::Display) -> ExitCode {
    eprintln!("sigmaos-simple-scan: {msg}");
    ExitCode::FAILURE
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let Some(cmd) = args.first() else {
        eprintln!("{}", usage());
        return ExitCode::FAILURE;
    };
    match cmd.as_str() {
        "devices" => match ss::devices() {
            Ok(ds) => {
                if ds.is_empty() {
                    println!("no scanners detected");
                }
                for d in ds {
                    println!("{:<40} {:<10} {}", d.uri, d.backend, d.origin);
                }
                ExitCode::SUCCESS
            }
            Err(e) => fail(e),
        },
        "backends" => match ss::enabled_backends(&ss::sane_etc()) {
            Ok(bs) => {
                for b in bs {
                    println!("{:<20} {}", b.name, b.source);
                }
                ExitCode::SUCCESS
            }
            Err(e) => fail(e),
        },
        "config" => match ss::config_devices(&ss::sane_etc()) {
            Ok(es) => {
                for e in es {
                    println!("{:<20} {}", e.backend, e.uri);
                }
                ExitCode::SUCCESS
            }
            Err(e) => fail(e),
        },
        "status" => {
            println!("{}", ss::status());
            ExitCode::SUCCESS
        }
        "doctor" => {
            for line in ss::doctor() {
                println!("{line}");
            }
            ExitCode::SUCCESS
        }
        "check" => {
            let (checked, problems) = ss::config_check();
            println!("backend confs parsed: {checked}");
            if problems.is_empty() {
                println!("no problems found");
                ExitCode::SUCCESS
            } else {
                for p in &problems {
                    println!("problem: {p}");
                }
                ExitCode::FAILURE
            }
        }
        "options" => {
            let Some(dev) = args.get(1) else {
                eprintln!("{}", usage());
                return ExitCode::FAILURE;
            };
            match ss::device_options(dev) {
                Ok(map) => {
                    if map.is_empty() {
                        println!("no option info for {dev}");
                    }
                    for (k, vals) in map {
                        println!("{k}: {}", vals.join(", "));
                    }
                    ExitCode::SUCCESS
                }
                Err(e) => fail(e),
            }
        }
        "scan" => {
            if args.len() < 3 {
                eprintln!("{}", usage());
                return ExitCode::FAILURE;
            }
            let device = args[1].clone();
            let output = PathBuf::from(&args[2]);
            let mut opts = ScanOpts {
                output: output.clone(),
                ..Default::default()
            };
            let mut i = 3;
            while i < args.len() {
                match args[i].as_str() {
                    "--resolution" | "-r" => {
                        i += 1;
                        let Some(v) = args.get(i) else {
                            return fail("--resolution needs a value");
                        };
                        opts.resolution = v.parse().ok();
                        if opts.resolution.is_none() {
                            return fail(format!("bad resolution: {v}"));
                        }
                    }
                    "--mode" | "-m" => {
                        i += 1;
                        let Some(v) = args.get(i) else {
                            return fail("--mode needs a value");
                        };
                        opts.mode = Some(v.clone());
                    }
                    "--source" | "-s" => {
                        i += 1;
                        let Some(v) = args.get(i) else {
                            return fail("--source needs a value");
                        };
                        opts.source = Some(v.clone());
                    }
                    "--format" | "-f" => {
                        i += 1;
                        let Some(v) = args.get(i) else {
                            return fail("--format needs a value");
                        };
                        opts.extra_args.push("--format".into());
                        opts.extra_args.push(v.clone());
                    }
                    other => return fail(format!("unknown scan option: {other}")),
                }
                i += 1;
            }
            match ss::scan(&device, &opts) {
                Ok(p) => {
                    println!("scanned {} -> {}", device, p.display());
                    ExitCode::SUCCESS
                }
                Err(ScanError::UnknownDevice(d)) => {
                    fail(format!("unknown device: {d} (see `devices`)"))
                }
                Err(e) => fail(e),
            }
        }
        "-h" | "--help" | "help" => {
            println!("{}", usage());
            ExitCode::SUCCESS
        }
        other => {
            eprintln!("sigmaos-simple-scan: unknown command: {other}\n{}", usage());
            ExitCode::FAILURE
        }
    }
}
