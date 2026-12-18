//! Build orchestration for the NeoYPM Rust rewrite.
//!
//! Usage:
//!   cargo xtask web    - build WASM frontend into crates/web/dist
//!   cargo xtask dist   - build web + musl static binary + verify

use anyhow::{Context, Result, bail};
use clap::{Parser, Subcommand};
use std::path::{Path, PathBuf};
use std::process::Command;

#[derive(Parser)]
#[command(name = "xtask", about = "NeoYPM build tasks")]
struct Cli {
    #[command(subcommand)]
    command: Commands,
}

#[derive(Subcommand)]
enum Commands {
    /// Build the Leptos/WASM frontend and copy static assets into crates/web/dist
    Web,
    /// Build the musl static server binary embedding the frontend
    Dist,
    /// Run all checks (fmt, clippy, tests, chrome99 syntax scan)
    Check,
}

fn workspace_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("xtask lives in workspace")
        .to_path_buf()
}

fn run(cmd: &mut Command) -> Result<()> {
    eprintln!("$ {:?}", cmd);
    let status = cmd.status().context("spawn command")?;
    if !status.success() {
        bail!("command failed with status {status}");
    }
    Ok(())
}

fn build_web() -> Result<PathBuf> {
    let root = workspace_root();
    let web_dir = root.join("crates/web");
    let dist = web_dir.join("dist");
    if dist.exists() {
        std::fs::remove_dir_all(&dist).ok();
    }
    std::fs::create_dir_all(&dist)?;

    // Keep custom sections (notably `target_features`) intact so wasm-bindgen
    // detects the wasm feature set correctly. The final server binary is still
    // stripped by the normal release profile.
    let mut web_build = Command::new("cargo");
    web_build
        .current_dir(&root)
        .env("CARGO_PROFILE_RELEASE_STRIP", "false")
        .args([
            "build",
            "-p",
            "web",
            "--target",
            "wasm32-unknown-unknown",
            "--release",
        ]);
    run(&mut web_build)?;

    let wasm_src = root.join("target/wasm32-unknown-unknown/release/web.wasm");
    run(Command::new("wasm-bindgen").args([
        "--target",
        "web",
        "--no-typescript",
        "--out-name",
        "neoypm",
        "--out-dir",
        dist.to_str().unwrap(),
        wasm_src.to_str().unwrap(),
    ]))?;

    let wasm_out = dist.join("neoypm_bg.wasm");
    let wasm_opt = dist.join("neoypm_bg.opt.wasm");
    run(Command::new("wasm-opt").args([
        "-Oz",
        "--enable-bulk-memory",
        "--enable-sign-ext",
        "--enable-mutable-globals",
        "--enable-nontrapping-float-to-int",
        "--enable-reference-types",
        "--enable-multivalue",
        wasm_out.to_str().unwrap(),
        "-o",
        wasm_opt.to_str().unwrap(),
    ]))?;
    std::fs::rename(&wasm_opt, &wasm_out)?;
    verify_externref_table(&wasm_out)?;

    // Transpile generated JS glue to Chrome 99 syntax.
    let js_out = dist.join("neoypm.js");
    let js_tmp = dist.join("neoypm.esbuild.js");
    run(Command::new("esbuild").args([
        js_out.to_str().unwrap(),
        "--target=chrome99",
        &format!("--outfile={}", js_tmp.display()),
        "--log-level=warning",
    ]))?;
    std::fs::rename(&js_tmp, &js_out)?;

    // Content-based version for cache busting. Unhashed JS/WASM URLs must never
    // be cached as immutable across releases, otherwise browsers / service
    // workers can mix JS glue from one wasm-bindgen generation with a WASM
    // module from another one (e.g. Table.set type errors on load).
    let wasm_bytes = std::fs::read(&wasm_out)?;
    let js_bytes = std::fs::read(&js_out)?;
    let version = build_version(&[&wasm_bytes, &js_bytes]);
    let wasm_url = format!("neoypm_bg.wasm?v={version}");

    let mut js_text = String::from_utf8(js_bytes)?;
    const WASM_URL: &str = "\"neoypm_bg.wasm\"";
    if !js_text.contains(WASM_URL) {
        bail!("generated wasm-bindgen glue no longer contains {WASM_URL}");
    }
    js_text = js_text.replace(WASM_URL, &format!("\"{wasm_url}\""));
    std::fs::write(&js_out, js_text)?;
    chrome99_scan(&js_out)?;

    // Copy static assets and stamp the build version into HTML / service worker.
    let static_dir = web_dir.join("static");
    copy_dir_recursive(&static_dir, &dist)?;
    for name in ["index.html", "sw.js"] {
        let path = dist.join(name);
        let text = std::fs::read_to_string(&path)?;
        if !text.contains("__BUILD_VERSION__") {
            bail!(
                "{} is missing __BUILD_VERSION__ placeholder",
                path.display()
            );
        }
        std::fs::write(&path, text.replace("__BUILD_VERSION__", &version))?;
    }

    let wasm_size = std::fs::metadata(&wasm_out)?.len();
    let js_size = std::fs::metadata(&js_out)?.len();
    println!(
        "web dist built: wasm {} KB, js {} KB, version {}, dir {}",
        wasm_size / 1024,
        js_size / 1024,
        version,
        dist.display()
    );
    Ok(dist)
}

/// Older binaryen builds (e.g. 108 shipped by Ubuntu 24.04) silently rewrite the
/// `__wbindgen_externrefs` export to the funcref table when optimizing a module
/// with multiple tables. Catch that at build time instead of shipping a WASM
/// module whose JS glue fails with `WebAssembly.Table.set()` type errors.
fn verify_externref_table(wasm: &Path) -> Result<()> {
    let output = Command::new("wasm-opt")
        .args(["--all-features", "--print"])
        .arg(wasm)
        .args(["-o", "/dev/null"])
        .output()?;
    if !output.status.success() {
        bail!(
            "wasm-opt --print failed for {}: {}",
            wasm.display(),
            String::from_utf8_lossy(&output.stderr)
        );
    }
    let text = String::from_utf8_lossy(&output.stdout);
    let marker = "(export \"__wbindgen_externrefs\" (table ";
    let export_line = text
        .lines()
        .find(|line| line.contains(marker))
        .with_context(|| {
            format!(
                "{} does not export __wbindgen_externrefs table",
                wasm.display()
            )
        })?;
    let symbol = export_line
        .split(marker)
        .nth(1)
        .and_then(|rest| rest.split(')').next())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .with_context(|| {
            format!(
                "cannot parse __wbindgen_externrefs export in {}",
                wasm.display()
            )
        })?;
    let table_prefix = format!("(table {symbol} ");
    let table_line = text
        .lines()
        .find(|line| line.trim_start().starts_with(&table_prefix))
        .with_context(|| format!("cannot find table {symbol} in {}", wasm.display()))?;
    if !table_line.contains("externref") {
        bail!(
            "{}: exported __wbindgen_externrefs table is not externref: {}",
            wasm.display(),
            table_line.trim()
        );
    }
    Ok(())
}

/// Deterministic content hash used for cache busting (FNV-1a 64-bit).
fn build_version(parts: &[&[u8]]) -> String {
    let mut hash: u64 = 0xcbf29ce484222325;
    for part in parts {
        for &byte in *part {
            hash ^= u64::from(byte);
            hash = hash.wrapping_mul(0x100000001b3);
        }
    }
    format!("{hash:016x}")
}

/// Reject JS built-in APIs newer than Chrome 99 in the generated glue code.
fn chrome99_scan(js: &Path) -> Result<()> {
    let text = std::fs::read_to_string(js)?;
    let forbidden = [
        "Object.groupBy",
        "Map.groupBy",
        "structuredClone",
        "Array.fromAsync",
        "toSorted(",
        "toReversed(",
        "toSpliced(",
        "findLast(",
        "findLastIndex(",
        "Promise.withResolvers",
        "Object.hasOwn",
        "RegExp.escape",
    ];
    let mut found = Vec::new();
    for needle in forbidden {
        if text.contains(needle) {
            found.push(needle);
        }
    }
    if !found.is_empty() {
        bail!(
            "Chrome 99 compatibility scan failed, found newer APIs: {}",
            found.join(", ")
        );
    }
    Ok(())
}

fn copy_dir_recursive(src: &Path, dst: &Path) -> Result<()> {
    std::fs::create_dir_all(dst)?;
    for entry in std::fs::read_dir(src)? {
        let entry = entry?;
        let path = entry.path();
        let target = dst.join(entry.file_name());
        if path.is_dir() {
            copy_dir_recursive(&path, &target)?;
        } else {
            std::fs::copy(&path, &target)?;
        }
    }
    Ok(())
}

fn build_dist() -> Result<()> {
    let root = workspace_root();
    build_web()?;
    run(Command::new("cargo").current_dir(&root).args([
        "build",
        "--release",
        "--target",
        "x86_64-unknown-linux-musl",
        "-p",
        "neoypm",
    ]))?;
    let binary = root.join("target/x86_64-unknown-linux-musl/release/neoypm");
    if !binary.exists() {
        bail!("binary missing: {}", binary.display());
    }
    verify_static(&binary)?;
    let size = std::fs::metadata(&binary)?.len();
    println!(
        "dist binary: {} ({} MB)",
        binary.display(),
        size / 1024 / 1024
    );
    Ok(())
}

fn verify_static(binary: &Path) -> Result<()> {
    let bytes = std::fs::read(binary)?;
    if bytes.len() < 4 || &bytes[..4] != b"\x7fELF" {
        bail!("not an ELF binary");
    }
    // A statically linked musl binary has no PT_INTERP program header.
    let data = std::process::Command::new("readelf")
        .args(["-l", binary.to_str().unwrap()])
        .output();
    match data {
        Ok(out) if out.status.success() => {
            let text = String::from_utf8_lossy(&out.stdout);
            if text.contains("INTERP") {
                bail!("binary is dynamically linked (PT_INTERP present)");
            }
        }
        _ => {
            if bytes.windows(7).any(|w| w == b"ld-musl") {
                bail!("binary mentions ld-musl, likely dynamic");
            }
        }
    }
    Ok(())
}

fn run_check() -> Result<()> {
    let root = workspace_root();
    run(Command::new("cargo")
        .current_dir(&root)
        .args(["fmt", "--all", "--", "--check"]))?;
    run(Command::new("cargo").current_dir(&root).args([
        "test",
        "--workspace",
        "--exclude",
        "web",
    ]))?;
    run(Command::new("cargo").current_dir(&root).args([
        "clippy",
        "--workspace",
        "--exclude",
        "web",
        "--all-targets",
        "--",
        "-D",
        "warnings",
    ]))?;
    run(Command::new("cargo").current_dir(&root).args([
        "check",
        "-p",
        "web",
        "--target",
        "wasm32-unknown-unknown",
    ]))?;
    println!("all checks passed");
    Ok(())
}

fn main() -> Result<()> {
    let cli = Cli::parse();
    match cli.command {
        Commands::Web => {
            build_web()?;
        }
        Commands::Dist => build_dist()?,
        Commands::Check => run_check()?,
    }
    Ok(())
}
