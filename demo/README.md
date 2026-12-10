# axum-contract demo

A small axum server using axum-contract, deployed on Northflank.
It serves a form at `/` and `POST /users`, which answers validation
failures as RFC 9457 Problem Details.

## Run locally

```sh
cargo run --manifest-path demo/Cargo.toml
```

## Deploy (Northflank)

Create a service from this repository with the Dockerfile build method,
Dockerfile path `demo/Dockerfile`, and public port 8080.
