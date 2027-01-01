# Omnia Exemplar — Agent Instructions

The reference guest for [omnia](https://github.com/augentic/omnia) services, and the source of the guest template under `templates/guest`. [README.md](README.md) is the guide: the [architecture](README.md#architecture), the [crate map](README.md#crate-map), [how to add a handler](README.md#adding-a-new-handler), [what to copy and what not to](README.md#copy-this-not-that), the [testing rungs](README.md#testing), the [guest template contract](README.md#guest-template-contract), the [development loop](README.md#development), and [delivery semantics](README.md#delivery-semantics). The rules below are the organisation's shared conventions; where the README is more specific, it governs.

Specification: `README.md`, each `README.md` under `crates/`, `templates/guest/README.md`, `templates/guest/manifest.schema.json`, and the rustdoc of `omnia-template`'s public API under `templates/guest/src/`.

## A generated guest

For which crate shows which pattern, read the README's [crate map](README.md#crate-map) and [Copy this, not that](README.md#copy-this-not-that).

These rules hold for a guest laid from `templates/guest`. Inside this repository, the template's static files are edited under `templates/guest/core/` and embedded with `include_str!` by design.

- **Delivery**: a messaging handler acknowledges and counts a message that is late, repeated, or superseded, and rejects only one that is malformed or dated in the future. It stores its record of what it applied only once that work succeeds, so a retry after a failure runs in full.
- **Handler signature & stem entry**: an HTTP handler is a plain axum handler, `pub(crate) async fn name(Json(input): Json<Input>) -> omnia_sdk::Result<Json<Output>>`, over axum's `Path`, `Query`, `Json`, or `Bytes` extractors alone; a messaging handler is `pub(crate) async fn name(input: Input) -> omnia_sdk::Result<Output>`, taking a leading `ctx: Context` only when it reads the delivery's metadata; a handler is generic over nothing and reaches the host through the `omnia-sdk` module for the interface (`keyvalue::default()`, `sql::default()`, `http::get` and `http::post`, `messaging::default()` and `Client::send`, `identity::open`, ...); `crates/<stem>/src/lib.rs` holds only `pub mod <part>;` and `pub fn handlers() -> Handlers` returning `Handlers::from([..])`, and the root `src/lib.rs` lists one `<stem>::handlers(),` per stem; a part's `pub(crate) fn handlers() -> Handlers` binds a route with `Handlers::new().route(PATH, post(handler))` and a topic with `.topic(topic::X, handler)` (JSON) or `.topic_with(topic::X, handler, decode)`; a stem's `guest.rs` exports its `handlers()` as one component, which its `build.rs` compiles through `omnia_test::build::Components` for the suites under `tests/`.
- **Settings**: A part that reads required configuration declares one `#[derive(Settings)]` struct (`pub struct <Part>Settings`, private fields, a `//` per field saying what the key is for) and calls `<Part>Settings::load().await?`; a field's key is its name upper-cased behind an optional `#[setting(prefix = "..")]`, or `#[setting(key = "..")]` outright. Its `KEYS` are what `tests/component.rs` seeds. An optional setting stays a direct `config::get` read.
- **Direct SQL & DocStore types**: Write parameterized SQL directly over `Database::query_as` / `Database::query_opt` / `Database::exec` (a `&str` statement with `$1`, `$2`, … placeholders and `sql::params![..]`, or a `&[Value]` built at run time) on the `default` database, `sql::default()`; `sql::open(name)` opens another database the deployment declares. A record type derives `omnia_sdk::sql::FromRow` and is read with `Database::query_as`; a single column is a one-element tuple, `query_opt::<(i64,)>`. Statements that stand or fall together run in `Database::transaction(async |tx| ..)`, and a helper called both inside and outside one takes `&impl Executor`. Import `omnia_sdk::sql::{self, Executor, FromRow, Value}` and `omnia_sdk::docstore::*` from `omnia-sdk`; an `omnia-wasi-*` crate is only ever a stem's target-gated dev-dependency, for its suites.
- **Routes, status codes & cache-aside**: Bind routes with `axum::routing::{get, post, put, delete}`; read a path parameter with `Path<T>` (typed, so an integer id is `Path<i64>`), a query string with `Query<T>`, a JSON body with `Json<T>`, and a non-JSON body with `Bytes`. A reply with a status other than `200` is a `(StatusCode, Json<T>)` tuple; a non-JSON reply or error implements `IntoResponse` itself. A JSON value in a key-value bucket is read with `Bucket::get_json` and written with `Bucket::set_json`, whose TTL is a `std::time::Duration` (the cache-aside pattern); a key is portable, `.`-separated segments of ASCII letters, digits, `_`, and `-`, so a request value that becomes a segment is checked first and refused with `bad_request!`. A JSON message is `Message::json(&value)?`, with `.with_key(..)` for its partition key.
- **Upstream HTTP & errors**: Build a request with `omnia_sdk::http::{get, post, put, patch, delete}`, adding `.header(..)`, `.bearer(token)`, or `.json(&body)`, and read a JSON reply with `.fetch_json()` (a non-2xx status or an unparseable body is a `502`); use `.fetch()` plus `!response.status().is_success()` -> `Err(bad_gateway!(..))` only where a status needs its own handling. A typed `omnia-sdk` helper returns `omnia_sdk::Result`, and `?` converts a raw call's `types::Error` into `omnia_sdk::Error`, so a module error type takes one `From<omnia_sdk::Error>` to propagate both. Where the specification names a `400` reason code, call `omnia_sdk::Error::bad_request("<reason>", description)` (`bad_request!` uses the default code `bad_request`, and the wire body `{"error": "<code>", "message": ".."}` reads `code`); answer a version or state conflict with `conflict!` (a `409`); use a module error type implementing `IntoResponse` for a status outside `400`/`404`/`409`/`500`/`502`, or for a body carrying domain fields.
- **Template hold (`omnia-template`) & host boundary (`clippy.toml`)**: Never edit `Role::Static` files (`crates/common/src/lib.rs` and `tests/routes.rs` included — declare per-part settings locally). `std::env`, `std::fs`, `std::net`, `std::thread`, `std::time::{SystemTime, Instant}`, `tokio::spawn`, `tokio::time`, and `OnceLock`/`LazyLock` are `forbid`den; use `jiff::Timestamp::now()` for wall-clock timestamps and `uuid::Uuid::new_v4()` for ids.

## Git

During implementation, leave changes uncommitted. A maintainer's invocation of `/merge` (including the **Merge Changes** action) is explicit authorization for that session and the work identified by the thread. No separate confirmation is required. Follow the merge runbook to sign and sign off the intended commits, push the topic branch, open or update its pull request, and push in-scope CI or review fixes to that same branch.

This authorization does not include pushing directly to `main` or a release branch, force-pushing, merging or closing the pull request, enabling auto-merge, or deleting a branch. Outside `/merge`, never commit, push, open or close a pull request, or delete a branch, in this repository or a sibling checkout, unless the maintainer explicitly authorizes the named work for this session. Do not put these actions in a plan or to-do list. Approval to complete a plan is not Git authorization.

Leave `RELEASES.md` to the release workflows. Describe user-visible changes, breaking changes and migration steps in the PR summary. Review generated notes on the release branch before publication.

## Issues

An issue is written for the maintainer first and the implementer second. Read [`/define`](.agents/skills/define/SKILL.md) before creating, editing or rewriting one. The comment rules under Code style apply to code, not to issue text.

- The glossary is omnia's [docs/glossary.md](https://github.com/augentic/omnia/blob/main/docs/glossary.md).
- Until 1.0, a vulnerability is a public issue labelled `security`, fixed as an ordinary bug. A private advisory is only for a finding the maintainer chooses to embargo.
- An issue labelled `breaking`, `cross-repo` or `security`, or one spanning more than one area, is planned locally with the maintainer, never resolved by a cloud agent alone.
- Name `Cargo.lock` in the issue's scope block if the change touches it.
- Require independent issue approval before `/code` claims or implements an issue. Approval label: `approved`.

Before you plan an issue with the maintainer, check that its claims still hold on `main`. Where one does not, correct the body so it stays a current statement, and comment on the issue saying what changed and why.

When you implement an issue on your own, check its claims the same way, but never edit it. Tell drift from substance. Drift is a stale claim that changes neither the fix nor an Accepted when item, such as a moved line or a renamed private item: note it in the pull request and carry on. Substance is a stale claim that changes the fix or an Accepted when item, or a fix that is no longer the best one: comment on the issue saying why and stop, without editing the issue or implementing.

## Code style

clippy (`make lint`) and nightly rustfmt (`make fmt`) are the style gate; beyond them and the rules below, match the surrounding code.

- Suppress a lint with `#[expect(lint, reason = "…")]` at the smallest scope, never `#[allow]`.
- `<module>.rs` plus `<module>/<child>.rs`; `mod.rs` only under `tests/support/`.
- Order a module top-down. Primary `pub` entry-point fns and top-level types come first. A type's inherent `impl`, trait `impl`s, and child types follow it immediately before the next top-level item. A private helper sits immediately below its first caller, and `#[cfg(test)] mod tests` sits last.
- A fn over a type is that type's method, not a free fn taking it as its first argument, where the type's module declares the fn or the fn is a plain lookup or predicate on the type. A constructor is an associated fn. A policy `const` sits beside the type whose method reads it. Values several fns thread through every call become one struct whose methods they are. A fn stays free when it is pure over primitives and iterators, or when it is one module's rule applied to another module's type.

Comments follow the conventions `std`, `serde`, and `tokio` converge on: docs state the observable contract for the crate's user, never the body's mechanics.

- `///` goes on the public API only — the `pub` types, fns, fields, variants, and re-exports a user of the crate can reach — never on a private or `pub(crate)` item, an `impl` block, or a trait-impl method. A clap field's `///` is its `--help` text. A doc opens with one summary sentence (about fifteen words, full stop), then a blank line, then short sentences and bullet lists. `# Examples` holds compiled doctests, for non-obvious usage only; `# Errors` names each class the caller matches on, linked; `# Panics` the rest. Every item mentioned is an intra-doc link. No mechanics, history, or migration notes. A `//!` says what a module is for, in the same shape.
- A private item takes a `//` only for what a senior developer would not see from its name and signature: a constraint, a why, an invariant. Most carry nothing. No restatements, match-arm labels, or body paraphrases.
- Inside a body, a `//` is a section header: lowercase, no full stop, above a blank-line-separated block, naming what the block achieves, so the headers read together outline the fn. A fn readable at a glance carries none, and a header never narrates the line beneath it. The one in-body explanation is `// HACK: …`, for a trick a senior would not see through.
- A test fn takes `//`, never `///`, and only for rationale its scenario name and assertions do not expose.
- No commented-out code.
- Every sentence earns its place and reads once: short plain sentences, one idea each; three or more things are a bullet list, not a colon-and-dash clause; no chained em-dashes, nested parentheticals, or semicolon runs; each fact has one home across `//!`, `///`, and `//`. A comment is as long as its why takes and no longer — concise is not dense, and readable is not verbose.

## Testing

Tests drive the public boundary: a behaviour is asserted through what a user of the product or crate can reach, over scripted doubles rather than a live filesystem, network, or model, never through private internals. A suite below the root survives only for an independent library contract; a unit test only for a branch no public boundary reaches. A test fn names the scenario (`gen_spec`, `no_sources`), never the outcome. Scripted doubles are strict: script exactly the exchanges a run consumes.

## Pull request checks

During `/merge`, report the checks the implementation ran, with the revision they ran on; do not require a second local suite for submission or repair. The following checks must pass on the actual PR head: `ci / Format`, `ci / Clippy`, `ci / Test`, `ci / Docs`, `ci / Deny` and `ci / Vet`, and `Claude Approvals` on a pull request to `main`.

[Claude Approvals](.claude/approvals.yml) runs in enforce mode. A change normally needs two people. When Claude Code Review passes, one is enough and Claude can submit the approving review. A change to the policy, the governance and contribution rules, agent instructions, skills, lint or format gates, or other review, build or publishing rules always needs approval from a maintainer who is not an author. Report a missing human approval to the maintainer rather than trying to fix it with a push.

CodeQL and automated reviews (Claude Code Review, Cursor Bugbot and Codex) are informational. A neutral result does not block on its own, but only a passing Claude Code Review lowers the approval requirement. Read their findings even when the check is neutral. Wait for reviews in progress and address actionable findings before reporting green. Green checks do not replace an approving review.

## Commands

All from the repository root through `make` ([`Makefile`](Makefile) → mise). The tasks are the shared `mise/rust.toml` of [`augentic/toolkit`](https://github.com/augentic/toolkit), pinned in [`mise.toml`](mise.toml) to the tag every `uses:` under `.github/workflows/` names; bump both together in one pull request.

```bash
make ci # exactly the CI jobs: fmt-check + lint + test + test-docs + docs + vet + deny  — run before handing over
make check # local advisories: audit + fmt (rewrites) + lint + outdated + deps
make test # cargo nextest run --locked --workspace --all-features, under -Dwarnings
make lint # lint-host (cargo clippy --workspace --all-targets --all-features, then cargo hack --each-feature), then lint-wasm (the same over every lib, bin and example for wasm32-wasip3 — never tests)
make fmt # cargo +nightly fmt --all
make vet-regen # regenerate cargo-vet imports/exemptions/unpublished, then vet
make cov # cargo llvm-cov nextest --workspace --all-features --summary-only
```

Each checkout builds into its own `target/`; only `.env` is linked. Never point `CARGO_TARGET_DIR` or `--target-dir` outside the checkout, or at another checkout. A checkout's `target/` may be deleted at any time, so nothing that must survive lives there. Builds keep no incremental cache or debugging information; `CARGO_PROFILE_DEV_DEBUG=2` restores full debugging information for one command.

If `make ci` cannot run, say exactly why and which checks ran instead.

