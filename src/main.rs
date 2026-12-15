//! pkg-config — SigmaOS pkg-config-compatible `.pc` query tool.

use sigmaos_pkg_config_lib as pc;
use std::process::ExitCode;

struct Opts {
    cflags: bool,
    libs: bool,
    static_mode: bool,
    modversion: bool,
    exists: bool,
    variable: Option<String>,
    atleast: Vec<String>,
    exact: Vec<String>,
    print_requires: bool,
    print_requires_private: bool,
    silence_errors: bool,
    packages: Vec<String>,
}

fn parse_args(args: &[String]) -> Result<Opts, String> {
    let mut o = Opts {
        cflags: false,
        libs: false,
        static_mode: false,
        modversion: false,
        exists: false,
        variable: None,
        atleast: Vec::new(),
        exact: Vec::new(),
        print_requires: false,
        print_requires_private: false,
        silence_errors: false,
        packages: Vec::new(),
    };
    let mut i = 0;
    while i < args.len() {
        let a = &args[i];
        match a.as_str() {
            "--cflags" => o.cflags = true,
            "--libs" => o.libs = true,
            "--static" => o.static_mode = true,
            "--modversion" => o.modversion = true,
            "--exists" => o.exists = true,
            "--print-requires" => o.print_requires = true,
            "--print-requires-private" => o.print_requires_private = true,
            "--silence-errors" => o.silence_errors = true,
            "--print-errors" | "--short-errors" => {}
            "--version" => {
                println!("pkg-config (SigmaOS) 0.1.0");
                std::process::exit(0);
            }
            "--help" | "-?" | "--usage" => {
                print_usage();
                std::process::exit(0);
            }
            _ if a.starts_with("--variable=") => {
                o.variable = Some(a["--variable=".len()..].to_string());
            }
            _ if a.starts_with("--atleast-version=") => {
                o.atleast.push(a["--atleast-version=".len()..].to_string());
            }
            _ if a.starts_with("--exact-version=") => {
                o.exact.push(a["--exact-version=".len()..].to_string());
            }
            _ if a.starts_with("--define-variable=") => {
                // --define-variable=VAR=VALUE overrides expansion in all
                // subsequently parsed .pc files.
                if let Some((k, v)) = a["--define-variable=".len()..].split_once('=') {
                    pc::set_variable_override(k, v);
                }
            }
            _ if a.starts_with('-') => return Err(format!("Unknown option {a}")),
            _ => o.packages.push(a.clone()),
        }
        i += 1;
    }
    if o.packages.is_empty() {
        return Err("no package name given".to_string());
    }
    Ok(o)
}

fn print_usage() {
    eprintln!(
        "Usage: pkg-config [OPTION]... [PACKAGE]...\n\
         --cflags          print pre-processor flags\n\
         --libs            print linker flags\n\
         --static          include Libs.private / Requires.private\n\
         --modversion      print package versions\n\
         --exists          exit status only\n\
         --variable=VAR    print value of variable VAR\n\
         --atleast-version=V   fail unless version >= V\n\
         --exact-version=V     fail unless version == V\n\
         --print-requires[ -private]  print dependencies\n\
         --silence-errors  don't print errors for missing packages"
    );
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let opts = match parse_args(&args) {
        Ok(o) => o,
        Err(e) => {
            eprintln!("pkg-config: {e}");
            print_usage();
            return ExitCode::from(1);
        }
    };

    let env_path = std::env::var("PKG_CONFIG_PATH").ok();
    let env_libdir = std::env::var("PKG_CONFIG_LIBDIR").ok();
    let search = pc::default_search_path(env_path.as_deref(), env_libdir.as_deref());
    let static_mode = opts.static_mode;

    // Per-package version checks.
    let mut all_found = true;
    for pkg in &opts.packages {
        for v in &opts.atleast {
            match pc::find_pc(pkg, &search) {
                Ok(p) if pc::version_satisfies(">=", v, &p.version) => {}
                Ok(p) => {
                    eprintln!(
                        "Requested '{pkg} >= {v}' but version of {pkg} is {}",
                        p.version
                    );
                    all_found = false;
                }
                Err(_) => {
                    if !opts.silence_errors {
                        eprintln!("Package {pkg} was not found in the pkg-config search path.");
                    }
                    all_found = false;
                }
            }
        }
        for v in &opts.exact {
            match pc::find_pc(pkg, &search) {
                Ok(p) if pc::version_satisfies("=", v, &p.version) => {}
                Ok(p) => {
                    eprintln!(
                        "Requested '{pkg} = {v}' but version of {pkg} is {}",
                        p.version
                    );
                    all_found = false;
                }
                Err(_) => {
                    if !opts.silence_errors {
                        eprintln!("Package {pkg} was not found in the pkg-config search path.");
                    }
                    all_found = false;
                }
            }
        }
    }
    if !all_found {
        return ExitCode::from(1);
    }
    if opts.exists {
        // --exists only: succeed if all packages found.
        for pkg in &opts.packages {
            if pc::find_pc(pkg, &search).is_err() {
                return ExitCode::from(1);
            }
        }
        return ExitCode::SUCCESS;
    }

    let result = match pc::resolve(&opts.packages, &search, static_mode) {
        Ok(r) => r,
        Err(e) => {
            if !opts.silence_errors {
                eprintln!("pkg-config: {e}");
            }
            return ExitCode::from(1);
        }
    };

    let mut out_lines: Vec<String> = Vec::new();
    if opts.modversion {
        out_lines.push(result.modversions.join(" "));
    }
    if let Some(var) = &opts.variable {
        // Print variable for each requested package, in order.
        let mut vals = Vec::new();
        for pkg in &opts.packages {
            match pc::find_pc(pkg, &search) {
                Ok(p) => vals.push(p.variables.get(var).cloned().unwrap_or_default()),
                Err(e) => {
                    if !opts.silence_errors {
                        eprintln!("pkg-config: {e}");
                    }
                    return ExitCode::from(1);
                }
            }
        }
        out_lines.push(vals.join(" "));
    }
    if opts.cflags && !result.cflags.is_empty() {
        out_lines.push(result.cflags.clone());
    }
    if opts.libs && !result.libs.is_empty() {
        out_lines.push(result.libs.clone());
    }
    if opts.print_requires || opts.print_requires_private {
        let mut reqs = Vec::new();
        for pkg in &opts.packages {
            if let Ok(p) = pc::find_pc(pkg, &search) {
                if opts.print_requires {
                    reqs.extend(p.requires.clone());
                }
                if opts.print_requires_private {
                    reqs.extend(p.requires_private.clone());
                }
            }
        }
        // dedup preserve order
        let mut seen = std::collections::BTreeSet::new();
        reqs.retain(|r| seen.insert(r.clone()));
        out_lines.push(reqs.join(" "));
    }
    // Default (no output flags): behave like --libs --cflags? Real
    // pkg-config errors; emulate by printing nothing extra.
    if out_lines.is_empty() && !opts.exists {
        // Nothing requested beyond resolution — succeed silently.
    }
    for l in out_lines {
        println!("{l}");
    }
    ExitCode::SUCCESS
}
