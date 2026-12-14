## 0.2.0

Unreleased

### Added

- `omnia_template::CONTRACT_VERSION`, at contract version 1.
- A consumer takes the template at a release tag.
- A guest started before contract version 1 takes the template's static files and root `Cargo.toml`. It then drops the capability type from `router` and every handler, and `router`'s argument, calling the SDK's module for each capability instead. It adds `RELEASES.md` and `supply-chain/imports.lock` once, and runs `mise run vet-regen`.

### Changed

- A guest started from the template gets a `rust-analyzer.toml` in place of `.vscode/settings.json`, so any editor running rust-analyzer analyses it for `wasm32-wasip3` and checks it with clippy. The guest owns the file. A guest started earlier may keep or delete its `.vscode/settings.json`, which the template no longer reads.
- The exemplar and guest template use Omnia 0.39.0. Production hosts can pair it with Omnia Backends 0.33.0.
- `gtfs-adapter` keeps each train's decoded Block Management allocation, including empty answers, in its own state for twenty seconds instead of relying on omnia's HTTP response cache. Fleet lookups still use the HTTP cache.
- `pulse-adapter` acknowledges and counts an update more than a minute old, and `gtfs-adapter` a sign-on already applied or superseded, where each rejected them as bad requests.

### Fixed

- The workspace and the guest template's root `Cargo.toml` take `serde_json` 1.0.157, past RUSTSEC-2026-0649 and RUSTSEC-2026-0650, and the latest `http` and `jiff`. The workspace also takes `serde-saphyr` 3.0 and the latest `toml`.
- `gtfs-adapter` applies a sign-on retried after a failed lookup, where it rejected it as outdated.
- A guest started from the template gets a `RELEASES.md` and a `supply-chain/imports.lock`. It owns its supply-chain files, release notes and version, and no longer allows Augentic's private crate feed. A guest started earlier adds the two files once and runs `mise run vet-regen`.

---

Release notes for previous releases can be found on the respective release
branches of the repository.

<!-- ARCHIVE_START -->
* [0.1.x](https://github.com/augentic/omnia-exemplar/blob/release-0.1.0/RELEASES.md)
