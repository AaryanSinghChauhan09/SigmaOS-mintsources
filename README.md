# SigmaOS-mintsources

Software source management for SigmaOS: `deb822` `.sources` parse/validate, mirror selection, and source list lifecycle (no package operations).

- **Tests:** 21 passing tests (parser, validation, store lifecycle, CLI failure paths); `cargo clippy -- -D warnings` & `cargo fmt --check` clean.
- **Safety:** `#![forbid(unsafe_code)]`, `GPL-3.0-or-later`.
- **Next Milestone:** Mirror ranking/latency probes and unattended-upgrades source pinning.
