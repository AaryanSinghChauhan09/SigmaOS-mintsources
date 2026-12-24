//! SigmaOS-mintsources — software source management for SigmaOS.
//!
//! Parses, validates, and edits Debian-style package source lists:
//! deb822 `.sources` stanza files and legacy one-line-per-entry `.list`
//! files. The store operates on an injectable directory (default
//! `/etc/apt/sources.list.d`) so tests and live systems share one code
//! path. It performs **no** package operations — it only manages source
//! metadata.

#![forbid(unsafe_code)]
#![warn(missing_docs)]

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

/// One deb822 stanza from a `.sources` file (or a legacy `.list` entry
/// normalized into the same shape).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SourceStanza {
    /// `deb`, `deb-src`, or both.
    pub types: Vec<String>,
    /// Mirror/base URIs.
    pub uris: Vec<String>,
    /// Suite/distribution names (e.g. `trixie`, `trixie-updates`).
    pub suites: Vec<String>,
    /// Component names (e.g. `main`, `contrib`, `non-free-firmware`).
    pub components: Vec<String>,
    /// Optional stanza fields preserved verbatim
    /// (`Architectures`, `Trusted`, `Signed-By`, `Enabled`, ...).
    #[serde(default)]
    pub options: BTreeMap<String, String>,
}

impl SourceStanza {
    /// True when the stanza describes binary packages.
    pub fn has_deb(&self) -> bool {
        self.types.iter().any(|t| t == "deb")
    }

    /// True when the stanza describes source packages.
    pub fn has_deb_src(&self) -> bool {
        self.types.iter().any(|t| t == "deb-src")
    }

    /// Render the stanza back to deb822 text (sorted option keys for
    /// deterministic output).
    pub fn to_deb822(&self) -> String {
        let mut out = String::new();
        out.push_str(&format!("Types: {}\n", self.types.join(" ")));
        out.push_str(&format!("URIs: {}\n", self.uris.join(" ")));
        out.push_str(&format!("Suites: {}\n", self.suites.join(" ")));
        if !self.components.is_empty() {
            out.push_str(&format!("Components: {}\n", self.components.join(" ")));
        }
        for (k, v) in &self.options {
            out.push_str(&format!("{k}: {v}\n"));
        }
        out.push('\n');
        out
    }

    /// Render as a legacy `.list`-style line (one line per URI/suite pair).
    pub fn to_list_lines(&self) -> Vec<String> {
        let mut lines = Vec::new();
        for uri in &self.uris {
            for suite in &self.suites {
                let types = self.types.join(" ");
                let comps = self.components.join(" ");
                let opts = self
                    .options
                    .iter()
                    .map(|(k, v)| format!("[{k}={v}]"))
                    .collect::<Vec<_>>()
                    .join(" ");
                let opt_part = if opts.is_empty() {
                    String::new()
                } else {
                    format!(" {opts}")
                };
                lines.push(format!("{types}{opt_part} {uri} {suite} {comps}"));
            }
        }
        lines
    }
}

/// Where a stanza came from.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct SourcedStanza {
    /// File name inside the store directory.
    pub file: String,
    /// Stanza index within the file (0-based).
    pub index: usize,
    /// The stanza itself.
    pub stanza: SourceStanza,
}

/// Errors raised while parsing or editing source lists.
#[derive(Debug, thiserror::Error)]
pub enum SourcesError {
    /// Filesystem failure.
    #[error("io error on '{0}': {1}")]
    Io(String, String),
    /// A `.sources`/`.list` file could not be parsed.
    #[error("parse error in '{0}': {1}")]
    Parse(String, String),
    /// A stanza failed validation.
    #[error("invalid stanza in '{file}': {reason}")]
    InvalidStanza {
        /// File containing the bad stanza.
        file: String,
        /// Human-readable reason.
        reason: String,
    },
    /// No stanza matched a removal request.
    #[error("no source stanza matched '{0}'")]
    NoMatch(String),
}

/// Parse one deb822 stanza block into a [`SourceStanza`].
///
/// `raw` is the stanza text (comments and blank lines already stripped by
/// the caller for `.sources` files; legacy lines are converted by
/// [`parse_list_line`]).
pub fn parse_deb822_stanza(raw: &str) -> Result<SourceStanza, String> {
    let mut fields: BTreeMap<String, Vec<String>> = BTreeMap::new();
    let mut current: Option<String> = None;

    for line in raw.lines() {
        if line.trim().is_empty() {
            continue;
        }
        if line.starts_with(' ') || line.starts_with('\t') {
            // Continuation of the previous field.
            let Some(key) = current.clone() else {
                return Err("continuation line before any field".to_string());
            };
            let cont = line.trim();
            fields.entry(key).or_default().push(cont.to_string());
            continue;
        }
        let Some((key, value)) = line.split_once(':') else {
            return Err(format!("malformed line (missing colon): {line:?}"));
        };
        let key = key.trim().to_string();
        if key.is_empty() {
            return Err("empty field name".to_string());
        }
        current = Some(key.clone());
        let value = value.trim().to_string();
        if !value.is_empty() {
            fields.entry(key).or_default().push(value);
        } else {
            fields.entry(key).or_default();
        }
    }

    let take_list = |name: &str| -> Vec<String> {
        fields
            .get(name)
            .map(|v| {
                v.iter()
                    .flat_map(|s| s.split_whitespace().map(str::to_string).collect::<Vec<_>>())
                    .collect()
            })
            .unwrap_or_default()
    };

    let types = take_list("Types");
    let uris = take_list("URIs");
    let suites = take_list("Suites");
    let components = take_list("Components");

    let mut options = BTreeMap::new();
    for (k, v) in &fields {
        let lk = k.to_ascii_lowercase();
        if matches!(lk.as_str(), "types" | "uris" | "suites" | "components") {
            continue;
        }
        options.insert(k.clone(), v.join(" "));
    }

    Ok(SourceStanza {
        types,
        uris,
        suites,
        components,
        options,
    })
}

/// Parse a legacy `.list` line like
/// `deb [arch=amd64 signed-by=/path] http://x trixie main contrib`.
pub fn parse_list_line(line: &str) -> Result<SourceStanza, String> {
    let line = line.trim();
    if line.is_empty() || line.starts_with('#') {
        return Err("empty or comment line".to_string());
    }
    let mut types = Vec::new();
    let mut options = BTreeMap::new();
    let mut rest = line;

    // Leading type tokens.
    loop {
        let mut it = rest.splitn(2, char::is_whitespace);
        let tok = it.next().unwrap_or("");
        if tok == "deb" || tok == "deb-src" {
            types.push(tok.to_string());
            rest = it.next().unwrap_or("").trim_start();
        } else {
            break;
        }
    }
    if types.is_empty() {
        return Err(format!("no deb/deb-src type token in {line:?}"));
    }

    // Optional [key=value ...] block.
    if let Some(stripped) = rest.strip_prefix('[') {
        let Some(end) = stripped.find(']') else {
            return Err("unterminated [options] block".to_string());
        };
        for pair in stripped[..end].split_whitespace() {
            let Some((k, v)) = pair.split_once('=') else {
                return Err(format!("bad option {pair:?} (expected key=value)"));
            };
            options.insert(k.to_string(), v.to_string());
        }
        rest = stripped[end + 1..].trim_start();
    }

    let mut parts = rest.split_whitespace();
    let uri = parts.next().ok_or("missing URI")?.to_string();
    let suite = parts.next().ok_or("missing suite")?.to_string();
    let components: Vec<String> = parts.map(str::to_string).collect();

    Ok(SourceStanza {
        types,
        uris: vec![uri],
        suites: vec![suite],
        components,
        options,
    })
}

/// Split a `.sources` file into stanza texts, honoring comments and
/// deb822 paragraph breaks.
fn split_deb822_stanzas(text: &str) -> Vec<String> {
    let mut stanzas = Vec::new();
    let mut cur = String::new();
    for line in text.lines() {
        if line.trim().is_empty() {
            if !cur.trim().is_empty() {
                stanzas.push(std::mem::take(&mut cur));
            }
            continue;
        }
        if line.trim_start().starts_with('#') {
            continue;
        }
        cur.push_str(line);
        cur.push('\n');
    }
    if !cur.trim().is_empty() {
        stanzas.push(cur);
    }
    stanzas
}

/// Parse a `.sources` file (deb822) or `.list` file (legacy one-line).
pub fn parse_sources_text(filename: &str, text: &str) -> Result<Vec<SourceStanza>, SourcesError> {
    let is_list = filename.ends_with(".list");
    let mut out = Vec::new();
    if is_list {
        for line in text.lines() {
            let t = line.trim();
            if t.is_empty() || t.starts_with('#') {
                continue;
            }
            match parse_list_line(t) {
                Ok(s) => out.push(s),
                Err(e) => {
                    return Err(SourcesError::Parse(filename.to_string(), e));
                }
            }
        }
    } else {
        for raw in split_deb822_stanzas(text) {
            match parse_deb822_stanza(&raw) {
                Ok(s) => out.push(s),
                Err(e) => {
                    return Err(SourcesError::Parse(filename.to_string(), e));
                }
            }
        }
    }
    Ok(out)
}

/// Validate a stanza against deb822 source-list rules.
pub fn validate_stanza(file: &str, s: &SourceStanza) -> Result<(), SourcesError> {
    let bad = |reason: &str| SourcesError::InvalidStanza {
        file: file.to_string(),
        reason: reason.to_string(),
    };
    if s.types.is_empty() {
        return Err(bad("missing Types field"));
    }
    for t in &s.types {
        if t != "deb" && t != "deb-src" {
            return Err(bad(&format!("unknown type '{t}' (expected deb|deb-src)")));
        }
    }
    if s.uris.is_empty() {
        return Err(bad("missing URIs field"));
    }
    for u in &s.uris {
        let ok = u.starts_with("http://")
            || u.starts_with("https://")
            || u.starts_with("ftp://")
            || u.starts_with("file://")
            || u.starts_with("mirror://")
            || u.starts_with("copy://");
        if !ok {
            return Err(bad(&format!("unsupported URI scheme in '{u}'")));
        }
    }
    if s.suites.is_empty() {
        return Err(bad("missing Suites field"));
    }
    for suite in &s.suites {
        if suite.trim().is_empty() {
            return Err(bad("empty suite name"));
        }
    }
    // Flat repositories (suite ".") legitimately carry no components.
    let flat = s.suites.iter().all(|x| x == ".");
    if !flat && s.components.is_empty() {
        return Err(bad("missing Components field"));
    }
    Ok(())
}

/// A directory of apt-style source files.
pub struct SourcesStore {
    dir: PathBuf,
}

impl SourcesStore {
    /// Open (or create on write) a store rooted at `dir`.
    pub fn new(dir: impl Into<PathBuf>) -> Self {
        Self { dir: dir.into() }
    }

    /// Store directory.
    pub fn dir(&self) -> &Path {
        &self.dir
    }

    fn read_file(&self, name: &str) -> Result<String, SourcesError> {
        let p = self.dir.join(name);
        fs::read_to_string(&p).map_err(|e| SourcesError::Io(p.display().to_string(), e.to_string()))
    }

    /// List `*.sources` and `*.list` files in the store.
    pub fn files(&self) -> Result<Vec<String>, SourcesError> {
        let rd = fs::read_dir(&self.dir)
            .map_err(|e| SourcesError::Io(self.dir.display().to_string(), e.to_string()))?;
        let mut names: Vec<String> = rd
            .filter_map(|e| e.ok())
            .filter_map(|e| e.file_name().into_string().ok())
            .filter(|n| n.ends_with(".sources") || n.ends_with(".list"))
            .collect();
        names.sort();
        Ok(names)
    }

    /// Parse every source file; returns stanzas with provenance.
    pub fn list(&self) -> Result<Vec<SourcedStanza>, SourcesError> {
        let mut out = Vec::new();
        for name in self.files()? {
            let text = self.read_file(&name)?;
            for (i, s) in parse_sources_text(&name, &text)?.into_iter().enumerate() {
                out.push(SourcedStanza {
                    file: name.clone(),
                    index: i,
                    stanza: s,
                });
            }
        }
        Ok(out)
    }

    /// Validate every stanza in the store.
    pub fn validate(&self) -> Result<Vec<SourcedStanza>, SourcesError> {
        let all = self.list()?;
        for s in &all {
            validate_stanza(&s.file, &s.stanza)?;
        }
        Ok(all)
    }

    /// Append a stanza to `filename` (created if missing). Stanza is
    /// validated before writing.
    pub fn add(&self, filename: &str, stanza: &SourceStanza) -> Result<(), SourcesError> {
        validate_stanza(filename, stanza)?;
        fs::create_dir_all(&self.dir)
            .map_err(|e| SourcesError::Io(self.dir.display().to_string(), e.to_string()))?;
        let path = self.dir.join(filename);
        let mut text = if path.exists() {
            fs::read_to_string(&path)
                .map_err(|e| SourcesError::Io(path.display().to_string(), e.to_string()))?
        } else {
            String::new()
        };
        if !text.is_empty() && !text.ends_with('\n') {
            text.push('\n');
        }
        text.push_str(&stanza.to_deb822());
        fs::write(&path, text)
            .map_err(|e| SourcesError::Io(path.display().to_string(), e.to_string()))
    }

    /// Remove stanzas whose rendered first URI contains `needle`
    /// (substring match on URI). Rewrites affected files; files left with
    /// no stanzas are left in place (empty) for auditability.
    pub fn remove(&self, needle: &str) -> Result<usize, SourcesError> {
        let all = self.list()?;
        let mut by_file: BTreeMap<String, Vec<SourcedStanza>> = BTreeMap::new();
        for s in all {
            by_file.entry(s.file.clone()).or_default().push(s);
        }
        let mut removed = 0usize;
        for (name, stanzas) in by_file {
            let mut file_removed = 0usize;
            let keep: Vec<&SourceStanza> = stanzas
                .iter()
                .filter(|s| {
                    let hit = s.stanza.uris.iter().any(|u| u.contains(needle));
                    if hit {
                        file_removed += 1;
                    }
                    !hit
                })
                .map(|s| &s.stanza)
                .collect();
            removed += file_removed;
            if file_removed == 0 {
                continue;
            }
            let is_list = name.ends_with(".list");
            let mut text = String::new();
            for s in &keep {
                if is_list {
                    for line in s.to_list_lines() {
                        text.push_str(&line);
                        text.push('\n');
                    }
                } else {
                    text.push_str(&s.to_deb822());
                }
            }
            let path = self.dir.join(&name);
            fs::write(&path, text)
                .map_err(|e| SourcesError::Io(path.display().to_string(), e.to_string()))?;
        }
        if removed == 0 {
            return Err(SourcesError::NoMatch(needle.to_string()));
        }
        Ok(removed)
    }
}
