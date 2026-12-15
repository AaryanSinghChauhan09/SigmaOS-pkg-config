//! Integration tests for SigmaOS-pkg-config.

use sigmaos_pkg_config_lib as pc;
use std::fs;
use std::path::PathBuf;

fn write_pc(dir: &std::path::Path, name: &str, body: &str) {
    fs::create_dir_all(dir).unwrap();
    fs::write(dir.join(format!("{name}.pc")), body).unwrap();
}

fn tmpdir() -> PathBuf {
    let d = std::env::temp_dir().join(format!(
        "sig-pkgconfig-test-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    fs::create_dir_all(&d).unwrap();
    d
}

#[test]
fn parses_basic_pc_fields() {
    let dir = tmpdir();
    write_pc(
        &dir,
        "foo",
        "prefix=/opt/foo\nlibdir=${prefix}/lib\n\
         Name: Foo\nVersion: 1.2.3\nDescription: test pkg\n\
         Cflags: -I${prefix}/include\nLibs: -L${libdir} -lfoo\n",
    );
    let p = pc::parse_pc(&dir.join("foo.pc")).unwrap();
    assert_eq!(p.name, "Foo");
    assert_eq!(p.version, "1.2.3");
    assert_eq!(p.expand(&p.cflags), "-I/opt/foo/include");
    assert_eq!(p.expand(&p.libs), "-L/opt/foo/lib -lfoo");
}

#[test]
fn expands_pcfiledir_and_comments() {
    let dir = tmpdir();
    write_pc(
        &dir,
        "bar",
        "# comment\nprefix=${pcfiledir}/root # trailing\n\
         Name: Bar\nVersion: 0.1\nLibs: -L${prefix}/lib -lbar\n",
    );
    let p = pc::parse_pc(&dir.join("bar.pc")).unwrap();
    let expected = format!("-L{}/root/lib -lbar", dir.display());
    assert_eq!(p.expand(&p.libs), expected);
}

#[test]
fn finds_package_on_search_path() {
    let dir = tmpdir();
    write_pc(&dir, "baz", "Name: Baz\nVersion: 2.0\nLibs: -lbaz\n");
    let path = vec![dir.clone()];
    let p = pc::find_pc("baz", &path).unwrap();
    assert_eq!(p.name, "Baz");
    assert!(pc::find_pc("nonexistent", &path).is_err());
}

#[test]
fn resolves_requires_recursively() {
    let dir = tmpdir();
    write_pc(
        &dir,
        "base",
        "Name: base\nVersion: 1.0\nLibs: -lbase\nCflags: -I/opt/base/inc\n",
    );
    write_pc(
        &dir,
        "mid",
        "Name: mid\nVersion: 1.0\nRequires: base\nLibs: -lmid\nCflags: -I/opt/mid/inc\n",
    );
    write_pc(
        &dir,
        "top",
        "Name: top\nVersion: 1.0\nRequires: mid\nLibs: -ltop\nCflags: -I/opt/top/inc\n",
    );
    let path = vec![dir];
    let r = pc::resolve(&["top".to_string()], &path, false).unwrap();
    // dependents before dependencies (linker order): -ltop precedes -lbase
    assert!(r.libs.find("-ltop").unwrap() < r.libs.find("-lbase").unwrap());
    assert!(r.cflags.contains("-I/opt/base/inc"));
    assert!(r.cflags.contains("-I/opt/top/inc"));
    assert_eq!(r.modversions, vec!["1.0"]);
    assert_eq!(r.packages, vec!["top", "mid", "base"]);
}

#[test]
fn static_mode_includes_private() {
    let dir = tmpdir();
    write_pc(
        &dir,
        "s",
        "Name: s\nVersion: 1.0\nLibs: -ls\nLibs.private: -lpriv\nRequires.private: dep\n",
    );
    write_pc(&dir, "dep", "Name: dep\nVersion: 1.0\nLibs: -ldep\n");
    let path = vec![dir];
    let dyn_r = pc::resolve(&["s".to_string()], &path, false).unwrap();
    assert!(!dyn_r.libs.contains("-lpriv"));
    assert!(!dyn_r.libs.contains("-ldep"));
    let stat_r = pc::resolve(&["s".to_string()], &path, true).unwrap();
    assert!(stat_r.libs.contains("-lpriv"));
    assert!(stat_r.libs.contains("-ldep"));
}

#[test]
fn version_compare_and_constraints() {
    assert_eq!(pc::compare_versions("1.2", "1.10"), -1);
    assert_eq!(pc::compare_versions("1.10", "1.2"), 1);
    assert_eq!(pc::compare_versions("2.0", "2.0"), 0);
    assert!(pc::version_satisfies(">=", "1.0", "1.2"));
    assert!(!pc::version_satisfies("=", "1.0", "1.2"));
    assert!(!pc::version_satisfies("<", "2.0", "10.0"));
}

#[test]
fn system_dirs_filtered() {
    let dir = tmpdir();
    write_pc(
        &dir,
        "sys",
        "Name: sys\nVersion: 1.0\n\
         Libs: -L/usr/lib -L/opt/sys/lib -lsys /usr/lib/x86_64-linux-gnu/libz.so\n\
         Cflags: -I/usr/include -I/opt/sys/include\n",
    );
    let path = vec![dir];
    let r = pc::resolve(&["sys".to_string()], &path, false).unwrap();
    // -L/usr/lib is a system dir (exact match); the bare .so path and
    // /opt dir are kept, matching upstream pkg-config.
    assert!(!r.libs.split_whitespace().any(|t| t == "-L/usr/lib"));
    assert!(r.libs.contains("-L/opt/sys/lib"));
    assert!(r.libs.contains("-lsys"));
    assert!(r.libs.contains("/usr/lib/x86_64-linux-gnu/libz.so"));
    assert!(!r.cflags.split_whitespace().any(|t| t == "-I/usr/include"));
    assert!(r.cflags.contains("-I/opt/sys/include"));
}

#[test]
fn missing_package_errors() {
    let dir = tmpdir();
    let path = vec![dir];
    let e = pc::resolve(&["ghost".to_string()], &path, false).unwrap_err();
    assert!(matches!(e, pc::ComponentError::PackagesNotFound(_)));
}

#[test]
fn version_constraint_in_requires_enforced() {
    let dir = tmpdir();
    write_pc(
        &dir,
        "need",
        "Name: need\nVersion: 1.0\nRequires: base >= 2.0\n",
    );
    write_pc(&dir, "base", "Name: base\nVersion: 1.5\n");
    let path = vec![dir];
    let e = pc::resolve(&["need".to_string()], &path, false).unwrap_err();
    assert!(matches!(e, pc::ComponentError::VersionMismatch(_)));
}
