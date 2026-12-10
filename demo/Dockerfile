FROM rust:1.88-slim AS build
WORKDIR /app
COPY . .
RUN cargo build --release --manifest-path demo/Cargo.toml

FROM debian:bookworm-slim
COPY --from=build /app/demo/target/release/axum-contract-demo /usr/local/bin/
ENV PORT=8080
EXPOSE 8080
CMD ["axum-contract-demo"]
