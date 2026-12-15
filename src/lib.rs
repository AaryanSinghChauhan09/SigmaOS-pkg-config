//! SigmaOS-pkg-config — pkg-config-compatible `.pc` file query tool.
//!
//! Implements the pkg-config interface: parse `Name.pc` files, expand
//! `${variable}` references (including `pcfiledir`), resolve `Requires`
//! recursively, and emit `--cflags`, `--libs`, `--modversion`, `--exists`,
//! `--variable`, and version-comparison flags.
//!
//! Part of the SigmaOS multi-repository component ecosystem. This crate
//! declares its interface in `COMPONENT.toml` (`provides` / `depends_on`).

#![forbid(unsafe_code)]
#![warn(missing_docs)]

use std::collections::{BTreeMap, BTreeSet, HashMap, VecDeque};
use std::fs;
use std::path::{Path, PathBuf};

/// Errors raised by this component.
#[derive(Debug, thiserror::Error)]
pub enum ComponentError {
    /// I/O or parse failure while reading a `.pc` file.
    #[error("{path}: {source}")]
    Io {
        /// File that failed.
        path: String,
        /// Underlying error.
        source: std::io::Error,
    },
    /// A requested package is not installed / not found on the search path.
    #[error("Package {0} was not found in the pkg-config search path.")]
    PackageNotFound(String),
    /// A package lookup failed inside dependency resolution; `required_by`
    /// names the depender (`virtual:world` for command-line roots).
    #[error("Package '{name}' was not found (required by '{required_by}')")]
    PackageNotFoundIn {
        /// Missing package name.
        name: String,
        /// Package that required it, or `virtual:world`.
        required_by: String,
    },
    /// Multiple packages could not be found; each entry is
    /// `(name, required_by)` in discovery order.
    #[error("packages not found")]
    PackagesNotFound(Vec<(String, String)>),
    /// A `Requires`/`Conflicts` dependency is missing.
    #[error("Package '{0}' requires '{1}', but it could not be found")]
    MissingDependency(String, String),
    /// A version constraint failed.
    #[error("Version mismatch: {0}")]
    VersionMismatch(String),
    /// Invalid command-line usage.
    #[error("{0}")]
    Usage(String),
}

/// Result alias for component operations.
pub type ComponentResult<T> = Result<T, ComponentError>;

/// `--define-variable=VAR=VALUE` overrides, applied to every parsed `.pc`.
static VARIABLE_OVERRIDES: std::sync::OnceLock<std::sync::Mutex<BTreeMap<String, String>>> =
    std::sync::OnceLock::new();

fn overrides() -> &'static std::sync::Mutex<BTreeMap<String, String>> {
    VARIABLE_OVERRIDES.get_or_init(|| std::sync::Mutex::new(BTreeMap::new()))
}

/// Set a `--define-variable` override (applies to subsequently parsed
/// `.pc` files; real pkg-config applies to all files in the invocation).
pub fn set_variable_override(var: &str, value: &str) {
    if let Ok(mut m) = overrides().lock() {
        m.insert(var.to_string(), value.to_string());
    }
}

fn override_value(var: &str) -> Option<String> {
    overrides().lock().ok()?.get(var).cloned()
}

/// A parsed `.pc` file.
#[derive(Debug, Clone, Default)]
pub struct PcFile {
    /// `Name` field.
    pub name: String,
    /// `Version` field.
    pub version: String,
    /// `Description` field.
    pub description: String,
    /// `Requires` (public) dependencies, `name` or `name op version`.
    pub requires: Vec<String>,
    /// `Requires.private` dependencies.
    pub requires_private: Vec<String>,
    /// `Conflicts` entries.
    pub conflicts: Vec<String>,
    /// `Cflags`.
    pub cflags: String,
    /// `Cflags.private` (used only under `--static`).
    pub cflags_private: String,
    /// `Libs`.
    pub libs: String,
    /// `Libs.private`.
    pub libs_private: String,
    /// All variables (`prefix`, `libdir`, `pcfiledir`, custom, ...).
    pub variables: BTreeMap<String, String>,
    /// Directory containing the `.pc` file (for `pcfiledir`).
    pub pcfiledir: PathBuf,
}

impl PcFile {
    /// Expand `${var}` / `$var` references in `text` using this file's
    /// variables plus `pcfiledir`. Unknown variables expand to empty.
    pub fn expand(&self, text: &str) -> String {
        let mut out = String::with_capacity(text.len());
        let b = text.as_bytes();
        let mut i = 0;
        while i < b.len() {
            if b[i] == b'$' {
                if i + 1 < b.len() && b[i + 1] == b'{' {
                    if let Some(end) = text[i + 2..].find('}').map(|e| e + i + 2) {
                        let var = &text[i + 2..end];
                        if let Some(v) = override_value(var) {
                            out.push_str(&v);
                        } else if var == "pcfiledir" {
                            out.push_str(&self.pcfiledir.to_string_lossy());
                        } else if let Some(v) = self.variables.get(var) {
                            out.push_str(v);
                        }
                        i = end + 1;
                        continue;
                    }
                } else {
                    // $var (shell-style bare variable).
                    let mut j = i + 1;
                    while j < b.len() && (b[j].is_ascii_alphanumeric() || b[j] == b'_') {
                        j += 1;
                    }
                    if j > i + 1 {
                        let var = &text[i + 1..j];
                        if let Some(v) = override_value(var) {
                            out.push_str(&v);
                        } else if let Some(v) = self.variables.get(var) {
                            out.push_str(v);
                        }
                        i = j;
                        continue;
                    }
                }
            }
            out.push(b[i] as char);
            i += 1;
        }
        out
    }
}

/// Strip comments and join backslash continuations from raw `.pc` text.
fn preprocess(text: &str) -> String {
    let mut logical = String::with_capacity(text.len());
    let mut pending = String::new();
    for raw in text.lines() {
        // Strip comments: `#` starts a comment unless inside quotes.
        let mut line = String::with_capacity(raw.len());
        let mut quoted = false;
        for ch in raw.chars() {
            match ch {
                '"' => {
                    quoted = !quoted;
                    line.push(ch);
                }
                '#' if !quoted => break,
                _ => line.push(ch),
            }
        }
        let trimmed = line.trim_end();
        if let Some(stripped) = trimmed.strip_suffix('\\') {
            pending.push_str(stripped);
            pending.push(' ');
            continue;
        }
        pending.push_str(trimmed);
        logical.push_str(&pending);
        logical.push('\n');
        pending.clear();
    }
    if !pending.is_empty() {
        logical.push_str(&pending);
        logical.push('\n');
    }
    logical
}

/// Parse a `.pc` file from disk.
pub fn parse_pc(path: &Path) -> ComponentResult<PcFile> {
    let text = fs::read_to_string(path).map_err(|e| ComponentError::Io {
        path: path.display().to_string(),
        source: e,
    })?;
    let pcfiledir = path
        .parent()
        .map(Path::to_path_buf)
        .unwrap_or_else(|| PathBuf::from("."));
    let mut pc = PcFile {
        pcfiledir,
        ..PcFile::default()
    };
    let logical = preprocess(&text);

    // First pass: raw key/value pairs (variables needed before expansion).
    let mut raw_vars: Vec<(String, String)> = Vec::new();
    for line in logical.lines() {
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        // Fields use `Key: value`; variables use `name=value`. Whichever
        // separator comes first decides the line kind.
        let colon = line.find(':');
        let eq = line.find('=');
        match (colon, eq) {
            (Some(c), Some(e)) if e < c => {
                raw_vars.push((
                    line[..e].trim().to_string(),
                    line[e + 1..].trim().to_string(),
                ));
            }
            (Some(c), _) => {
                raw_vars.push((
                    line[..c].trim().to_string(),
                    line[c + 1..].trim().to_string(),
                ));
            }
            (None, Some(e)) => {
                raw_vars.push((
                    line[..e].trim().to_string(),
                    line[e + 1..].trim().to_string(),
                ));
            }
            (None, None) => {}
        }
    }

    // Install variables in file order so later vars can reference earlier ones.
    for (k, v) in &raw_vars {
        if is_variable_key(k) {
            pc.variables.insert(k.clone(), pc.expand(v));
        }
    }
    // `pcfiledir` is available to all expansions and `--variable`.
    let pcfiledir_str = pc.pcfiledir.to_string_lossy().into_owned();
    for v in pc.variables.values_mut() {
        *v = v.replace("${pcfiledir}", &pcfiledir_str);
    }
    pc.variables.insert("pcfiledir".to_string(), pcfiledir_str);

    // Second pass: known fields.
    for (k, v) in &raw_vars {
        let val = pc.expand(v);
        match k.as_str() {
            "Name" => pc.name = val,
            "Version" => pc.version = val,
            "Description" => pc.description = val,
            "Requires" => pc.requires = split_deps(&val),
            "Requires.private" => pc.requires_private = split_deps(&val),
            "Conflicts" => pc.conflicts = split_deps(&val),
            "Cflags" => pc.cflags = val,
            "Cflags.private" => pc.cflags_private = val,
            "Libs" => pc.libs = val,
            "Libs.private" => pc.libs_private = val,
            _ => {}
        }
    }
    Ok(pc)
}

fn is_variable_key(k: &str) -> bool {
    !k.is_empty()
        && k.chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-' || c == '.')
        && !matches!(
            k,
            "Name"
                | "Version"
                | "Description"
                | "Requires"
                | "Requires.private"
                | "Conflicts"
                | "Cflags"
                | "Cflags.private"
                | "Libs"
                | "Libs.private"
        )
}

/// Split a `Requires`-style field into dependency specs.
///
/// Entries are comma-separated; within an entry, tokens are
/// `name [op version]` triples, so space-separated names (as shipped by
/// e.g. Debian's openssl.pc: `Requires: libssl libcrypto`) also work.
fn split_deps(s: &str) -> Vec<String> {
    const OPS: &[&str] = &["!=", "<=", ">=", "=<", "=>", "=", "<", ">"];
    let mut out = Vec::new();
    for comma_part in s.split(',') {
        let toks: Vec<&str> = comma_part.split_whitespace().collect();
        let mut i = 0;
        while i < toks.len() {
            let name = toks[i];
            i += 1;
            if i + 1 < toks.len() && OPS.contains(&toks[i]) {
                // name op version — emit as one spec
                out.push(format!("{} {} {}", name, toks[i], toks[i + 1]));
                i += 2;
            } else {
                out.push(name.to_string());
            }
        }
    }
    out.retain(|d| !d.is_empty());
    out
}

/// Expand `*`/`?` wildcards in a path (pkg-config supports e.g.
/// `/usr/lib/*/pkgconfig`). Literal prefixes must exist; a missing
/// directory simply yields no matches.
pub fn glob_component(pattern: &str) -> ComponentResult<Vec<PathBuf>> {
    let comps: Vec<String> = Path::new(pattern)
        .iter()
        .map(|c| c.to_string_lossy().into_owned())
        .collect();
    let mut out = Vec::new();
    glob_walk(PathBuf::new(), &comps, &mut out)?;
    Ok(out)
}

fn glob_walk(prefix: PathBuf, comps: &[String], out: &mut Vec<PathBuf>) -> ComponentResult<()> {
    if comps.is_empty() {
        out.push(prefix);
        return Ok(());
    }
    let comp = &comps[0];
    if comp.contains('*') || comp.contains('?') {
        let rd = match fs::read_dir(&prefix) {
            Ok(rd) => rd,
            Err(_) => return Ok(()), // no such dir -> no matches
        };
        for ent in rd.flatten() {
            let name = ent.file_name().to_string_lossy().into_owned();
            if glob_match(comp, &name) {
                let mut p = prefix.clone();
                p.push(ent.file_name());
                glob_walk(p, &comps[1..], out)?;
            }
        }
        Ok(())
    } else {
        let mut p = prefix;
        p.push(comp);
        glob_walk(p, &comps[1..], out)
    }
}

fn glob_match(pat: &str, name: &str) -> bool {
    // Simple glob: `*` (any seq), `?` (one char). No character classes.
    fn m(p: &[u8], s: &[u8]) -> bool {
        if p.is_empty() {
            return s.is_empty();
        }
        match p[0] {
            b'*' => (0..=s.len()).any(|i| m(&p[1..], &s[i..])),
            b'?' => !s.is_empty() && m(&p[1..], &s[1..]),
            c => !s.is_empty() && s[0] == c && m(&p[1..], &s[1..]),
        }
    }
    m(pat.as_bytes(), name.as_bytes())
}

/// Directories searched for `.pc` files, in order.
/// `PKG_CONFIG_PATH` entries first (if set), then `PKG_CONFIG_LIBDIR`,
/// then the compiled-in defaults.
pub fn default_search_path(env_path: Option<&str>, env_libdir: Option<&str>) -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    if let Some(p) = env_path {
        for d in p.split(':').filter(|d| !d.is_empty()) {
            dirs.push(PathBuf::from(d));
        }
    }
    if let Some(p) = env_libdir {
        for d in p.split(':').filter(|d| !d.is_empty()) {
            dirs.push(PathBuf::from(d));
        }
    }
    if dirs.is_empty() {
        dirs.push(PathBuf::from("/usr/local/lib/pkgconfig"));
        dirs.push(PathBuf::from("/usr/lib/pkgconfig"));
        dirs.push(PathBuf::from("/usr/lib/x86_64-linux-gnu/pkgconfig"));
        dirs.push(PathBuf::from("/usr/share/pkgconfig"));
    }
    dirs
}

/// Locate `name.pc` on the search path.
pub fn find_pc(name: &str, search_path: &[PathBuf]) -> ComponentResult<PcFile> {
    for dir in search_path {
        let mut candidates = Vec::new();
        if let Ok(expanded) = glob_component(&dir.join(format!("{name}.pc")).to_string_lossy()) {
            candidates.extend(expanded);
        }
        for cand in candidates {
            if cand.is_file() {
                return parse_pc(&cand);
            }
        }
    }
    Err(ComponentError::PackageNotFound(name.to_string()))
}

/// Parse a dependency spec `name`, `name >= 1.2`, `name = 1.0`, `name <= 2`.
#[derive(Debug, Clone, PartialEq)]
pub struct DepSpec {
    /// Package name.
    pub name: String,
    /// Optional operator.
    pub op: Option<String>,
    /// Optional version.
    pub version: Option<String>,
}

/// Parse one dependency spec.
pub fn parse_dep(spec: &str) -> DepSpec {
    let toks: Vec<&str> = spec.split_whitespace().collect();
    DepSpec {
        name: toks.first().unwrap_or(&"").to_string(),
        op: toks.get(1).map(|s| s.to_string()),
        version: toks.get(2).map(|s| s.to_string()),
    }
}

/// Compare two version strings the pkg-config way: numeric segments
/// compare numerically, everything else lexically. Returns -1/0/1.
pub fn compare_versions(a: &str, b: &str) -> i32 {
    fn segs(v: &str) -> Vec<String> {
        v.split(|c: char| !(c.is_ascii_alphanumeric() || c == '.'))
            .filter(|s| !s.is_empty())
            .flat_map(|s| {
                // split letter/digit boundaries: "1.2a" -> ["1","2","a"] handled below
                let mut parts = Vec::new();
                let mut cur = String::new();
                let mut prev_digit: Option<bool> = None;
                for ch in s.chars() {
                    let dig = ch.is_ascii_digit();
                    if let Some(p) = prev_digit {
                        if p != dig {
                            parts.push(std::mem::take(&mut cur));
                        }
                    }
                    cur.push(ch);
                    prev_digit = Some(dig);
                }
                if !cur.is_empty() {
                    parts.push(cur);
                }
                parts
            })
            .collect()
    }
    let (sa, sb) = (segs(a), segs(b));
    for i in 0..sa.len().max(sb.len()) {
        let (x, y) = (
            sa.get(i).map(String::as_str).unwrap_or(""),
            sb.get(i).map(String::as_str).unwrap_or(""),
        );
        let xd = x
            .chars()
            .next()
            .map(|c| c.is_ascii_digit())
            .unwrap_or(false);
        let yd = y
            .chars()
            .next()
            .map(|c| c.is_ascii_digit())
            .unwrap_or(false);
        let ord = if xd && yd {
            match (x.parse::<u128>(), y.parse::<u128>()) {
                (Ok(nx), Ok(ny)) => nx.cmp(&ny),
                _ => x.cmp(y),
            }
        } else {
            x.cmp(y)
        };
        if ord != std::cmp::Ordering::Equal {
            return match ord {
                std::cmp::Ordering::Less => -1,
                std::cmp::Ordering::Greater => 1,
                _ => 0,
            };
        }
    }
    0
}

/// Does `version` satisfy `op constraint`?
pub fn version_satisfies(op: &str, constraint: &str, version: &str) -> bool {
    let c = compare_versions(version, constraint);
    match op {
        "=" => c == 0,
        "!=" => c != 0,
        ">=" | "=>" => c >= 0,
        "<=" | "=<" => c <= 0,
        ">" => c > 0,
        "<" => c < 0,
        _ => false,
    }
}

/// Result of resolving a package query.
#[derive(Debug, Default)]
pub struct ResolveResult {
    /// Combined, ordered, deduplicated `Cflags` tokens (space-separated).
    pub cflags: String,
    /// Combined `Libs` tokens.
    pub libs: String,
    /// Package versions in request order.
    pub modversions: Vec<String>,
    /// All packages pulled in (including dependencies).
    pub packages: Vec<String>,
    /// `Requires` entries of the requested packages, in request order
    /// (for `--print-requires`).
    pub requires_public: Vec<String>,
    /// `Requires.private` entries of the requested packages, in request
    /// order (for `--print-requires-private`).
    pub requires_private: Vec<String>,
}

/// Collect the dependency closure of `roots` (public requires for
/// `--libs/--cflags`; private requires are added only for `--static`).
pub fn resolve(
    roots: &[String],
    search_path: &[PathBuf],
    static_mode: bool,
) -> ComponentResult<ResolveResult> {
    let mut seen: BTreeSet<String> = BTreeSet::new();
    // (lookup name, parsed file) — lookup name is the `.pc` filename stem,
    // which is what callers request; `Name:` inside the file may differ.
    let mut order: Vec<(String, PcFile)> = Vec::new();
    // (dependency spec, requirer) — requirer is "virtual:world" for roots.
    let mut queue: VecDeque<(String, String)> = roots
        .iter()
        .map(|r| (r.clone(), "virtual:world".to_string()))
        .collect();
    let root_names: BTreeSet<String> = roots.iter().map(|r| parse_dep(r).name).collect();
    let mut found_names: BTreeSet<String> = BTreeSet::new();
    let mut result_req_public: Vec<String> = Vec::new();
    let mut result_req_private: Vec<String> = Vec::new();
    // pkg-config collects every missing package instead of aborting on
    // the first; discovery order is BFS (roots first, request order).
    let mut missing: Vec<(String, String)> = Vec::new();

    while let Some((spec_str, requirer)) = queue.pop_front() {
        let spec = parse_dep(&spec_str);
        if spec.name.is_empty() {
            continue;
        }
        if !seen.insert(spec.name.clone()) {
            continue;
        }
        let pc = match find_pc(&spec.name, search_path) {
            Ok(pc) => pc,
            Err(ComponentError::PackageNotFound(name)) => {
                missing.push((name, requirer.clone()));
                continue;
            }
            Err(other) => return Err(other),
        };
        found_names.insert(spec.name.clone());
        // Version constraint check.
        if let (Some(op), Some(ver)) = (&spec.op, &spec.version) {
            if !version_satisfies(op, ver, &pc.version) {
                return Err(ComponentError::VersionMismatch(format!(
                    "{} {} {} (have {})",
                    spec.name, op, ver, pc.version
                )));
            }
        }
        // Enqueue dependencies; the requirer is this package's `Name:`.
        let requirer_name = if pc.name.is_empty() {
            spec.name.clone()
        } else {
            pc.name.clone()
        };
        // Both Requires and Requires.private are enqueued: private deps
        // contribute Cflags always and Libs only under --static (their
        // libs are folded into the requirer's private tail).
        let mut deps = pc.requires.clone();
        deps.extend(pc.requires_private.clone());
        for d in deps {
            let ds = parse_dep(&d);
            if !seen.contains(&ds.name) {
                queue.push_back((d, requirer_name.clone()));
            }
        }
        if root_names.contains(&spec.name) {
            // --print-requires[ -private] echo the requested packages'
            // own dependency fields, in request order.
            result_req_public.extend(pc.requires.iter().cloned());
            result_req_private.extend(pc.requires_private.iter().cloned());
        }
        order.push((spec.name.clone(), pc));
    }

    // Roots skipped via the seen-set were already resolved (or recorded
    // missing) under their dependency edge; any root never reached is
    // reported against virtual:world.
    for n in &root_names {
        if !found_names.contains(n) && !missing.iter().any(|(m, _)| m == n) {
            missing.push((n.clone(), "virtual:world".to_string()));
        }
    }
    if !missing.is_empty() {
        return Err(ComponentError::PackagesNotFound(missing));
    }

    let mut result = ResolveResult::default();
    // --modversion reports only the requested packages, in request order.
    for (lookup, pc) in &order {
        if root_names.contains(lookup) {
            result.modversions.push(pc.version.clone());
        }
    }
    result.packages.extend(order.iter().map(|(n, _)| n.clone()));

    // Package lookup table and public-reachability set: packages
    // reachable from the roots through public `Requires` edges only.
    // Requires.private deps are visited (for Cflags and private tails)
    // but their Libs count only inside a requirer's private tail.
    let mut by_name: HashMap<String, &PcFile> = HashMap::new();
    for (n, pc) in &order {
        by_name.insert(n.clone(), pc);
    }
    let mut public_names: BTreeSet<String> = BTreeSet::new();
    {
        let mut stack: Vec<String> = root_names.iter().cloned().collect();
        while let Some(n) = stack.pop() {
            if !public_names.insert(n.clone()) {
                continue;
            }
            if let Some(pc) = by_name.get(&n) {
                for d in &pc.requires {
                    let dn = parse_dep(d).name;
                    if !dn.is_empty() && by_name.contains_key(&dn) {
                        stack.push(dn);
                    }
                }
            }
        }
    }

    // `private_section(pc)` = Libs.private + contributions of its
    // Requires.private deps (public deps contribute their private
    // section; private-only deps contribute their full tail).
    // `private_tail(name)` = Libs + Libs.private + recursive dep tails.
    // Neither dedups — upstream emits private fragments verbatim, which
    // is why e.g. libcrypto's "-ldl -pthread" can appear twice.
    fn private_section(
        pc: &PcFile,
        by_name: &HashMap<String, &PcFile>,
        public: &BTreeSet<String>,
        search_path: &[PathBuf],
        stack: &mut Vec<String>,
    ) -> ComponentResult<String> {
        let mut out = filter_system_dirs(&pc.expand(&pc.libs_private), false);
        for d in &pc.requires_private {
            let dn = parse_dep(d).name;
            if dn.is_empty() {
                continue;
            }
            if public.contains(&dn) {
                if let Some(dep_pc) = by_name.get(&dn) {
                    let s = private_section(dep_pc, by_name, public, search_path, stack)?;
                    if !s.is_empty() {
                        if !out.is_empty() {
                            out.push(' ');
                        }
                        out.push_str(&s);
                    }
                }
            } else if !stack.contains(&dn) {
                stack.push(dn.clone());
                let dep_pc = find_pc(&dn, search_path).map_err(|e| match e {
                    ComponentError::PackageNotFound(name) => ComponentError::PackageNotFoundIn {
                        name,
                        required_by: pc.name.clone(),
                    },
                    other => other,
                })?;
                let s = private_tail(&dep_pc, by_name, public, search_path, stack)?;
                stack.pop();
                if !s.is_empty() {
                    if !out.is_empty() {
                        out.push(' ');
                    }
                    out.push_str(&s);
                }
            }
        }
        Ok(out)
    }

    fn private_tail(
        pc: &PcFile,
        by_name: &HashMap<String, &PcFile>,
        public: &BTreeSet<String>,
        search_path: &[PathBuf],
        stack: &mut Vec<String>,
    ) -> ComponentResult<String> {
        let mut out = filter_system_dirs(&pc.expand(&pc.libs), false);
        let privs = private_section(pc, by_name, public, search_path, stack)?;
        if !privs.is_empty() {
            if !out.is_empty() {
                out.push(' ');
            }
            out.push_str(&privs);
        }
        // A privately-reached package's public Requires are also needed
        // for static linking: publicly reachable ones contribute only
        // their private section, private-only ones their full tail.
        for d in &pc.requires {
            let dn = parse_dep(d).name;
            if dn.is_empty() || stack.contains(&dn) {
                continue;
            }
            let piece = if public.contains(&dn) {
                by_name
                    .get(&dn)
                    .map(|dep_pc| private_section(dep_pc, by_name, public, search_path, stack))
                    .transpose()?
                    .unwrap_or_default()
            } else {
                stack.push(dn.clone());
                let dep_pc = find_pc(&dn, search_path).map_err(|e| match e {
                    ComponentError::PackageNotFound(name) => ComponentError::PackageNotFoundIn {
                        name,
                        required_by: pc.name.clone(),
                    },
                    other => other,
                })?;
                let s = private_tail(&dep_pc, by_name, public, search_path, stack)?;
                stack.pop();
                s
            };
            if !piece.is_empty() {
                if !out.is_empty() {
                    out.push(' ');
                }
                out.push_str(&piece);
            }
        }
        Ok(out)
    }

    // Cflags: every visited package contributes its public Cflags
    // (Requires.private deps included); under --static a second pass
    // adds each package's Cflags.private.
    for (_, pc) in order.iter() {
        let cflags = filter_system_dirs(&pc.expand(&pc.cflags), true);
        append_dedup(&mut result.cflags, &cflags);
    }
    if static_mode {
        for (_, pc) in order.iter() {
            let cpriv = filter_system_dirs(&pc.expand(&pc.cflags_private), true);
            append_dedup(&mut result.cflags, &cpriv);
        }
    }

    // Libs: only publicly reachable packages emit their Libs; each also
    // emits its private tail (Libs.private + Requires.private
    // contributions) immediately after, matching upstream --static
    // ordering. Non-static emits Libs only.
    for (n, pc) in order.iter() {
        if !public_names.contains(n) {
            continue;
        }
        let libs = filter_system_dirs(&pc.expand(&pc.libs), false);
        append_dedup(&mut result.libs, &libs);
        if static_mode {
            let mut stack = vec![n.clone()];
            let tail = private_section(pc, &by_name, &public_names, search_path, &mut stack)?;
            if !tail.is_empty() {
                if !result.libs.is_empty() {
                    result.libs.push(' ');
                }
                result.libs.push_str(&tail);
            }
        }
    }
    result.requires_public = result_req_public;
    result.requires_private = result_req_private;
    Ok(result)
}

/// Remove flags pointing at system default dirs (like pkg-config does
/// unless `--define-variable` overrides): `-I/usr/include`, `-L/usr/lib`,
/// `/usr/lib/x86_64-linux-gnu`, etc.
fn filter_system_dirs(flags: &str, is_cflags: bool) -> String {
    // Debian multiarch pkg-config system paths, matched exactly (a
    // trailing slash or subdirectory does NOT count as system).
    const SYSTEM_INCLUDE: &[&str] = &["/usr/include"];
    const SYSTEM_LIB: &[&str] = &[
        "/lib",
        "/usr/lib",
        "/lib/x86_64-linux-gnu",
        "/usr/lib/x86_64-linux-gnu",
        "/lib32",
        "/usr/lib32",
    ];
    let system = if is_cflags {
        SYSTEM_INCLUDE
    } else {
        SYSTEM_LIB
    };
    flags
        .split_whitespace()
        .filter(|tok| {
            let (prefix, val) = if let Some(v) = tok.strip_prefix("-I") {
                (true, v)
            } else if let Some(v) = tok.strip_prefix("-L") {
                (false, v)
            } else if tok.starts_with('/') {
                // bare library path in Libs
                (false, *tok)
            } else {
                return true; // -lfoo, -Wl,..., -pthread etc.
            };
            if is_cflags && !prefix {
                return true;
            }
            if !is_cflags && prefix {
                return true;
            }
            // Exact match only — subdirectories and trailing slashes
            // are kept, matching upstream pkg-config.
            !system.contains(&val)
        })
        .collect::<Vec<_>>()
        .join(" ")
}

fn append_dedup(dst: &mut String, src: &str) {
    if src.is_empty() {
        return;
    }
    let mut existing: BTreeSet<String> = dst.split_whitespace().map(str::to_string).collect();
    for tok in src.split_whitespace() {
        if existing.insert(tok.to_string()) {
            if !dst.is_empty() {
                dst.push(' ');
            }
            dst.push_str(tok);
        }
    }
}
