# SigmaOS-mintsources

Software source management for SigmaOS (`deb822` `.sources` parse/validate, mirror selection, and source list lifecycle).

## Status & Verification
- **Maturity:** Beta (`cargo test`: 21 tests passing; `clippy -D warnings` and `fmt` clean).
- **Provides:** `sigmaos-mintsources`
- **Next Milestone:** Mirror ranking/latency probes and unattended-upgrades source pinning.
