//! Embed the build version derived from NEOYPM_VERSION or the nearest git tag.

use std::path::{Path, PathBuf};
use std::process::Command;

fn main() {
    println!("cargo:rerun-if-env-changed=NEOYPM_VERSION");
    if let Some(git_dir) = find_git_dir(Path::new(
        &std::env::var("CARGO_MANIFEST_DIR").expect("CARGO_MANIFEST_DIR"),
    )) {
        for name in ["HEAD", "packed-refs", "refs/tags"] {
            let path = git_dir.join(name);
            if path.exists() {
                println!("cargo:rerun-if-changed={}", path.display());
            }
        }
    }

    let version = std::env::var("NEOYPM_VERSION")
        .ok()
        .map(|value| normalize(&value))
        .filter(|value| !value.is_empty())
        .or_else(git_version)
        .unwrap_or_else(|| env!("CARGO_PKG_VERSION").to_string());
    println!("cargo:rustc-env=NEOYPM_VERSION={version}");
}

fn normalize(value: &str) -> String {
    value
        .trim()
        .trim_start_matches(['v', 'V'])
        .trim_start_matches("refs/tags/")
        .trim_start_matches(['v', 'V'])
        .to_string()
}

fn git_version() -> Option<String> {
    let output = Command::new("git")
        .current_dir(env!("CARGO_MANIFEST_DIR"))
        .args([
            "describe", "--tags", "--long", "--dirty", "--match", "v[0-9]*",
        ])
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    let raw = String::from_utf8(output.stdout).ok()?;
    parse_describe(raw.trim())
}

fn parse_describe(raw: &str) -> Option<String> {
    let (core, dirty) = match raw.strip_suffix("-dirty") {
        Some(core) => (core, true),
        None => (raw, false),
    };
    let (rest, hash) = core.rsplit_once('-')?;
    if !hash.starts_with('g') {
        return None;
    }
    let (tag, count) = rest.rsplit_once('-')?;
    let count: u32 = count.parse().ok()?;
    let base = normalize(tag);
    if base.is_empty() {
        return None;
    }
    if count == 0 {
        return Some(if dirty { format!("{base}+dirty") } else { base });
    }
    let meta = if dirty {
        format!("{count}.{hash}.dirty")
    } else {
        format!("{count}.{hash}")
    };
    Some(format!("{base}+{meta}"))
}

fn find_git_dir(manifest_dir: &Path) -> Option<PathBuf> {
    for dir in manifest_dir.ancestors() {
        let dot_git = dir.join(".git");
        if dot_git.is_dir() {
            return Some(dot_git);
        }
        if dot_git.is_file() {
            let text = std::fs::read_to_string(&dot_git).ok()?;
            let rest = text.trim().strip_prefix("gitdir:")?.trim();
            let path = PathBuf::from(rest);
            return Some(if path.is_absolute() {
                path
            } else {
                dir.join(path)
            });
        }
    }
    None
}
