# Changelog

## Unreleased

### Added

- Add scripts/build-deb.sh overlay packaging (2026-12-24, `01c7b49`)
- Implement deb822/legacy source list manager (2026-12-24, `01eb379`)

### Changed

- build-deb.sh: SIGMAOS_DEB_ARCH cross-arch support (arm64/armhf/riscv64) (2027-01-01, `da3be6f`)
- sync skills/ mirror with .agents canonical (2027-01-01, `32ff6e7`)
- normalize payload permissions for lintian (dirs 755, files 644, bin dirs 755) (2026-12-30, `2a7c151`)
- regen supplementary skills — overlay .deb packaging contract (2026-12-30, `cd3d3ef`)
- add 10-distro parity benchmarks (2026-12-24, `94a6f1f`)
- add Pop!_OS and Bodhi Linux parity benchmarks (2026-12-24, `36a2024`)
- Track Cargo.lock for reproducible --locked overlay builds (2026-12-24, `7e2fe78`)
