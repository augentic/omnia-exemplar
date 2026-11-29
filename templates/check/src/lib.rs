//! Producer gate for the guest template contract.
//!
//! Strictly parses `templates/guest/manifest.yaml`, enforces path safety,
//! requires every `exact` entry to reference its repository-root file in
//! place (`source == target` — no second copy), syntax-checks `seed`
//! templates, holds `crates/clippy.toml` and
//! `templates/guest/core/clippy.toml` to the same disallowed path sets, and
//! holds the `omnia-template` crate's table to the manifest entry for
//! entry, each embedded body the bytes of its source, and the manifest's
//! contract version and digest to the crate.
//!
//! The gate runs inside the standard test suite (`mise run test` /
//! `mise run ci`) via `tests/gate.rs`, and stand-alone through
//! `cargo run --package template-check` — the root `mise.toml` is itself
//! an `exact` template, so no exemplar-only task may be added to it.

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};

use omnia_template::{
    CONTRACT_VERSION, CRATE_LIST_ANCHOR, ENTRIES, HANDLER_LIST_ANCHOR, insert_after,
};
use serde::Deserialize;

const MANIFEST: &str = "templates/guest/manifest.yaml";
const SCHEMA_VERSION: u32 = 5;
const SUBTREE: &str = "templates/guest";
const STEM: &str = "templates/check/fixtures/stem";
const CRATES_CLIPPY: &str = "crates/clippy.toml";
const SEED_CLIPPY: &str = "templates/guest/core/clippy.toml";

// What a slice appends for the fixture stem: its line in each list, after
// the anchor the template names, or at the end of a list file that names
// none. The stem's own files are written whole from `STEM`.
const STEM_LINES: &[(&str, &str, &str)] = &[
    ("Cargo.toml", CRATE_LIST_ANCHOR, "orders = { path = \"crates/orders\" }"),
    ("src/lib.rs", HANDLER_LIST_ANCHOR, "        orders::handlers(),"),
    (
        "crates/common/src/topic.rs",
        "",
        "\n/// An order was placed.\npub const ORDER_PLACED: &str = \"order-placed\";\n/// An order was dispatched.\npub const ORDER_DISPATCHED: &str = \"order-dispatched\";\n",
    ),
];

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "kebab-case")]
struct Manifest {
    schema_version: u32,
    contract_version: u32,
    contract_digest: String,
    assemblies: Assemblies,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Assemblies {
    core: Assembly,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "kebab-case")]
struct Assembly {
    path_mode: String,
    files: Vec<FileEntry>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct FileEntry {
    source: String,
    target: String,
    proof: Proof,
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Deserialize)]
#[serde(rename_all = "lowercase")]
enum Proof {
    Exact,
    Seed,
}

impl Proof {
    const fn name(self) -> &'static str {
        match self {
            Self::Exact => "exact",
            Self::Seed => "seed",
        }
    }
}

impl From<omnia_template::Proof> for Proof {
    fn from(proof: omnia_template::Proof) -> Self {
        match proof {
            omnia_template::Proof::Exact => Self::Exact,
            omnia_template::Proof::Seed => Self::Seed,
        }
    }
}

/// The repository root this crate is checked out under.
///
/// # Panics
///
/// Panics when the crate directory cannot be canonicalized.
#[must_use]
pub fn repo_root() -> PathBuf {
    // templates/check/ -> repository root.
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..").canonicalize().expect("repository root")
}

/// Run every contract check against the repository at `root`.
///
/// # Errors
///
/// Returns `Err` when a required input cannot be read or parsed at all;
/// `Ok` carries the (possibly empty) list of contract violations.
pub fn run(root: &Path) -> Result<Vec<String>, String> {
    let mut failures = Vec::new();

    let manifest: Manifest = parse_yaml(&root.join(MANIFEST))?;
    if manifest.schema_version != SCHEMA_VERSION {
        failures.push(format!(
            "manifest: unsupported schema-version {} (expected {SCHEMA_VERSION})",
            manifest.schema_version
        ));
    }
    if manifest.assemblies.core.path_mode != "content-only" {
        failures.push(format!(
            "manifest: unsupported path-mode `{}`",
            manifest.assemblies.core.path_mode
        ));
    }

    let subtree = PathBuf::from(SUBTREE);

    check_entries(root, &subtree, &manifest, &mut failures);
    check_orphans(root, &subtree, &manifest, &mut failures)?;
    check_crate(root, &manifest, &mut failures);
    check_contract(&manifest, &mut failures);
    check_clippy(root, &mut failures);

    Ok(failures)
}

// The crate's table is the manifest as data, so the two list the same
// entries, the same source read for the same target under the same proof,
// and a row's body is the bytes of the source it names: `scaffold` and
// `restore` write the body, while the checks above read the source. A
// source that cannot be read is reported with the manifest's entry.
fn check_crate(root: &Path, manifest: &Manifest, failures: &mut Vec<String>) {
    let declared: BTreeSet<(&str, &str, Proof)> = manifest
        .assemblies
        .core
        .files
        .iter()
        .map(|entry| (entry.source.as_str(), entry.target.as_str(), entry.proof))
        .collect();
    let embedded: BTreeSet<(&str, &str, Proof)> =
        ENTRIES.iter().map(|entry| (entry.source, entry.path, entry.proof.into())).collect();

    for (source, target, proof) in declared.difference(&embedded) {
        failures.push(format!(
            "manifest: `{source}` -> `{target}` ({}) has no row in the crate's table",
            proof.name()
        ));
    }
    for (source, target, proof) in embedded.difference(&declared) {
        failures.push(format!(
            "omnia-template: `{source}` -> `{target}` ({}) is not a manifest entry",
            proof.name()
        ));
    }

    for entry in ENTRIES {
        if let Ok(on_disk) = fs::read(root.join(entry.source))
            && on_disk != entry.body.as_bytes()
        {
            failures.push(format!(
                "omnia-template: `{}` -> `{}` embeds a body other than its source",
                entry.source, entry.path
            ));
        }
    }
}

fn check_contract(manifest: &Manifest, failures: &mut Vec<String>) {
    if manifest.contract_version != CONTRACT_VERSION {
        failures.push(format!(
            "manifest: contract-version {} is not the crate's contract version {CONTRACT_VERSION}",
            manifest.contract_version
        ));
    }
    let digest = contract_digest();
    if manifest.contract_digest != digest {
        failures.push(format!(
            "manifest: contract-digest `{}` is not `{digest}`, the digest of the crate's files \
             at contract version {CONTRACT_VERSION}",
            manifest.contract_digest
        ));
    }
}

// FNV-1a 64 over each entry, then the two anchors. A length prefix keeps one
// field from running into the next, and this hasher does not move between
// Rust releases.
fn contract_digest() -> String {
    let mut hash = Fingerprint::new();
    for entry in ENTRIES {
        hash.field(entry.path);
        hash.field(Proof::from(entry.proof).name());
        hash.field(role_name(entry.role));
        hash.field(entry.body);
    }
    hash.field(HANDLER_LIST_ANCHOR);
    hash.field(CRATE_LIST_ANCHOR);
    hash.hex()
}

const fn role_name(role: omnia_template::Role) -> &'static str {
    match role {
        omnia_template::Role::Static => "static",
        omnia_template::Role::Listed => "listed",
        omnia_template::Role::Owned => "owned",
    }
}

struct Fingerprint(u64);

impl Fingerprint {
    const OFFSET: u64 = 0xcbf2_9ce4_8422_2325;
    const PRIME: u64 = 0x0000_0100_0000_01b3;

    const fn new() -> Self {
        Self(Self::OFFSET)
    }

    fn field(&mut self, text: &str) {
        let len = u64::try_from(text.len()).expect("a contract field longer than u64::MAX");
        self.write(&len.to_le_bytes());
        self.write(text.as_bytes());
    }

    fn write(&mut self, bytes: &[u8]) {
        for byte in bytes {
            self.0 ^= u64::from(*byte);
            self.0 = self.0.wrapping_mul(Self::PRIME);
        }
    }

    fn hex(self) -> String {
        let hash = self.0;
        format!("{hash:016x}")
    }
}

// Holds `crates/clippy.toml` and `templates/guest/core/clippy.toml` to the
// same disallowed `path` sets across `disallowed-methods`,
// `disallowed-types`, and `disallowed-macros`, ignoring `allow-invalid`
// and `reason`.
fn check_clippy(root: &Path, failures: &mut Vec<String>) {
    let mut read_toml = |rel: &str| -> Option<toml::Value> {
        let Ok(text) = fs::read_to_string(root.join(rel)) else {
            failures.push(format!("{rel}: clippy config unreadable"));
            return None;
        };
        let Ok(value) = toml::from_str(&text) else {
            failures.push(format!("{rel}: clippy config invalid"));
            return None;
        };
        Some(value)
    };
    let (Some(crates), Some(seed)) = (read_toml(CRATES_CLIPPY), read_toml(SEED_CLIPPY)) else {
        return;
    };

    for key in ["disallowed-methods", "disallowed-types", "disallowed-macros"] {
        let crates_paths = disallowed_paths(&crates, key);
        let seed_paths = disallowed_paths(&seed, key);
        for path in crates_paths.difference(&seed_paths) {
            failures.push(format!(
                "{SEED_CLIPPY}: `{key}` lacks `{path}`, which `{CRATES_CLIPPY}` bans"
            ));
        }
        for path in seed_paths.difference(&crates_paths) {
            failures.push(format!(
                "{CRATES_CLIPPY}: `{key}` lacks `{path}`, which `{SEED_CLIPPY}` bans"
            ));
        }
    }
}

fn disallowed_paths<'a>(config: &'a toml::Value, key: &str) -> BTreeSet<&'a str> {
    config
        .get(key)
        .and_then(toml::Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|item| match item {
            toml::Value::String(path) => Some(path.as_str()),
            toml::Value::Table(table) => table.get("path")?.as_str(),
            _ => None,
        })
        .collect()
}

fn parse_yaml<T: serde::de::DeserializeOwned>(path: &Path) -> Result<T, String> {
    let text = fs::read_to_string(path).map_err(|err| format!("{}: {err}", path.display()))?;
    serde_saphyr::from_str(&text).map_err(|err| format!("{}: {err}", path.display()))
}

fn check_entries(root: &Path, subtree: &Path, manifest: &Manifest, failures: &mut Vec<String>) {
    let mut targets = BTreeSet::new();

    for entry in &manifest.assemblies.core.files {
        if !targets.insert(entry.target.as_str()) {
            failures.push(format!("manifest: duplicate target `{}`", entry.target));
        }
        for (label, path) in [("source", &entry.source), ("target", &entry.target)] {
            if is_unsafe(path) {
                failures.push(format!("manifest: unsafe {label} path `{path}`"));
            }
        }
        // cargo probes `.cargo` by name, which a case-insensitive volume
        // answers for any spelling
        let cargo_config =
            |part: std::path::Component<'_>| part.as_os_str().eq_ignore_ascii_case(".cargo");
        if Path::new(&entry.target).components().any(cargo_config) {
            failures.push(format!(
                "manifest: target `{}` configures cargo behind the pins",
                entry.target
            ));
        }

        let Ok(body) = fs::read_to_string(root.join(&entry.source)) else {
            failures.push(format!("manifest: missing source `{}`", entry.source));
            continue;
        };

        match entry.proof {
            Proof::Exact => {
                if entry.source != entry.target {
                    failures.push(format!(
                        "manifest: proof `exact` requires source == target, got `{}` -> `{}` — \
                         exact entries reference the repository-root file in place",
                        entry.source, entry.target
                    ));
                }
            }
            Proof::Seed => {
                if !Path::new(&entry.source).starts_with(subtree) {
                    failures.push(format!(
                        "manifest: seed source `{}` lives outside `{}`",
                        entry.source,
                        subtree.display()
                    ));
                }
                if let Some(err) = syntax_error(&entry.target, &body) {
                    failures.push(format!("{}: output is invalid: {err}", entry.source));
                }
                if Path::new(&entry.target).file_name().is_some_and(|name| name == "Cargo.toml") {
                    check_seed_versions(root, &entry.source, &body, failures);
                }
            }
        }
    }
}

// A seed `Cargo.toml` resolves every crate as the root workspace does, so
// the scaffold compiles nothing the exemplar's own supply-chain gates have
// not seen.
fn check_seed_versions(root: &Path, source: &str, rendered: &str, failures: &mut Vec<String>) {
    let Ok(workspace) = fs::read_to_string(root.join("Cargo.toml"))
        .map_err(|err| err.to_string())
        .and_then(|text| toml::from_str::<toml::Value>(&text).map_err(|err| err.to_string()))
    else {
        failures.push("Cargo.toml: root manifest unreadable".to_string());
        return;
    };
    let Ok(seed) = toml::from_str::<toml::Value>(rendered) else {
        return;
    };
    for failure in seed_dependency_failures(&workspace, &seed) {
        failures.push(format!("{source}: {failure}"));
    }
}

// Every dependency of the seed that does not resolve as the root workspace
// would have it. A dependency has one of three shapes, and anything else
// fails:
//
// - `workspace = true` inherits the seed's own table, checked in its turn
// - a `path` inside the tree is a crate of the tree, which the root does
//   not pin
// - a `version` is the root's pin for that name
//
// Beside its shape a dependency sets feature keys alone. The admitted keys
// are a closed list, so `package`, `git`, `registry`, `branch`, `rev`, and
// `tag` each fail whatever the version reads, as does a `[replace]` table.
// A `[patch]` table is held to the root workspace's for the crates the seed
// pins.
fn seed_dependency_failures(workspace: &toml::Value, seed: &toml::Value) -> Vec<String> {
    const SHAPE_KEYS: [&str; 3] = ["workspace", "path", "version"];
    const FEATURE_KEYS: [&str; 3] = ["features", "default-features", "optional"];
    let pins = workspace.get("workspace").and_then(|w| w.get("dependencies"));
    let mut failures = seed_patch_failures(workspace, seed);

    if seed.get("replace").is_some() {
        failures.push("`[replace]` retargets crates behind the pins".to_string());
    }

    for (name, spec) in dependency_tables(seed) {
        let table = spec.as_table();
        let mut keys = table.into_iter().flat_map(toml::Table::keys).map(String::as_str);
        if let Some(key) = keys.find(|key| !SHAPE_KEYS.contains(key) && !FEATURE_KEYS.contains(key))
        {
            failures.push(format!("`{name}` sets `{key}`, which a seed dependency never does"));
            continue;
        }

        let key = |key: &str| table.and_then(|table| table.get(key));
        let inherits = key("workspace").and_then(toml::Value::as_bool) == Some(true);
        let path = key("path").and_then(toml::Value::as_str);
        let root_spec = pins.and_then(|pins| pins.get(&name));
        let pinned = root_spec.and_then(version);
        match (inherits, path, version(spec)) {
            (true, None, None) => {}
            (false, Some(path), None) if is_unsafe(path) => {
                failures.push(format!("`{name}` is a path outside the tree"));
            }
            (false, Some(_), None) => {
                if let Some(pinned) = pinned {
                    failures.push(format!("`{name}` is a path, the root pins {pinned:?}"));
                }
            }
            (false, None, Some(actual)) => match (root_spec, pinned) {
                (Some(root_spec), Some(expected)) if expected == actual => {
                    let include_default = default_features(spec) && !default_features(root_spec);
                    let seed_features = features(spec, include_default);
                    let root_features = features(root_spec, include_default);
                    if !seed_features.is_subset(&root_features) {
                        let seed_list: Vec<&str> = seed_features.into_iter().collect();
                        let root_list: Vec<&str> = root_features.into_iter().collect();
                        failures.push(format!(
                            "`{name}` enables {seed_list:?}, the root pins {root_list:?}"
                        ));
                    }
                }
                (_, Some(expected)) => {
                    failures.push(format!("`{name}` pins {actual:?}, the root pins {expected:?}"));
                }
                (_, None) => {
                    failures.push(format!("`{name}` is not a pin of the root workspace"));
                }
            },
            _ => failures.push(format!(
                "`{name}` is none of an inherited pin, a path in the tree, or a version"
            )),
        }
    }
    failures
}

// Holds a seed's `[patch]` table to the root workspace's for the crates the
// seed pins: a member manifest carries none, and the workspace manifest
// patches a crate if and only if the seed pins it and the root patches it
// the same way.
fn seed_patch_failures(workspace: &toml::Value, seed: &toml::Value) -> Vec<String> {
    if seed.get("workspace").is_none() {
        if seed.get("patch").is_some() {
            return vec!["`[patch]` retargets crates behind the pins".to_string()];
        }
        return Vec::new();
    }

    let seed_pins =
        seed.get("workspace").and_then(|w| w.get("dependencies")).and_then(toml::Value::as_table);
    let root_patches = workspace.get("patch").and_then(toml::Value::as_table);
    let seed_patches = seed.get("patch").and_then(toml::Value::as_table);
    let mut failures = Vec::new();

    for (registry, entries) in seed_patches.into_iter().flatten() {
        let Some(seed_entries) = entries.as_table() else {
            failures.push(format!("`[patch.{registry}]` is not a table"));
            continue;
        };
        let root_entries =
            root_patches.and_then(|p| p.get(registry)).and_then(toml::Value::as_table);
        for (name, actual) in seed_entries {
            if !seed_pins.is_some_and(|pins| pins.contains_key(name)) {
                failures.push(format!(
                    "`[patch.{registry}]` patches `{name}`, which is not a pin of the seed \
                     workspace"
                ));
                continue;
            }
            match root_entries.and_then(|r| r.get(name)) {
                None => failures
                    .push(format!("`[patch.{registry}]` retargets `{name}` behind the pins")),
                Some(expected) if actual != expected => failures.push(format!(
                    "`[patch.{registry}]` patches `{name}` as {actual}, the root patches it as \
                     {expected}"
                )),
                Some(_) => {}
            }
        }
    }

    for (registry, entries) in root_patches.into_iter().flatten() {
        let Some(root_entries) = entries.as_table() else {
            continue;
        };
        let seed_entries =
            seed_patches.and_then(|p| p.get(registry)).and_then(toml::Value::as_table);
        for name in root_entries.keys() {
            if seed_pins.is_some_and(|pins| pins.contains_key(name))
                && seed_entries.and_then(|s| s.get(name)).is_none()
            {
                failures.push(format!(
                    "`{name}` is patched in the root workspace (`[patch.{registry}]`), not in the \
                     seed"
                ));
            }
        }
    }

    failures
}

/// Every `[dependencies]`-shaped table in a manifest, the workspace's and
/// the target-gated ones included, flattened to `(name, spec)`.
fn dependency_tables(manifest: &toml::Value) -> Vec<(String, &toml::Value)> {
    const KINDS: [&str; 3] = ["dependencies", "dev-dependencies", "build-dependencies"];
    let mut tables = Vec::new();
    if let Some(table) = manifest
        .get("workspace")
        .and_then(|workspace| workspace.get("dependencies"))
        .and_then(toml::Value::as_table)
    {
        tables.push(table);
    }
    for kind in KINDS {
        if let Some(table) = manifest.get(kind).and_then(toml::Value::as_table) {
            tables.push(table);
        }
    }
    if let Some(targets) = manifest.get("target").and_then(toml::Value::as_table) {
        for target in targets.values() {
            for kind in KINDS {
                if let Some(table) = target.get(kind).and_then(toml::Value::as_table) {
                    tables.push(table);
                }
            }
        }
    }
    tables
        .into_iter()
        .flat_map(|table| table.iter().map(|(name, spec)| (name.clone(), spec)))
        .collect()
}

fn version(spec: &toml::Value) -> Option<String> {
    match spec {
        toml::Value::String(version) => Some(version.clone()),
        toml::Value::Table(table) => table.get("version")?.as_str().map(str::to_owned),
        _ => None,
    }
}

fn default_features(spec: &toml::Value) -> bool {
    spec.as_table()
        .and_then(|table| table.get("default-features"))
        .and_then(toml::Value::as_bool)
        .unwrap_or(true)
}

fn features(spec: &toml::Value, include_default: bool) -> BTreeSet<&str> {
    let mut set: BTreeSet<&str> = spec
        .as_table()
        .and_then(|table| table.get("features"))
        .and_then(toml::Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(toml::Value::as_str)
        .collect();
    if include_default && default_features(spec) {
        set.insert("default");
    }
    set
}

/// Write every manifest entry under `dest`: the project a consumer build
/// starts from.
///
/// # Errors
///
/// Returns `Err` when the manifest or a source cannot be read, when an
/// entry's path is absolute or climbs out of its root, or when a target
/// cannot be written.
pub fn scaffold(root: &Path, dest: &Path) -> Result<(), String> {
    let manifest: Manifest = parse_yaml(&root.join(MANIFEST))?;

    for entry in &manifest.assemblies.core.files {
        if is_unsafe(&entry.source) || is_unsafe(&entry.target) {
            return Err(format!("manifest: unsafe path `{}` -> `{}`", entry.source, entry.target));
        }
        let source = root.join(&entry.source);
        let body =
            fs::read_to_string(&source).map_err(|err| format!("{}: {err}", source.display()))?;
        let target = dest.join(&entry.target);
        if let Some(parent) = target.parent() {
            fs::create_dir_all(parent).map_err(|err| format!("{}: {err}", parent.display()))?;
        }
        fs::write(&target, body).map_err(|err| format!("{}: {err}", target.display()))?;
    }
    Ok(())
}

/// Write the fixture stem into a rendered scaffold at `dest`, as a slice
/// writes one: its crate whole under `crates/orders/`, and its line in each
/// list.
///
/// # Errors
///
/// Returns `Err` when a fixture file cannot be read or written, or when a
/// list file lacks the anchor its line follows.
pub fn stem(root: &Path, dest: &Path) -> Result<(), String> {
    let fixture = root.join(STEM);
    let mut files = Vec::new();
    walk(&fixture, &mut files)?;
    for file in files {
        let relative = file.strip_prefix(&fixture).map_err(|err| err.to_string())?;
        let target = dest.join(relative);
        if let Some(parent) = target.parent() {
            fs::create_dir_all(parent).map_err(|err| format!("{}: {err}", parent.display()))?;
        }
        fs::copy(&file, &target).map_err(|err| format!("{}: {err}", target.display()))?;
    }

    for (path, anchor, line) in STEM_LINES {
        let file = dest.join(path);
        let text = fs::read_to_string(&file).map_err(|err| format!("{}: {err}", file.display()))?;
        let appended = if anchor.is_empty() {
            format!("{text}{line}")
        } else {
            insert_after(&text, anchor, line)
                .ok_or_else(|| format!("{path}: the list lacks its anchor {anchor:?}"))?
        };
        fs::write(&file, appended).map_err(|err| format!("{}: {err}", file.display()))?;
    }
    Ok(())
}

/// Absolute or parent-traversing paths never belong in the manifest.
fn is_unsafe(path: &str) -> bool {
    Path::new(path).is_absolute() || path.split('/').any(|segment| segment == "..")
}

/// Files under the seed directory that the manifest does not map are dead
/// weight the adapter's runtime scaffold would also reject.
fn check_orphans(
    root: &Path, subtree: &Path, manifest: &Manifest, failures: &mut Vec<String>,
) -> Result<(), String> {
    let listed: BTreeSet<PathBuf> =
        manifest.assemblies.core.files.iter().map(|entry| PathBuf::from(&entry.source)).collect();
    let core_dir = root.join(subtree).join("core");
    let mut files = Vec::new();
    walk(&core_dir, &mut files)?;
    for file in files {
        let relative = file.strip_prefix(&core_dir).map_err(|err| err.to_string())?;
        let relative = subtree.join("core").join(relative);
        if !listed.contains(&relative) {
            failures.push(format!("{}: not listed in the manifest (orphan)", relative.display()));
        }
    }
    Ok(())
}

// Every file beneath `dir`, hidden directories included, since a seed body
// sits at its target's own path and `.github/` is one.
fn walk(dir: &Path, files: &mut Vec<PathBuf>) -> Result<(), String> {
    let entries = fs::read_dir(dir).map_err(|err| format!("{}: {err}", dir.display()))?;
    for entry in entries {
        let entry = entry.map_err(|err| format!("{}: {err}", dir.display()))?;
        let path = entry.path();
        if path.is_dir() {
            walk(&path, files)?;
        } else {
            files.push(path);
        }
    }
    Ok(())
}

/// Parse output by target extension; `None` means valid or not a checked
/// format.
fn syntax_error(target: &str, rendered: &str) -> Option<String> {
    let extension = Path::new(target).extension().and_then(|ext| ext.to_str());
    match extension {
        Some("toml") => toml::from_str::<toml::Value>(rendered).err().map(|err| err.to_string()),
        Some("json") => {
            serde_json::from_str::<serde_json::Value>(rendered).err().map(|err| err.to_string())
        }
        Some("yaml" | "yml") => {
            serde_saphyr::from_str::<serde_json::Value>(rendered).err().map(|err| err.to_string())
        }
        _ => None,
    }
}
