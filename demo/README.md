# axum-contract demo site

A small Cloudflare Workers site that demonstrates the RFC 9457 Problem
Details responses axum-contract produces, and the shape its generated
TypeScript client switches on.

The Worker answers `POST /api/signup` with the same problem shape as the
Rust server; it does not run axum itself.

## Deploy

```sh
npx wrangler deploy
```
