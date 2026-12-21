# Rattle support plan (design only, 2026-12-20)

Rattle is an experimental Rust-like, dependently typed language that Anthropic published on GitHub on 2026-12-17 under Apache 2.0, as a research preview. Programs carry proofs that the toolchain checks down to the x86-64 machine code. These facts come from news coverage; read the vendor README before any step below.

## Why not a switch today

- Anthropic says it is a research preview, not security audited, with known holes, not maintained, and not taking contributions.
- Targets: x86-64 Linux without glibc only. IYAKKI also ships aarch64 (Pi 5, KV260, Apple Silicon VM).
- Bazel build, no package registry. Our crates depend on the Rust ecosystem and our own code.
- Our goal is no known security issues, which a toolchain with known holes cannot meet yet.

So Rust stays the language of the core, the UI and the apps. Rattle is a second, optional language and a later switch candidate.

## Steps (all parked until the owner starts them)

1. **Read the vendor README** and record the real facts here (ABI, targets, licence of the standard library and the proof assistant, build needs).
2. **Toolchain by installer only.** Same rule as ffmpeg and Claude Code: downloaded from the vendor at a person's request, never shipped in the image. Chat tool `rattle_toolchain_status` (free) and `rattle_toolchain_install` (asks).
3. **One trial module.** Pick a small pure piece with a clear contract (the update-manifest check, a parser) and build it with Rattle as a separate crate behind a C ABI. Compare with the Rust version: size, speed, proof effort.
4. **SDK language field.** The app manifest gets `language`; only `rust` is allowed until Rattle has a stable ABI and aarch64.
5. **Revisit** when Rattle has aarch64 and a maintainer, or after step 3 succeeds. A switch is a separate decision by the owner.

Rows: F-RATTLE-01 (toolchain installer), F-RATTLE-02 (trial module), F-RATTLE-03 (manifest language field). All planned and parked, not counted toward Impl.
