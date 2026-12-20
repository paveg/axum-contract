# Changelog

All notable changes to this crate are listed here. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and the crate follows
[Semantic Versioning](https://semver.org/) (before 1.0, breaking changes bump the minor version).
Entries after 0.1.0 are written by release-plz.

## [0.2.3](https://github.com/paveg/axum-contract/compare/axum-contract-v0.2.2...axum-contract-v0.2.3) - 2026-12-20

### Other

- release v0.2.3 ([#28](https://github.com/paveg/axum-contract/pull/28))

## [0.2.2](https://github.com/paveg/axum-contract/compare/axum-contract-v0.2.1...axum-contract-v0.2.2) - 2026-12-10

### Other

- Redesign the demo page and feature it in the README ([#25](https://github.com/paveg/axum-contract/pull/25))
- Add a WebAssembly demo page on GitHub Pages ([#23](https://github.com/paveg/axum-contract/pull/23))

## [0.2.1](https://github.com/paveg/axum-contract/compare/axum-contract-v0.2.0...axum-contract-v0.2.1) - 2026-12-10

### Added

- *(codegen)* TanStack Query options with typed problem errors ([#16](https://github.com/paveg/axum-contract/pull/16))

### Fixed

- two query/path extractors, renamed-struct locations, 422 for unholdable values, ContractTest in enums and maps ([#19](https://github.com/paveg/axum-contract/pull/19))

### Other

- measure request-time cost, codegen time and bundle sizes ([#15](https://github.com/paveg/axum-contract/pull/15))

## [0.2.0](https://github.com/paveg/axum-contract/compare/axum-contract-v0.1.1...axum-contract-v0.2.0) - 2026-12-10

### Added

- run ContractRouter on Cloudflare Workers (example and wasm32 CI) ([#13](https://github.com/paveg/axum-contract/pull/13))
- *(codegen)* refuse contracts that break clients of the previous one ([#12](https://github.com/paveg/axum-contract/pull/12))
- contract tests from the contract's schemas (feature `testing`) ([#11](https://github.com/paveg/axum-contract/pull/11))
- *(codegen)* zod and valibot schemas that match the server's verdicts ([#10](https://github.com/paveg/axum-contract/pull/10))
- axum-contract-codegen: TypeScript types, problem unions and a typed client ([#8](https://github.com/paveg/axum-contract/pull/8))

## [0.1.1](https://github.com/paveg/axum-contract/compare/axum-contract-v0.1.0...axum-contract-v0.1.1) - 2026-12-09

### Other

- modern README, guide, llms.txt and license files in each crate ([#6](https://github.com/paveg/axum-contract/pull/6))

## [0.1.0]

First release.
