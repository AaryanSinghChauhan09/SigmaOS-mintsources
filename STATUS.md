# SigmaOS-mintsources — Status

Software source management for SigmaOS apt-style source lists. Parses and
validates deb822 `.sources` stanzas and legacy one-line `.list` entries,
and edits them through an injectable store directory (default
`/etc/apt/sources.list.d`). Performs no package operations.

## Implemented

- `SourceStanza` model (types, URIs, suites, components, options) with
  deb822 and `.list` renderers.
- `parse_deb822_stanza` (continuation lines, comments, multi-value
  fields), `parse_list_line` (`[key=value]` options), `parse_sources_text`.
- `validate_stanza` — type/URI-scheme/suite/component rules; flat repos
  (suite `.`) exempt from Components.
- `SourcesStore` — `files`, `list` (with file/index provenance),
  `validate`, `add` (validates before write), `remove` (URI-substring
  match, stanza-level, preserves `.list` vs `.sources` format).
- CLI `sigmaos_mintsources`: `list [--json]`, `validate`, `add`,
  `remove --match`.

## Verification

- `cargo test` — 21 tests pass (parser round-trips, validation rejections,
  store lifecycle, CLI incl. missing-dir/missing-flag/no-match failures).
- `cargo clippy --all-targets --all-features -- -D warnings` clean.
- `cargo fmt --all -- --check` clean.

## Known semantics

- `remove --match` removes the whole stanza when **any** of its URIs
  matches — a stanza mixing `debian` and `debian-security` URIs is removed
  as one unit. Split stanzas first if finer granularity is needed.

## Next milestone

Mirror ranking with latency probes, `Enabled: no` toggling, and
integration with SigmaOS-mintupdate's channel policy.

<!-- sigmaos-whats-next:begin -->

## What's next

- **Declared maturity:** `Beta`
- **Next milestone:** Mirror ranking/latency probes and unattended-upgrades source pinning
- **Test evidence:** cargo test: 21 tests (parser, validation, store lifecycle, CLI failure paths); clippy -D warnings and fmt clean
- Declared next milestone: Mirror ranking/latency probes and unattended-upgrades source pinning
- Harden edge cases, extend differential tests against the reference behavior, and wire the component into the ISO image / dependent suites.
- Agent entry points: `AGENTS.md` (rules), `STATUS.md` (current state + fleet connections), `COMPONENT.toml` (contract), `wiki/` (full docs).

<!-- sigmaos-whats-next:end -->
