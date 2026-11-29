## 0.2.0

Unreleased

### Changed

- `pulse-adapter` acknowledges and counts an update more than a minute old, and `gtfs-adapter` a sign-on already applied or superseded, where each rejected them as bad requests.

### Fixed

- `gtfs-adapter` applies a sign-on retried after a failed lookup, where it rejected it as outdated.
- A guest started from the template gets a `RELEASES.md` and a `supply-chain/imports.lock`. It owns its supply-chain files, release notes and version, and no longer allows Augentic's private crate feed. A guest started earlier adds the two files once and runs `mise run vet-regen`.

---

Release notes for previous releases can be found on the respective release
branches of the repository.

<!-- ARCHIVE_START -->
* [0.1.x](https://github.com/augentic/omnia-exemplar/blob/release-0.1.0/RELEASES.md)
