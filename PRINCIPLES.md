# Engineering Principles (Rust & TypeScript)

This document defines the coding principles for `brpsuite`. Our primary goal is **long-term readability, type safety, and maintainability**. Code is read far more often than it is written: optimize for the next human reading it, not for typing fewer characters.

## 1. Clarity Over Brevity

We do not care about verbosity if it makes the code easier to read. Write straightforward, explicit code that reads top-to-bottom without forcing the reader to mentally decompress it.

- Prefer explicit `if` / `match` / `switch` blocks over deeply nested expressions.
- Break complex iterator or array chains into well-named intermediate variables.
- Always write explicit parameter and return types on public Rust functions and exported TypeScript functions.

## 2. Explanatory Naming

Names should carry the full meaning of what a variable, function, struct, or type represents. Avoid cryptic abbreviations, single-letter variables, and generic dumping-ground names like `data`, `info`, `item`, `res`, or `manager`.

```rust
// Avoid
let d = get_flw(id);
let r: Vec<_> = d.hdrs.iter().filter(|h| h.k == "cookie").collect();

// Prefer
let captured_flow = fetch_captured_flow_by_id(flow_id)?;
let cookie_headers: Vec<&HttpHeader> = captured_flow
    .request_headers
    .iter()
    .filter(|header| header.name.eq_ignore_ascii_case("cookie"))
    .collect();
```

```ts
// Avoid
const d = getRules(dir);
const active = d.filter((x) => x.on && x.m.length > 0);

// Prefer
const rewriteRules = fetchRewriteRulesByDirection(direction);
const activeRulesWithMatchers = rewriteRules.filter(
  (rule) => rule.enabled && rule.conditions.length > 0,
);
```

## 3. Avoid Comments (Write Self-Documenting Code)

Code should explain **what** it does through clear structure and naming. Do not write comments that restate the code.

- If you feel the need to explain a block of code, extract it into a well-named function instead.
- If a comment is genuinely necessary (to explain **why** a non-obvious protocol quirk, workaround, or constraint exists), keep it to **1 to 2 sentences maximum**.

```rust
// Strip Content-Encoding after mutating a decompressed body so the client does not double-decode.
response_headers.remove(http::header::CONTENT_ENCODING);
```

```ts
// Batch incoming flow summaries on a 50ms window so burst traffic does not stall table scrolling.
scheduleFlowBatchFlush(50);
```

## 4. Use Strong Types

Let the Rust and TypeScript compilers catch bugs before runtime. Avoid primitive obsession (`String`, `u64`, `number`, `boolean`) when a domain concept has specific meaning or constraints.

### Rust

- Use newtype structs for domain identifiers and constrained values (for example `FlowId(u64)`, `RuleId(String)`, `ListenPort(u16)`).
- Use `enum` to model closed sets of states, rule actions, intercept decisions, and errors.
- Avoid string constants or magic numbers where an `enum` belongs.

```rust
// Avoid
fn resolve_flow(flow_id: u64, action: &str, status: u16) -> Result<(), String>;

// Prefer
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct FlowId(pub u64);

pub enum InterceptDecision {
    ForwardOriginal,
    ForwardModified(EditedHttpMessage),
    ForwardAndInterceptResponse(EditedHttpMessage),
    Drop,
}

pub fn resolve_intercepted_flow(
    flow_id: FlowId,
    decision: InterceptDecision,
) -> Result<(), InterceptError>;
```

### TypeScript

- Enable strict compiler settings (`strict: true`, `noUncheckedIndexedAccess: true`, `exactOptionalPropertyTypes: true`).
- Use branded types for domain IDs when multiple numeric or string IDs coexist (for example `FlowId`, `RuleId`).
- Use discriminated unions to model states, IPC events, and rule actions instead of bags of optional booleans.
- Never use `any`, and avoid unchecked `as` type assertions outside validated boundary decoders.

```ts
// Avoid
interface InterceptState {
  loading?: boolean;
  error?: string;
  flow?: PendingFlow;
}

// Prefer
type InterceptPaneState =
  | { kind: "idle" }
  | { kind: "loading" }
  | { kind: "ready"; pendingFlow: PendingFlow }
  | { kind: "failed"; errorMessage: string };
```

## 5. No "Lazy Genius" Code

Avoid clever tricks, dense one-liners, and showing off language features at the expense of readability. Boring, predictable code is good code.

- **Rust**: Do not chain opaque `.and_then().or_else().transpose()` pipelines when plain `match`, `if let`, and `?` with named locals are clearer. Avoid custom procedural macros or clever trait tricks when a plain function or struct solves the problem.
- **TypeScript**: Do not write nested ternaries, clever `.reduce()` one-liners, or over-abstracted generic type gymnastics when a plain `for...of` loop and early `return` read cleanly.

```rust
// Avoid
fn find_content_type(headers: &[HttpHeader]) -> Option<String> {
    headers.iter().find(|h| h.name.eq_ignore_ascii_case("content-type")).and_then(|h| h.value.split(';').next()).map(str::trim).filter(|s| !s.is_empty()).map(str::to_owned)
}

// Prefer
fn extract_primary_mime_type(headers: &[HttpHeader]) -> Option<String> {
    let header = headers
        .iter()
        .find(|header| header.name.eq_ignore_ascii_case("content-type"))?;

    let media_type = header.value.split(';').next()?.trim();
    if media_type.is_empty() {
        return None;
    }

    Some(media_type.to_owned())
}
```

```ts
// Avoid
const label = flow.dropped ? "Dropped" : flow.error ? "Error" : flow.status ? String(flow.status) : "Pending";

// Prefer
function formatFlowStatusLabel(flow: FlowSummary): string {
  if (flow.dropped) {
    return "Dropped";
  }
  if (flow.error !== null) {
    return "Error";
  }
  if (flow.status !== null) {
    return String(flow.status);
  }
  return "Pending";
}
```

## 6. Error Handling (Rust + Go Philosophy)

Combine **type-safe exhaustiveness (Rust)** with **explicit, flat early returns (Go)**.

### Rust

- **Errors are typed values**: Define focused domain error enums with `thiserror` in `proxy-core`. Avoid returning raw `String` errors from internal logic.
- **Flat early returns**: Propagate with `?` or handle immediately with `match` / `let ... else`. Add domain context when crossing subsystem boundaries.
- **Panics are for programmer bugs only**: Never call `.unwrap()`, `.expect()`, or `panic!()` on runtime network traffic, malformed HTTP, TLS handshakes, SQLite I/O, or user-authored regexes. Reserve `.unwrap()` / `.expect()` strictly for tests or provably infallible invariants documented in one sentence.
- **Clean IPC boundary**: Map internal `ProxyError` variants into structured, serializable IPC error payloads in `src-tauri` so the UI receives actionable messages.

### TypeScript

- **Errors as values at boundaries**: Return explicit `Result<T, E>` discriminated unions (`{ ok: true; value: T } | { ok: false; error: E }`) from IPC clients, parsers, and validators.
- **Flat control flow**: Check `if (!result.ok)` immediately and return early. Avoid deep `try/catch` pyramids and never silently swallow caught errors.
- **Catch only at external boundaries**: Wrap `invoke()`, `JSON.parse()`, and browser APIs in small typed boundary functions that convert thrown values into structured domain errors.

```ts
export type AppResult<T, E = IpcError> =
  | { readonly ok: true; readonly value: T }
  | { readonly ok: false; readonly error: E };

export async function saveRewriteRule(rule: RewriteRule): Promise<AppResult<RewriteRule>> {
  const validationError = validateRewriteRule(rule);
  if (validationError !== null) {
    return { ok: false, error: validationError };
  }

  const ipcResult = await invokeTauriCommand<RewriteRule>("save_rewrite_rule", { rule });
  if (!ipcResult.ok) {
    return ipcResult;
  }

  return { ok: true, value: ipcResult.value };
}
```

## 7. Concurrency & Async Discipline

### Rust (`tokio`)

- **Explicit task ownership**: Track spawned background tasks (proxy listener, DB writer, IPC batch flusher) and wire graceful shutdown via `CancellationToken` or channel close. Avoid orphaned fire-and-forget tasks.
- **Bounded queues and memory**: Cap captured body sizes, certificate caches, and channel capacities so traffic spikes cannot exhaust memory.
- **Never block the async runtime**: Never hold a `std::sync::Mutex` across `.await`. Run blocking SQLite queries and heavy compression/decompression via `tokio::task::spawn_blocking` or a dedicated worker channel.
- **Safe cancellation**: When global Intercept is toggled off or the proxy stops, resolve pending `oneshot` intercept entries cleanly instead of leaking parked connections.

### TypeScript (React + Tauri IPC)

- **Guard stale async responses**: Use request sequence tokens or `AbortController` when loading flow details on rapid table selection changes so older IPC replies cannot overwrite newer selections.
- **Batch high-frequency streams**: Buffer streaming IPC events before updating React state so bursts of HTTP traffic stay smooth.
- **Isolate IPC calls**: Keep all Tauri `invoke` and `Channel` wiring inside dedicated service modules (for example `src/ipc/`), not scattered inside presentational components.

## 8. Idiomatic Rust & TypeScript

Write native Rust and native TypeScript, not ported Java or OOP boilerplate.

### Rust

- Respect ownership and borrowing: pass slices (`&str`, `&[u8]`) rather than forcing callers to allocate `&String` or `&Vec<T>`, and `.clone()` intentionally only when crossing thread, cache, or persistence boundaries.
- Use exhaustive `match` on enums rather than catch-all `_ =>` arms where adding a new variant should trigger a compiler error.
- Use `From` / `TryFrom` for clean conversions between `proxy-core` models and Tauri IPC DTOs.
- Keep `crates/proxy-core` completely free of Tauri or frontend dependencies so unit and integration tests run fast.

### TypeScript

- Prefer `type` / `interface` and plain functions over classes unless encapsulating a stateful resource (like a subscription manager).
- Enforce exhaustive switches on discriminated unions with an `assertNever(value: never): never` helper.
- Avoid `Utils` or `Helpers` dumping grounds; place small domain functions beside the feature or type they operate on.
- Keep React components focused on rendering and user intent; keep rule validation, filtering, and HTTP formatting in pure TypeScript modules that are easy to unit-test.

## 9. Unified and Uniform Formatting & Linting

Formatting and whitespace must be 100% consistent across the codebase and enforced automatically.

- **Rust**: Use `cargo fmt` (`rustfmt`, 4 spaces, never tabs, trailing commas on multi-line constructs) and pass `cargo clippy --all-targets -- -D warnings`.
- **TypeScript**: Use 2 spaces (never tabs), consistent quotes/semicolons/trailing commas via the repository formatter/linter (Biome or Prettier + ESLint), and pass `tsc --noEmit` with zero errors.
- **Automated checks**: Run formatting, lint, type-check, and focused tests before wrapping up any change.

## 10. Use Libraries Instead of Reinventing the Wheel

Do not write custom plumbing for well-solved systems problems. Prefer proven, actively maintained ecosystem crates and packages.

- **Rust**: Rely on established crates (`hudsucker`, `hyper`, `tokio`, `tokio-rustls`, `rcgen`, `moka`, `rusqlite`, `flate2`/`brotli`/`zstd`, `regex`, `globset`, `dashmap`, `thiserror`, `tracing`) instead of hand-rolling TLS, HTTP framing, or compression codecs.
- **TypeScript**: Rely on established UI libraries (`@tanstack/react-virtual`, CodeMirror 6) instead of building custom virtual scrollers or raw code editors.
- **Thin boundaries only**: Wrap a third-party library behind a small domain interface only when it meaningfully simplifies testing or isolates a volatile dependency. Do not create pointless pass-through wrappers.

## 11. General Best Practices

- **Immutability by default**: Prefer `let` over `let mut` in Rust, and `const`, `readonly`, and immutable updates in TypeScript.
- **Fail fast at boundaries**: Validate listen addresses, regex patterns, JSON pointers, and rule configs immediately when received rather than crashing mid-flow.
- **Small, focused functions**: Each function should do one clear job at one level of abstraction.
- **Test real behavior**: Write fast unit tests for rule matchers, mutators, codecs, and pure TypeScript helpers, plus headless Rust integration tests for live HTTP/HTTPS proxying in `proxy-core`.
