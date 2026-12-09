# Releasing

Releases go through [release-plz](https://release-plz.dev) and crates.io Trusted Publishing.

## Every release

1. Each push to `main` runs `.github/workflows/release-plz.yml`. Its `release PR` job opens or
   updates a `chore: release` PR that bumps the versions (pre-1.0: breaking changes bump the minor
   version) and writes both crates' `CHANGELOG.md` from the conventional commits since the last
   release.
2. Review the PR and squash merge it. That PR is opened with `GITHUB_TOKEN`, so CI does not run on
   it and the required `ci-pass` check never reports: merge it with the admin bypass. Its only
   changes are versions and changelogs, and `main` was green.
3. The merge commit starts with `chore: release`, so the `release` job runs: it publishes
   `axum-contract-derive`, then `axum-contract`, to crates.io with a short-lived token from
   Trusted Publishing (no registry token is stored), and creates the tags and GitHub releases.

## First publish (once, by hand)

Trusted Publishing can only be set up for a crate that already exists on crates.io.

1. `cargo publish -p axum-contract-derive`, then `cargo publish -p axum-contract`, from a clean
   `main` at the 0.1.0 versions, with your own crates.io token.
2. On crates.io, for each crate: Settings → Trusted Publishing → add GitHub, repository
   `paveg/axum-contract`, workflow `release-plz.yml`, no environment.
3. Tag the release: `git tag axum-contract-v0.1.0 && git tag axum-contract-derive-v0.1.0 && git push --tags`,
   so release-plz has a baseline to compare against.
