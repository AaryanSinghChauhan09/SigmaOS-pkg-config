#![forbid(unsafe_code)]

//! pkg-config — SigmaOS pkg-config-compatible `.pc` query tool.

use sigmaos_pkg_config_lib::{self as pc, ComponentError};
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

    // Per-package version checks — upstream reports these silently
    // (exit status only), regardless of --print-errors.
    let mut all_found = true;
    for pkg in &opts.packages {
        for v in &opts.atleast {
            match pc::find_pc(pkg, &search) {
                Ok(p) if pc::version_satisfies(">=", v, &p.version) => {}
                _ => all_found = false,
            }
        }
        for v in &opts.exact {
            match pc::find_pc(pkg, &search) {
                Ok(p) if pc::version_satisfies("=", v, &p.version) => {}
                _ => all_found = false,
            }
        }
    }
    if !all_found {
        return ExitCode::from(1);
    }
    // --exists alone is a silent status check; combined with output
    // options the normal resolution path reports errors itself.
    let wants_output = opts.cflags
        || opts.libs
        || opts.modversion
        || opts.variable.is_some()
        || opts.print_requires
        || opts.print_requires_private;
    if opts.exists && !wants_output {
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
                print_resolve_error(&e);
            }
            return ExitCode::from(1);
        }
    };

    // pkg-config output sections, in order: modversion, variable,
    // print-requires, print-requires-private; cflags/libs are suppressed
    // whenever any of those informational options is given.
    let informational = opts.modversion
        || opts.variable.is_some()
        || opts.print_requires
        || opts.print_requires_private;
    let mut out = String::new();
    if opts.modversion {
        for v in &result.modversions {
            out.push_str(v);
            out.push('\n');
        }
    }
    if let Some(var) = &opts.variable {
        // One value per requested package, space-joined like upstream.
        let mut vals = Vec::new();
        for pkg in &opts.packages {
            match pc::find_pc(pkg, &search) {
                Ok(p) => vals.push(p.variables.get(var).cloned().unwrap_or_default()),
                Err(e) => {
                    if !opts.silence_errors {
                        print_find_error(&e);
                    }
                    return ExitCode::from(1);
                }
            }
        }
        out.push_str(&vals.join(" "));
        out.push('\n');
    }
    if opts.print_requires {
        for d in &result.requires_public {
            out.push_str(d);
            out.push('\n');
        }
    }
    if opts.print_requires_private {
        for d in &result.requires_private {
            out.push_str(d);
            out.push('\n');
        }
    }
    if !informational && (opts.cflags || opts.libs) {
        // Flags print space-separated with a trailing space, cflags
        // first then libs, on a single line (empty result -> bare '\n').
        let mut line = String::new();
        if opts.cflags {
            for tok in result.cflags.split_whitespace() {
                line.push_str(tok);
                line.push(' ');
            }
        }
        if opts.libs {
            for tok in result.libs.split_whitespace() {
                line.push_str(tok);
                line.push(' ');
            }
        }
        out.push_str(&line);
        out.push('\n');
    }
    print!("{out}");
    ExitCode::SUCCESS
}

/// pkg-config's not-found diagnostic (three lines, stderr).
fn print_not_found(name: &str, required_by: &str) {
    eprintln!("Package {name} was not found in the pkg-config search path.");
    eprintln!("Perhaps you should add the directory containing `{name}.pc'");
    eprintln!("to the PKG_CONFIG_PATH environment variable");
    eprintln!("Package '{name}', required by '{required_by}', not found");
}

fn print_find_error(e: &ComponentError) {
    match e {
        ComponentError::PackageNotFound(name) => print_not_found(name, "virtual:world"),
        ComponentError::PackageNotFoundIn { name, required_by } => {
            print_not_found(name, required_by)
        }
        ComponentError::PackagesNotFound(list) => {
            // Upstream prints the search-path hint once (with the first
            // missing package) then one "required by" line per package.
            for (i, (name, by)) in list.iter().enumerate() {
                if i == 0 {
                    print_not_found(name, by);
                } else {
                    eprintln!("Package '{name}', required by '{by}', not found");
                }
            }
        }
        other => eprintln!("pkg-config: {other}"),
    }
}

fn print_resolve_error(e: &ComponentError) {
    print_find_error(e);
}
