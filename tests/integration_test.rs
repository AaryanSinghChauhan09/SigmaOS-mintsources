//! Integration tests for `sigmaos-mintsources`: deb822/.list parsing,
//! validation rules, store add/list/remove lifecycle, and the CLI.

use sigmaos_mintsources_lib::{
    parse_deb822_stanza, parse_list_line, parse_sources_text, validate_stanza, SourceStanza,
    SourcesStore,
};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

// ---------- helpers ----------

fn bin() -> PathBuf {
    std::env::var_os("CARGO_BIN_EXE_sigmaos_mintsources")
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("target/debug/sigmaos_mintsources")
        })
}

fn run(args: &[&str]) -> Output {
    Command::new(bin()).args(args).output().unwrap()
}

fn out_str(o: &Output) -> String {
    String::from_utf8_lossy(&o.stdout).into_owned()
}

fn err_str(o: &Output) -> String {
    String::from_utf8_lossy(&o.stderr).into_owned()
}

fn stanza() -> SourceStanza {
    SourceStanza {
        types: vec!["deb".to_string()],
        uris: vec!["https://deb.debian.org/debian".to_string()],
        suites: vec!["trixie".to_string(), "trixie-updates".to_string()],
        components: vec!["main".to_string(), "contrib".to_string()],
        options: Default::default(),
    }
}

// ---------- parser unit coverage ----------

#[test]
fn parses_deb822_stanza_with_continuation_and_options() {
    // Arrange
    let raw = "Types: deb deb-src\nURIs: https://a https://b\nSuites: trixie\n \
               trixie-updates\nComponents: main contrib\nSigned-By: /etc/apt/key.gpg\n\n";

    // Act
    let s = parse_deb822_stanza(raw).unwrap();

    // Assert
    assert_eq!(s.types, vec!["deb", "deb-src"]);
    assert_eq!(s.uris, vec!["https://a", "https://b"]);
    assert_eq!(s.suites, vec!["trixie", "trixie-updates"]);
    assert_eq!(s.components, vec!["main", "contrib"]);
    assert_eq!(s.options["Signed-By"], "/etc/apt/key.gpg");
}

#[test]
fn parses_legacy_list_line_with_options() {
    // Arrange / Act
    let s = parse_list_line(
        "deb [arch=amd64 signed-by=/k.gpg] http://mirror trixie main contrib non-free",
    )
    .unwrap();

    // Assert
    assert_eq!(s.types, vec!["deb"]);
    assert_eq!(s.uris, vec!["http://mirror"]);
    assert_eq!(s.suites, vec!["trixie"]);
    assert_eq!(s.components, vec!["main", "contrib", "non-free"]);
    assert_eq!(s.options["arch"], "amd64");
    assert_eq!(s.options["signed-by"], "/k.gpg");
}

#[test]
fn deb822_round_trip_is_stable() {
    // Arrange
    let s = stanza();

    // Act
    let text = s.to_deb822();
    let reparsed = parse_sources_text("x.sources", &text).unwrap();

    // Assert
    assert_eq!(reparsed, vec![s]);
}

#[test]
fn list_round_trip_preserves_entries() {
    // Arrange
    let s = stanza();
    let lines = s.to_list_lines();

    // Act — one line per uri×suite pair.
    let parsed: Vec<SourceStanza> = lines.iter().map(|l| parse_list_line(l).unwrap()).collect();

    // Assert — 1 uri × 2 suites = 2 lines.
    assert_eq!(parsed.len(), 2);
    assert_eq!(parsed[0].suites, vec!["trixie"]);
    assert_eq!(parsed[1].suites, vec!["trixie-updates"]);
}

#[test]
fn malformed_deb822_line_fails() {
    // Arrange / Act
    let r = parse_deb822_stanza("this is not deb822\n");

    // Assert
    assert!(r.is_err());
}

#[test]
fn bad_list_line_fails() {
    // Arrange / Act
    let r = parse_list_line("not-a-source-line");

    // Assert
    assert!(r.is_err());
}

// ---------- validation ----------

#[test]
fn validate_accepts_flat_repo_without_components() {
    // Arrange
    let s = SourceStanza {
        types: vec!["deb".into()],
        uris: vec!["https://x".into()],
        suites: vec![".".into()],
        components: vec![],
        options: Default::default(),
    };

    // Act / Assert
    assert!(validate_stanza("f.sources", &s).is_ok());
}

#[test]
fn validate_rejects_bad_scheme_and_missing_components() {
    // Arrange
    let mut s = stanza();
    s.uris = vec!["gopher://x".into()];
    s.components = vec![];

    // Act / Assert — first failure wins (URI scheme).
    let err = validate_stanza("f.sources", &s).unwrap_err();
    assert!(err.to_string().contains("URI scheme"));
}

#[test]
fn validate_rejects_unknown_type() {
    // Arrange
    let mut s = stanza();
    s.types = vec!["rpm".into()];

    // Act / Assert
    assert!(validate_stanza("f.sources", &s).is_err());
}

// ---------- store ----------

#[test]
fn store_add_list_remove_lifecycle() {
    // Arrange
    let dir = tempfile::tempdir().unwrap();
    let store = SourcesStore::new(dir.path());

    // Act — add two stanzas across two files.
    store.add("debian.sources", &stanza()).unwrap();
    let mut other = stanza();
    other.uris = vec!["https://deb.debian.org/debian-security".into()];
    other.suites = vec!["trixie-security".into()];
    store.add("security.sources", &other).unwrap();

    // Assert — both listed with provenance.
    let all = store.list().unwrap();
    assert_eq!(all.len(), 2);
    assert_eq!(all[0].file, "debian.sources");
    assert_eq!(all[1].file, "security.sources");

    // Act — remove by URI needle.
    let removed = store.remove("debian-security").unwrap();

    // Assert
    assert_eq!(removed, 1);
    let remaining = store.list().unwrap();
    assert_eq!(remaining.len(), 1);
    assert_eq!(remaining[0].stanza.suites, vec!["trixie", "trixie-updates"]);
}

#[test]
fn store_handles_legacy_list_files() {
    // Arrange
    let dir = tempfile::tempdir().unwrap();
    fs::write(
        dir.path().join("old.list"),
        "# comment\ndeb http://old trixie main\ndeb-src [arch=amd64] http://src trixie main\n",
    )
    .unwrap();
    let store = SourcesStore::new(dir.path());

    // Act
    let all = store.list().unwrap();

    // Assert
    assert_eq!(all.len(), 2);
    assert!(all[0].stanza.has_deb());
    assert!(all[1].stanza.has_deb_src());
    assert!(store.validate().is_ok());
}

#[test]
fn remove_without_match_fails() {
    // Arrange
    let dir = tempfile::tempdir().unwrap();
    let store = SourcesStore::new(dir.path());
    store.add("a.sources", &stanza()).unwrap();

    // Act / Assert
    assert!(store.remove("nonexistent").is_err());
}

#[test]
fn empty_dir_lists_nothing() {
    // Arrange
    let dir = tempfile::tempdir().unwrap();
    let store = SourcesStore::new(dir.path());

    // Act / Assert
    assert!(store.list().unwrap().is_empty());
    assert!(store.validate().unwrap().is_empty());
}

#[test]
fn add_rejects_invalid_stanza() {
    // Arrange
    let dir = tempfile::tempdir().unwrap();
    let store = SourcesStore::new(dir.path());
    let mut bad = stanza();
    bad.uris = vec!["notaurl".into()];

    // Act / Assert
    assert!(store.add("bad.sources", &bad).is_err());
    assert!(!dir.path().join("bad.sources").exists());
}

// ---------- CLI ----------

fn cli_add(dir: &Path, extra: &[&str]) -> Output {
    let mut args = vec![
        "add",
        "--dir",
        dir.to_str().unwrap(),
        "--file",
        "cli.sources",
        "--uri",
        "https://cli.example/debian",
        "--suite",
        "trixie",
        "--component",
        "main",
    ];
    args.extend_from_slice(extra);
    run(&args)
}

#[test]
fn cli_add_list_validate_remove_roundtrip() {
    // Arrange
    let dir = tempfile::tempdir().unwrap();

    // Act — add via CLI.
    let add = cli_add(dir.path(), &[]);
    assert!(add.status.success(), "{}", err_str(&add));

    // Assert — file exists and validates.
    let val = run(&["validate", "--dir", dir.path().to_str().unwrap()]);
    assert!(val.status.success());
    assert!(out_str(&val).contains("1 stanzas valid"));

    // Act — list as JSON parses.
    let list = run(&["list", "--dir", dir.path().to_str().unwrap(), "--json"]);
    assert!(list.status.success());
    let parsed: serde_json::Value = serde_json::from_str(&out_str(&list)).unwrap();
    assert_eq!(parsed.as_array().unwrap().len(), 1);
    assert_eq!(parsed[0]["stanza"]["suites"][0], "trixie");

    // Act — remove via CLI.
    let rem = run(&[
        "remove",
        "--dir",
        dir.path().to_str().unwrap(),
        "--match",
        "cli.example",
    ]);
    assert!(rem.status.success());
    assert!(out_str(&rem).contains("removed 1"));

    // Assert — store empty again.
    let list2 = run(&["list", "--dir", dir.path().to_str().unwrap()]);
    assert!(out_str(&list2).trim().is_empty());
}

#[test]
fn cli_add_with_options_and_deb_src() {
    // Arrange
    let dir = tempfile::tempdir().unwrap();

    // Act
    let add = cli_add(
        dir.path(),
        &["--type", "deb-src", "--option", "Architectures=amd64"],
    );

    // Assert
    assert!(add.status.success(), "{}", err_str(&add));
    let text = fs::read_to_string(dir.path().join("cli.sources")).unwrap();
    assert!(text.contains("deb-src"));
    assert!(text.contains("Architectures: amd64"));
}

#[test]
fn cli_validate_missing_dir_fails() {
    // Arrange / Act
    let out = run(&["validate", "--dir", "/nonexistent/sources"]);

    // Assert
    assert!(!out.status.success());
    assert!(err_str(&out).contains("sigmaos_mintsources"));
}

#[test]
fn cli_add_missing_required_flags_fails() {
    // Arrange / Act
    let out = run(&["add", "--dir", "/tmp", "--file", "x.sources"]);

    // Assert
    assert!(!out.status.success());
    assert!(err_str(&out).contains("requires"));
}

#[test]
fn cli_unknown_command_fails() {
    // Arrange / Act
    let out = run(&["frobnicate"]);

    // Assert
    assert!(!out.status.success());
    assert!(err_str(&out).contains("unknown command"));
}

#[test]
fn cli_remove_no_match_fails() {
    // Arrange
    let dir = tempfile::tempdir().unwrap();
    cli_add(dir.path(), &[]);

    // Act
    let out = run(&[
        "remove",
        "--dir",
        dir.path().to_str().unwrap(),
        "--match",
        "absent",
    ]);

    // Assert
    assert!(!out.status.success());
    assert!(err_str(&out).contains("no source stanza matched"));
}

#[test]
fn help_lists_commands() {
    // Arrange / Act
    let out = run(&["--help"]);

    // Assert
    assert!(out.status.success());
    let s = out_str(&out);
    for cmd in ["list", "validate", "add", "remove"] {
        assert!(s.contains(cmd));
    }
}

#[test]
fn parses_real_sigmaos_overlay_stanza() {
    // Arrange — exact stanza emitted by SigmaOS-ISO build_debian_live.sh
    // and (now) SigmaOS-pkgs-deb build-keyring-deb.sh.
    let text = "Types: deb\n\
                URIs: https://aaryansinghchauhan09.github.io/SigmaOS-pkgs-deb\n\
                Suites: trixie-sigmaos trixie-sigmaos-security\n\
                Components: main\n\
                Signed-By: /usr/share/keyrings/sigmaos-archive-keyring.gpg\n\n";

    // Act
    let stanzas = parse_sources_text("sigmaos-debian.sources", text).unwrap();

    // Assert
    assert_eq!(stanzas.len(), 1);
    let s = &stanzas[0];
    assert_eq!(s.suites, vec!["trixie-sigmaos", "trixie-sigmaos-security"]);
    assert_eq!(s.components, vec!["main"]);
    assert_eq!(
        s.options["Signed-By"],
        "/usr/share/keyrings/sigmaos-archive-keyring.gpg"
    );
    assert!(validate_stanza("sigmaos-debian.sources", s).is_ok());
    // And the keyring deb's legacy .list form parses to the same shape.
    let list_text = "deb [signed-by=/usr/share/keyrings/sigmaos-archive-keyring.gpg] \
                     https://x trixie-sigmaos main\n";
    let legacy = parse_sources_text("sigmaos-debian.list", list_text).unwrap();
    assert_eq!(legacy.len(), 1);
    assert_eq!(
        legacy[0].options["signed-by"],
        "/usr/share/keyrings/sigmaos-archive-keyring.gpg"
    );
}
