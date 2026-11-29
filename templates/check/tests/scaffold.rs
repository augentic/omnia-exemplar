//! The scaffold proof: a project rendered from the manifest passes the
//! checks a build is held to, bare and with one stem written in, with no
//! hand edits.
//!
//! The scaffold builds against the same omnia the exemplar does: it is
//! rendered under the repository's own `target/`, so the repository's cargo
//! configuration reaches it, and the root lockfile seeds its own, so every
//! dependency resolves to the exemplar's exact revision. The native checks
//! share the exemplar's target directory so dependencies compile once; both
//! packages are `guest`, so the `libguest` the exemplar uplifts to
//! `target/debug` is the scaffold's after a run, which nothing reads. The
//! component is built under a target directory of its own, since the
//! exemplar's holds no `wasm32-wasip3` build to share and the one artifact
//! asserted must be this render's.

#![cfg(not(miri))]

use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::{env, fs};

// The checks are the omnia target adapter's verify over an integrated tree,
// so a template that passes here bare passes a wave whose slices wrote
// nothing, and one that passes with the fixture stem written in accepts a
// slice's line in each list and a stem's crate under the workspace lints.
// Every feature is on, as CI has it, so the `host` example compiles too.
#[test]
fn rendered_scaffold() {
    let root = template_check::repo_root();
    let target_dir =
        env::var_os("CARGO_TARGET_DIR").map_or_else(|| root.join("target"), PathBuf::from);
    let dest = root.join("target/template-scaffold");
    if dest.exists() {
        fs::remove_dir_all(&dest).expect("stale scaffold removed");
    }

    template_check::scaffold(&root, &dest).expect("scaffold renders");
    fs::copy(root.join("Cargo.lock"), dest.join("Cargo.lock")).expect("lockfile seeded");
    checks(&dest, &target_dir);
    release_notes(&dest);

    template_check::stem(&root, &dest).expect("the fixture stem is written");
    checks(&dest, &target_dir);
}

// The shape Create Release and Publish Release edit: the version under way,
// then `Unreleased`, a rule, and the archive marker below it.
fn release_notes(dest: &Path) {
    let cargo = fs::read_to_string(dest.join("Cargo.toml")).expect("the manifest");
    let manifest: toml::Value = toml::from_str(&cargo).expect("the manifest parses");
    let version = manifest
        .get("workspace")
        .and_then(|workspace| workspace.get("package"))
        .and_then(|package| package.get("version"))
        .and_then(toml::Value::as_str)
        .expect("the version under way");
    let notes = fs::read_to_string(dest.join("RELEASES.md")).expect("the notes");
    let lines: Vec<&str> = notes.lines().collect();
    let heading = format!("## {version}");
    assert_eq!(lines.first().copied(), Some(heading.as_str()));
    let unreleased = lines.iter().position(|line| *line == "Unreleased").expect("`Unreleased`");
    let rule = lines.iter().position(|line| *line == "---").expect("the rule");
    let marker =
        lines.iter().position(|line| *line == "<!-- ARCHIVE_START -->").expect("the marker");
    assert!(unreleased > 0 && unreleased < rule, "Unreleased follows, and the rule ends the notes");
    assert!(marker > rule, "the archive marker sits below the rule");
}

fn checks(dest: &Path, target_dir: &Path) {
    let clippy =
        ["clippy", "--workspace", "--all-targets", "--all-features", "--", "-D", "warnings"];
    cargo(dest, target_dir, &clippy);
    cargo(dest, target_dir, &["test", "--workspace", "--all-features"]);

    // the component, from this build alone
    let wasm_target_dir = target_dir.join("template-scaffold-wasm32");
    let component = wasm_target_dir.join("wasm32-wasip3/debug/guest.wasm");
    if let Err(err) = fs::remove_file(&component)
        && err.kind() != ErrorKind::NotFound
    {
        panic!("stale component removed: {err}");
    }
    cargo(dest, &wasm_target_dir, &["build", "--target", "wasm32-wasip3"]);
    assert!(component.is_file(), "the guest component is built");
}

fn cargo(dir: &Path, target_dir: &Path, args: &[&str]) {
    let cargo = env::var_os("CARGO").map_or_else(|| PathBuf::from("cargo"), PathBuf::from);
    let output = Command::new(cargo)
        .args(args)
        .current_dir(dir)
        .env("CARGO_TARGET_DIR", target_dir)
        .output()
        .expect("cargo runs");
    assert!(
        output.status.success(),
        "`cargo {}` failed in {}:\n{}",
        args.join(" "),
        dir.display(),
        String::from_utf8_lossy(&output.stderr)
    );
}
