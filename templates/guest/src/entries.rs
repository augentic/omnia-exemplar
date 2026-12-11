//! The manifest's entries as data, each with its body embedded and how a tree holds it.

/// How a file of the template is proven, the manifest's `proof`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Proof {
    /// The repository-root file at the entry's path, read in place and
    /// carrying no token, so this repository's green CI is its proof.
    Exact,
    /// A project-start baseline under `templates/guest/core/` at the
    /// entry's path, which the consuming project evolves and the gate
    /// syntax-checks.
    Seed,
}

/// How a tree built from the template holds a file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Role {
    /// Scaffolded once and never edited: [`drift`](crate::drift) and
    /// [`restore`](crate::restore) hold the file to its body byte for byte.
    Static,
    /// Holds a list a slice appends its lines to, the text around the list
    /// fixed. The file is never held whole; the root `Cargo.toml` alone is
    /// held outside its lists, by [`Manifest`](crate::Manifest).
    Listed,
    /// Laid once and then left to the guest.
    ///
    /// [`scaffold`](crate::scaffold) writes the file when the tree lacks it.
    /// [`drift`](crate::drift) and [`restore`](crate::restore) never read it,
    /// and the file holds no list.
    Owned,
}

/// The opening delimiter of the `Handlers` list in `src/lib.rs` and each stem's `src/lib.rs`.
///
/// A stem's or part's `<name>::handlers()` entry is inserted into the
/// array opened by this anchor with [`insert_after`](crate::insert_after).
pub const HANDLER_LIST_ANCHOR: &str = "Handlers::from([";

/// One entry of the manifest: where its body is read from, where it goes, its proof, and its role.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Entry {
    /// The repository-relative file the body is read from, the manifest's
    /// `source`.
    pub source: &'static str,
    /// The `/`-separated path of the file, relative to the tree's root, the
    /// manifest's `target`.
    pub path: &'static str,
    /// The whole content the file holds when the template scaffolds it, the
    /// `source` embedded at compile time.
    pub body: &'static str,
    /// How the file is proven.
    pub proof: Proof,
    /// How a tree holds the file.
    pub role: Role,
}

// The root manifest is the one body a rule of the crate reads on its own,
// so it is embedded by name and the table carries the same string.
pub const ROOT_MANIFEST: &str =
    include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/core/Cargo.toml"));

// The two macros spell an entry's proof by where its body is read from:
// an `exact` body is the repository-root file two directories up from
// this package, a `seed` body sits under `core/` at the entry's path.
macro_rules! exact {
    ($path:literal, $role:expr) => {
        Entry {
            source: $path,
            path: $path,
            body: include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../", $path)),
            proof: Proof::Exact,
            role: $role,
        }
    };
}

macro_rules! seed {
    ($path:literal, $role:expr) => {
        Entry {
            source: concat!("templates/guest/core/", $path),
            path: $path,
            body: include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/core/", $path)),
            proof: Proof::Seed,
            role: $role,
        }
    };
}

/// Version of the guest template contract.
///
/// Only a change that could break a guest started under the previous
/// number raises it.
pub const CONTRACT_VERSION: u32 = 1;

/// Every entry of `templates/guest/manifest.yaml`, sorted by path.
///
/// The `template-check` gate holds this table to the manifest, entry for
/// entry, and each body is the entry's `source` embedded at compile time.
///
/// The tree is the root-package guest this repository teaches:
///
/// - the root package `guest` is the component, exporting WASI HTTP and
///   WASI Messaging; `src/lib.rs` builds the router from the handler list,
///   one entry per stem after [`HANDLER_LIST_ANCHOR`], built natively by
///   the rungs under `tests/`; the file is listed, so the rungs rather than
///   the hold pin its router;
/// - `crates/common` holds the topic table every stem shares;
/// - `examples/runtime.rs` is the local host behind the `host` feature;
/// - the rest is the tooling this repository runs under, the toolchain,
///   the formatter, lint, deny, and vet configuration, the editor's
///   analysis settings, the task runner, and the workflows.
pub static ENTRIES: &[Entry] = &[
    exact!(".github/dependabot.yml", Role::Static),
    exact!(".github/workflows/audit.yaml", Role::Static),
    exact!(".github/workflows/ci.yaml", Role::Static),
    exact!(".github/workflows/patch.yaml", Role::Static),
    seed!(".github/workflows/publish.yaml", Role::Static),
    exact!(".github/workflows/release.yaml", Role::Static),
    exact!(".gitignore", Role::Static),
    Entry {
        source: "templates/guest/core/Cargo.toml",
        path: "Cargo.toml",
        body: ROOT_MANIFEST,
        proof: Proof::Seed,
        role: Role::Listed,
    },
    exact!("Makefile", Role::Static),
    seed!("RELEASES.md", Role::Owned),
    seed!("clippy.toml", Role::Static),
    exact!("crates/common/Cargo.toml", Role::Static),
    exact!("crates/common/src/lib.rs", Role::Static),
    seed!("crates/common/src/topic.rs", Role::Listed),
    seed!("deny.toml", Role::Static),
    seed!("examples/runtime.rs", Role::Static),
    exact!("mise.toml", Role::Static),
    seed!("rust-analyzer.toml", Role::Owned),
    exact!("rust-toolchain.toml", Role::Static),
    exact!("rustfmt.toml", Role::Static),
    seed!("src/lib.rs", Role::Listed),
    exact!("supply-chain/README.md", Role::Static),
    seed!("supply-chain/audits.toml", Role::Owned),
    seed!("supply-chain/config.toml", Role::Owned),
    seed!("supply-chain/imports.lock", Role::Owned),
    exact!("taplo.toml", Role::Static),
    exact!("tests/messaging.rs", Role::Static),
    exact!("tests/routes.rs", Role::Static),
];

/// Returns the entry at `path`, a `/`-separated path relative to the tree's root.
#[must_use]
pub fn entry(path: &str) -> Option<&'static Entry> {
    ENTRIES.iter().find(|entry| entry.path == path)
}
