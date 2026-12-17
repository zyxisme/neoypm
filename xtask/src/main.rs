//! Build orchestration for the YesPlayMusic Rust rewrite.
//!
//! Usage:
//!   cargo xtask web    - build WASM frontend into crates/web/dist
//!   cargo xtask dist   - build web + musl static binary + verify

use anyhow::{Context, Result, bail};
use clap::{Parser, Subcommand};
use std::path::{Path, PathBuf};
use std::process::Command;

#[derive(Parser)]
#[command(name = "xtask", about = "YesPlayMusic build tasks")]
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

    run(Command::new("cargo").current_dir(&root).args([
        "build",
        "-p",
        "web",
        "--target",
        "wasm32-unknown-unknown",
        "--release",
    ]))?;

    let wasm_src = root.join("target/wasm32-unknown-unknown/release/web.wasm");
    run(Command::new("wasm-bindgen").args([
        "--target",
        "web",
        "--no-typescript",
        "--out-name",
        "ypm",
        "--out-dir",
        dist.to_str().unwrap(),
        wasm_src.to_str().unwrap(),
    ]))?;

    let wasm_out = dist.join("ypm_bg.wasm");
    let wasm_opt = dist.join("ypm_bg.opt.wasm");
    run(Command::new("wasm-opt").args([
        "-Oz",
        "--enable-bulk-memory",
        "--enable-sign-ext",
        "--enable-mutable-globals",
        "--enable-nontrapping-float-to-int",
        wasm_out.to_str().unwrap(),
        "-o",
        wasm_opt.to_str().unwrap(),
    ]))?;
    std::fs::rename(&wasm_opt, &wasm_out)?;

    // Transpile generated JS glue to Chrome 99 syntax.
    let js_out = dist.join("ypm.js");
    let js_tmp = dist.join("ypm.esbuild.js");
    run(Command::new("esbuild").args([
        js_out.to_str().unwrap(),
        "--target=chrome99",
        &format!("--outfile={}", js_tmp.display()),
        "--log-level=warning",
    ]))?;
    std::fs::rename(&js_tmp, &js_out)?;
    chrome99_scan(&js_out)?;

    // Copy static assets.
    let static_dir = web_dir.join("static");
    copy_dir_recursive(&static_dir, &dist)?;

    let wasm_size = std::fs::metadata(&wasm_out)?.len();
    let js_size = std::fs::metadata(&js_out)?.len();
    println!(
        "web dist built: wasm {} KB, js {} KB, dir {}",
        wasm_size / 1024,
        js_size / 1024,
        dist.display()
    );
    Ok(dist)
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
        "yesplaymusic",
    ]))?;
    let binary = root.join("target/x86_64-unknown-linux-musl/release/yesplaymusic");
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
