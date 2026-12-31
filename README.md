<div align="center">
  <img src="src-tauri/icons/icon.png" alt="Mandar" width="96" height="96" />
  <h1>Mandar</h1>
  <p>Inspect, pause, rewrite, and replay HTTP/HTTPS traffic in a native macOS proxy.</p>
  <p>
    <a href="https://github.com/TarminaRX/mandar/releases"><img src="https://img.shields.io/github/v/release/TarminaRX/mandar?include_prereleases&label=alpha&style=flat&color=5E81AC&labelColor=2B2624" alt="Latest release" /></a>
    <img src="https://img.shields.io/badge/macOS-Apple%20Silicon-88A0B9?style=flat&logo=apple&logoColor=F4F3F2&labelColor=2B2624" alt="macOS Apple Silicon" />
    <img src="https://img.shields.io/badge/Rust-proxy--core-C59B76?style=flat&logo=rust&logoColor=F4F3F2&labelColor=2B2624" alt="Rust proxy-core" />
    <img src="https://img.shields.io/badge/Tauri-v2-7C9A92?style=flat&logo=tauri&logoColor=F4F3F2&labelColor=2B2624" alt="Tauri v2" />
    <a href="https://github.com/TarminaRX/mandar/releases"><img src="https://img.shields.io/github/downloads/TarminaRX/mandar/total?label=downloads&style=flat&color=7A8478&labelColor=2B2624" alt="Downloads" /></a>
  </p>
</div>

Mandar is a local MITM proxy built for macOS. It pairs a headless Rust proxy engine with a native-feeling Tauri interface so you can inspect HTTPS and WebSocket traffic, set breakpoints, mutate payloads, and replay requests without hauling around a Java runtime or an Electron shell.

## Status

Mandar is in **alpha** and under heavy development. Expect rough edges, and expect features, settings and saved data to change between builds. [Bug reports](https://github.com/TarminaRX/mandar/issues) are welcome.

Every new build raises the version by `0.0.1`. The sidebar shows the one you are running.

## Capabilities

| Surface | What it does |
| --- | --- |
| History | Virtualized SQLite-backed flow list that stays live at the top while holding your scroll position as you read. Live responses such as server-sent events pass straight through and fill in as they arrive. Decodes `gzip`, `deflate`, `br`, and `zstd` bodies on the fly, highlights payloads with Shiki inside CodeMirror 6, and supports session import and export. |
| Intercept | Breakpoint requests or responses with ordered include/exclude rules. Responses go through unless a rule pauses them or you forward with **Forward + Response**. Edit method, URL, status, headers, or body in flight, forward and catch the matching response, or drop the connection cleanly. |
| Repeater | Send any captured flow into tabbed workspaces to edit and resend directly. Works even when the proxy listener is off, with request history and in-flight cancellation. |
| Rules | Automate request and response rewrites using `exact`, `contains`, `glob`, or `regex` conditions. Mutate headers, query parameters, paths, bodies, RFC 6901 JSON pointers, and status codes, or return mock responses without touching upstream. Includes a built-in rule tester. |
| WebSockets | Captures and displays text, binary, and close frames in chronological order alongside the original HTTP upgrade handshake. |
| Keychain & TLS | Generates a local root CA with one-click Login Keychain trust scoped to SSL, a `http://mandar.local/cert` download endpoint plus PEM/DER export for devices and simulators, and a host bypass list for TLS passthrough. |

## Install on macOS

Prebuilt releases currently target **macOS on Apple Silicon (`arm64`)**.

1. Download the latest `.dmg` (or zipped `Mandar.app`) from [GitHub Releases](https://github.com/TarminaRX/mandar/releases).
2. Drag `Mandar.app` into `/Applications`.
3. Because release builds are not yet notarized with an Apple Developer certificate, clear macOS quarantine on first install if Gatekeeper blocks launch:

```sh
xattr -dr com.apple.quarantine /Applications/Mandar.app
```

### Quick start

1. Open Mandar. The proxy starts on its own and listens on `127.0.0.1:8080` by default. The switch in the sidebar turns it off.
2. Open **Settings -> Certificate** and click **Install** next to **Keychain** to trust the local root CA for SSL (or pull it from `http://mandar.local/cert` / export PEM or DER for another device or simulator).
3. Route a browser, simulator, or CLI through the proxy:

```sh
curl -x http://127.0.0.1:8080 https://httpbin.org/get
```

## Browser impersonation (experimental)

Enable **Browser impersonation** under **Settings -> Impersonation** to make upstream HTTPS servers see a real browser's TLS and HTTP/2 fingerprint instead of a Rust TLS client.

- **Match client** inspects each request's `User-Agent` and selects the closest browser profile automatically while leaving CLI tools, SDKs, and native apps on the standard upstream client.
- **Pinned profiles** cover Chrome (`146`, `151`, `154`), Firefox (`147`, `153`, `160`), and Safari (`18.4`, `26`, `26 iOS`, `27`).
- WebSocket upgrades use the same impersonated handshake, and their messages are recorded in History.

Under the hood, Mandar links a static build of [curl-impersonate](https://github.com/lexiforest/curl-impersonate). Both `pnpm tauri dev` and `pnpm build:release` download and SHA-256 verify it automatically.

## Architecture

Mandar keeps protocol handling isolated from the desktop shell:

- `crates/proxy-core`: Headless MITM engine built on `hudsucker`, `hyper`, `tokio`, `rustls`, `rcgen`, `rusqlite`, and `tungstenite`. Free of Tauri or UI dependencies so live proxy tests run fast and headless.
- `crates/curl-impersonate-sys`: Static FFI bindings to `libcurl-impersonate.a` for browser TLS and HTTP/2 impersonation.
- `src-tauri`: Tauri v2 host for native macOS window chrome, display-rate rendering, optional macOS 26+ Liquid Glass, Login Keychain integration, and typed IPC.
- `src/`: React 19 + TypeScript interface using `@tanstack/react-virtual`, CodeMirror 6, Shiki, SF Symbols, and bundled `Ioskeley Mono`.

## Building from source

Requires macOS, a Rust toolchain, and `pnpm`.

```sh
pnpm install
pnpm tauri dev
```

Before running plain `cargo` commands (such as `cargo test` or `cargo clippy`), fetch the prebuilt `libcurl-impersonate` archive once:

```sh
bash scripts/fetch-libcurl-impersonate.sh
cargo test
```

To build a release `.app` and `.dmg` bundle for Apple Silicon:

```sh
TAURI_BUNDLES="app,dmg" bash scripts/build-release.sh
```

Frontend verification:

```sh
pnpm typecheck
pnpm test
```

## Platform note

Mandar currently targets macOS only. Its icon set relies on Apple SF Symbols and its certificate trust and window chrome use native macOS APIs. See `DESIGN.md` and `ICONS.md` for details.
