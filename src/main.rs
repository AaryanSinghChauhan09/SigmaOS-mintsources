//! CLI entrypoint for `sigmaos_mintsources`.
//!
//! Commands:
//! - `list [--dir DIR] [--json]` — show all source stanzas.
//! - `validate [--dir DIR]` — parse + validate every source file.
//! - `add --file NAME --uri URI --suite SUITE --component COMP [--type deb|deb-src] [--option K=V]... [--dir DIR]`
//! - `remove --match NEEDLE [--dir DIR]` — drop stanzas whose URI contains NEEDLE.
//!
//! Default directory: `/etc/apt/sources.list.d` (override with `--dir`).

#![forbid(unsafe_code)]

use sigmaos_mintsources_lib::{parse_deb822_stanza, SourceStanza, SourcesError, SourcesStore};
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::process::ExitCode;

const DEFAULT_DIR: &str = "/etc/apt/sources.list.d";

fn print_help() {
    println!(
        "sigmaos_mintsources 0.1.0 — software source management\n\
         Usage:\n  \
           sigmaos_mintsources list [--dir DIR] [--json]\n  \
           sigmaos_mintsources validate [--dir DIR]\n  \
           sigmaos_mintsources add --file NAME --uri URI --suite SUITE \\\n             --component COMP [--type deb|deb-src] [--option K=V]... [--dir DIR]\n  \
           sigmaos_mintsources remove --match NEEDLE [--dir DIR]\n\
         Default source dir: {DEFAULT_DIR}"
    );
}

struct Args {
    command: String,
    dir: PathBuf,
    json: bool,
    file: Option<String>,
    uris: Vec<String>,
    suites: Vec<String>,
    components: Vec<String>,
    types: Vec<String>,
    options: BTreeMap<String, String>,
    needle: Option<String>,
}

fn parse_args(argv: &[String]) -> Result<Args, SourcesError> {
    let bad = |m: &str| SourcesError::Parse("cli".to_string(), m.to_string());
    if argv.is_empty() {
        return Err(bad("missing command"));
    }
    let mut a = Args {
        command: argv[0].clone(),
        dir: PathBuf::from(DEFAULT_DIR),
        json: false,
        file: None,
        uris: Vec::new(),
        suites: Vec::new(),
        components: Vec::new(),
        types: Vec::new(),
        options: BTreeMap::new(),
        needle: None,
    };
    let mut i = 1;
    let take = |i: &mut usize| -> Result<String, SourcesError> {
        *i += 1;
        argv.get(*i)
            .cloned()
            .ok_or_else(|| bad(&format!("flag at position {} requires a value", *i - 1)))
    };
    while i < argv.len() {
        match argv[i].as_str() {
            "--dir" => a.dir = PathBuf::from(take(&mut i)?),
            "--json" => a.json = true,
            "--file" => a.file = Some(take(&mut i)?),
            "--uri" => a.uris.push(take(&mut i)?),
            "--suite" => a.suites.push(take(&mut i)?),
            "--component" => a.components.push(take(&mut i)?),
            "--type" => a.types.push(take(&mut i)?),
            "--option" => {
                let kv = take(&mut i)?;
                let Some((k, v)) = kv.split_once('=') else {
                    return Err(bad(&format!("--option expects K=V, got '{kv}'")));
                };
                a.options.insert(k.to_string(), v.to_string());
            }
            "--match" => a.needle = Some(take(&mut i)?),
            other => return Err(bad(&format!("unknown flag '{other}'"))),
        }
        i += 1;
    }
    Ok(a)
}

fn run(argv: &[String]) -> Result<String, SourcesError> {
    let a = parse_args(argv)?;
    let store = SourcesStore::new(&a.dir);
    match a.command.as_str() {
        "list" => {
            let all = store.validate()?;
            if a.json {
                Ok(serde_json::to_string_pretty(&all).unwrap_or_default())
            } else {
                let mut out = String::new();
                for s in &all {
                    out.push_str(&format!(
                        "{}#{}\t{}\t{}\t{} -> {}\n",
                        s.file,
                        s.index,
                        s.stanza.types.join("+"),
                        s.stanza.uris.join(","),
                        s.stanza.suites.join(","),
                        s.stanza.components.join(",")
                    ));
                }
                Ok(out)
            }
        }
        "validate" => {
            let all = store.validate()?;
            Ok(format!("{} stanzas valid\n", all.len()))
        }
        "add" => {
            let (Some(file), Some(_), Some(_), Some(_)) = (
                &a.file,
                a.uris.first(),
                a.suites.first(),
                a.components.first(),
            ) else {
                return Err(SourcesError::Parse(
                    "cli".to_string(),
                    "add requires --file, --uri, --suite, --component".to_string(),
                ));
            };
            if !file.ends_with(".sources") && !file.ends_with(".list") {
                return Err(SourcesError::Parse(
                    "cli".to_string(),
                    "--file must end in .sources or .list".to_string(),
                ));
            }
            let types = if a.types.is_empty() {
                vec!["deb".to_string()]
            } else {
                a.types.clone()
            };
            // Round-trip through the deb822 parser so `add` and `list`
            // share one validation path.
            let stanza = parse_deb822_stanza(
                &SourceStanza {
                    types,
                    uris: a.uris.clone(),
                    suites: a.suites.clone(),
                    components: a.components.clone(),
                    options: a.options.clone(),
                }
                .to_deb822(),
            )
            .map_err(|e| SourcesError::Parse("cli".to_string(), e))?;
            store.add(file, &stanza)?;
            Ok(format!("added stanza to {file}\n"))
        }
        "remove" => {
            let Some(needle) = &a.needle else {
                return Err(SourcesError::Parse(
                    "cli".to_string(),
                    "remove requires --match NEEDLE".to_string(),
                ));
            };
            let n = store.remove(needle)?;
            Ok(format!("removed {n} stanza(s) matching '{needle}'\n"))
        }
        other => Err(SourcesError::Parse(
            "cli".to_string(),
            format!("unknown command '{other}'"),
        )),
    }
}

fn main() -> ExitCode {
    let argv: Vec<String> = std::env::args().skip(1).collect();
    if argv.is_empty() || argv.iter().any(|a| a == "-h" || a == "--help") {
        print_help();
        return ExitCode::SUCCESS;
    }
    match run(&argv) {
        Ok(out) => {
            print!("{out}");
            ExitCode::SUCCESS
        }
        Err(e) => {
            eprintln!("sigmaos_mintsources: {e}");
            ExitCode::from(1)
        }
    }
}
