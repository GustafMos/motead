//! A GitHub Actions workflow for a game project. Every system compiles its own release, since
//! .NET cannot do that for another one, and plays a recording on it.

use super::{has_scripts, slug};
use std::path::{Path, PathBuf};
use std::process::Command;

fn git(dir: &Path, args: &[&str]) -> Option<String> {
    let o = Command::new("git").arg("-C").arg(dir).args(args).output().ok()?;
    let s = String::from_utf8_lossy(&o.stdout).trim().to_string();
    (o.status.success() && !s.is_empty()).then_some(s)
}

/// `owner/name` of the repository that a checkout came from.
fn github_repository(dir: &Path) -> Option<String> {
    let url = git(dir, &["remote", "get-url", "origin"])?;
    let (_, path) = url.split_once("github.com")?;
    let path = path.trim_start_matches([':', '/']).trim_end_matches('/').trim_end_matches(".git");
    let ok = path.split('/').count() == 2 && path.chars().all(|c| c.is_ascii_alphanumeric() || "/-_.".contains(c));
    ok.then(|| path.to_string())
}

/// Where to write the workflow, and its text.
pub fn workflow(root: &Path) -> Result<(PathBuf, String), String> {
    let root = mote_script::project::real_path(root).map_err(|e| format!("{}: {e}", root.display()))?;
    let settings = super::read_settings(&root)?;
    let engine_dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let top = git(&root, &["rev-parse", "--show-toplevel"]).map(PathBuf::from);
    let engine_top = git(&engine_dir, &["rev-parse", "--show-toplevel"]).map(PathBuf::from);
    let base = top.clone().unwrap_or_else(|| root.clone());
    let project = root.strip_prefix(&base).ok().map(|p| p.to_string_lossy().replace('\\', "/")).filter(|p| !p.is_empty()).unwrap_or_else(|| ".".into());
    // A game inside the engine's own repository brings the engine along.
    let together = top.is_some() && top == engine_top;
    let folder = engine_top.as_ref().and_then(|t| mote_script::project::real_path(&engine_dir).ok()?.strip_prefix(t).ok().map(|p| p.to_string_lossy().replace('\\', "/"))).unwrap_or_else(|| "engine".into());
    let (engine, checkout) = if together {
        (if folder.is_empty() { ".".into() } else { folder }, String::new())
    } else {
        let repository = github_repository(&engine_dir).unwrap_or_else(|| "OWNER/mote".into());
        let text = CHECKOUT.replace("@REPOSITORY@", &repository);
        (format!(".mote-engine/{folder}").trim_end_matches('/').to_string(), text)
    };
    let dotnet = if has_scripts(&root)? { DOTNET } else { "" };
    let text = WORKFLOW
        .replace("@CHECKOUT@", &checkout)
        .replace("@DOTNET@", dotnet)
        .replace("@ENGINE@", &engine)
        .replace("@PROJECT@", &project)
        .replace("@SLUG@", &slug(&settings.name));
    Ok((base.join(".github/workflows/release.yml"), text))
}

const CHECKOUT: &str = "      # Set the variable MOTE_ENGINE_REF to a commit to stay on one engine version. For a private
      # engine repository add a token that may read it as the secret MOTE_ENGINE_TOKEN.
      - uses: actions/checkout@v7
        with:
          repository: ${{ vars.MOTE_ENGINE_REPOSITORY || '@REPOSITORY@' }}
          ref: ${{ vars.MOTE_ENGINE_REF }}
          token: ${{ secrets.MOTE_ENGINE_TOKEN || github.token }}
          path: .mote-engine
";

const DOTNET: &str = "      - uses: actions/setup-dotnet@v6
        with:
          dotnet-version: 10.0.x
";

const WORKFLOW: &str = r#"# Written by `mote export --ci`. Builds the game for every system and plays a recording on each,
# to see that it runs and behaves as in development. Runs by hand and for version tags.
name: Release

on:
  workflow_dispatch:
  push:
    tags: ["v*"]

permissions:
  contents: read

concurrency:
  group: release-${{ github.ref }}
  cancel-in-progress: true

jobs:
  export:
    name: ${{ matrix.target }}
    runs-on: ${{ matrix.runner }}
    timeout-minutes: 60
    strategy:
      fail-fast: false
      matrix:
        include:
          - { target: web, runner: ubuntu-24.04 }
          # The oldest one there is, because programs need at least the C library they were built with.
          - { target: linux, runner: ubuntu-22.04 }
          - { target: windows, runner: windows-2025 }
          # Costs ten times as much per minute as Linux in private repositories.
          - { target: macos, runner: macos-15 }
    defaults:
      run:
        shell: bash
    steps:
      - uses: actions/checkout@v7
@CHECKOUT@@DOTNET@      - name: System libraries
        if: runner.os == 'Linux'
        run: |
          sudo apt-get update
          sudo apt-get install -y --no-install-recommends libasound2-dev libudev-dev xvfb mesa-vulkan-drivers
      - name: Browser
        if: matrix.target == 'web'
        run: |
          rustup target add wasm32-unknown-unknown
          npm install -g playwright
          curl -fsSL https://github.com/WebAssembly/binaryen/releases/download/version_132/binaryen-version_132-x86_64-linux.tar.gz | sudo tar xz -C /usr/local --strip-components 1
          npx playwright install --with-deps chromium
      - uses: Swatinem/rust-cache@v2
        with:
          workspaces: @ENGINE@
          shared-key: export-${{ matrix.target }}
      - name: Export and check
        run: >
          cargo run --release --manifest-path @ENGINE@/Cargo.toml -p mote-cli --
          export "@PROJECT@" ${{ matrix.target }} --out "dist/${{ matrix.target }}" --archive --verify
      - uses: actions/upload-artifact@v7
        with:
          name: @SLUG@-${{ matrix.target }}
          path: |
            dist/*.zip
            dist/*.tar.gz
          if-no-files-found: error
"#;
