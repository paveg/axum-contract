# Releasing

Releases go through [release-plz](https://release-plz.dev) and crates.io Trusted Publishing.

## Every release

1. Each push to `main` runs `.github/workflows/release-plz.yml`. Its `release PR` job opens or
   updates a `chore: release` PR that bumps the versions (pre-1.0: breaking changes bump the minor
   version) and writes both crates' `CHANGELOG.md` from the conventional commits since the last
   release.
2. The same job then starts CI on the release PR's branch with `workflow_dispatch`. Pushes made
   with `GITHUB_TOKEN` start no `pull_request` runs, but a dispatch is the exception, so the PR's
   head commit still gets the required `ci-pass` check (the `mutants` job diffs it against `main`,
   as for any PR). Review the PR and squash merge it once `ci-pass` is green.
3. The merge commit comes from a release-plz PR, so the `release` job releases (`release_always = false`): it publishes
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

## A new crate

Trusted Publishing cannot create a crate, so a crate's first version is published by hand, as
above, before release-plz can release it: `cargo publish -p <crate>` with a token scoped to
`publish-new`, then add the trusted publisher for it on crates.io. Until then the `release` job
fails on that crate (the others it releases first still go out); re-run it once the crate exists.

