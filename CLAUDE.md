# axum-contract

Type-safe validation and RFC 9457 Problem Details for axum, with every error `type` listed in a
contract (`contract.json`) that OpenAPI, TypeScript types and zod / valibot schemas are built from.
Design: README.md. Decisions and open items: the project's axum-contract notes.

## Layout

- crates/axum-contract — runtime: `Valid`, `ProblemDetails`, `IntoProblem`, catalog, `Contract`, `ContractRouter`
- crates/axum-contract-derive — `#[derive(Problem)]` (Phase 1)
- crates/axum-contract-codegen — contract → contract.json / types.ts / client.ts / zod.ts / valibot.ts.
  tests/ts holds the fixture's generated files (CG1 and PL6 rewrite them with `UPDATE_CONTRACT=1`), type tests
  (usage.ts), client tests (client.test.ts) and the PL6 differential test (differential.test.ts: zod and valibot
  must give the server's verdict on every body in corpus.json, which tests/differential.rs records from the fixture app;
  a mismatch is fixed in the emitter, never by dropping the body); CI job `typescript` runs `npm ci && npm run typecheck && npm test` there

## Commands

- cargo test --workspace --all-features
- cargo clippy --workspace --all-targets --all-features (CI sets RUSTFLAGS=-D warnings)
- cargo fmt --all
- cargo doc --workspace --all-features --no-deps (CI sets RUSTDOCFLAGS=-D warnings)
- scripts/check-actions-pinned.sh — every action pinned as `@<sha> # vX.Y.Z`
- scripts/check-package-files.sh — every crate ships LICENSE-MIT and LICENSE-APACHE; llms.txt links resolve

## Rules

- `unsafe` is forbidden (workspace lint). MSRV 1.88 (CI tests it); edition 2024.
- Standard members always win over extension members (RFC 9457 §3.1).
- Problem responses always use `application/problem+json`.
- Depend only on stable releases of dependencies, at their latest version.
- Pure logic gets a law test (proptest): law + naive model written differently + a calibration that
  shows the law catches a broken implementation. Test names carry IDs (PL1, ...).
- Mutation testing: cargo-mutants, zero surviving mutants. CI job `mutants`: PRs mutate the lines
  they change; main reruns every mutant not cached as caught. The cache key hashes crates/*/tests and
  Cargo.lock, so keep tests in crates/*/tests. `#[mutants::skip]` only for equivalent mutants, with
  `// mutants: equivalent, <reason>` on the line above (scripts/check-mutants-skips.sh).
- CI's `ci-pass` job is the required check. Pin actions by SHA; get SHAs with `git ls-remote`.
- Pre-1.0: breaking changes bump the minor version. Releases go through release-plz (docs/releasing.md).
- README.md is the crate docs and docs/guide.md the `_guide` module (`include_str!` in lib.rs), so their rust fences run as doctests: keep them
  compiling (hidden `#` lines for setup, `no_run` for servers).
- Public artifacts (PRs, commits, issues, docs) are in English.
