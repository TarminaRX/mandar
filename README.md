# Mandar

## Browser impersonation (experimental)

Turn it on in Settings and HTTPS servers see a real browser's TLS and HTTP/2 fingerprint instead of Mandar's. "Match client" follows each request's `User-Agent` and leaves apps that are not browsers alone. WebSockets are covered too, and their messages show up in History.

It uses [curl-impersonate](https://github.com/lexiforest/curl-impersonate). `pnpm tauri dev` and `pnpm build:release` download it when needed. Before running plain `cargo` commands on the app, run:

```bash
bash scripts/fetch-libcurl-impersonate.sh
```
