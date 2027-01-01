set shell := ["bash", "-euc", "-o", "pipefail"]
set windows-shell := ["bash", "-euc", "-o", "pipefail"]
set quiet

# Homebrew installs rustup as keg-only. Use the system PATH elsewhere.
export PATH := if os() == "macos" { "/opt/homebrew/opt/rustup/bin:" + env_var("PATH") } else { env_var("PATH") }

infra := "https://raw.githubusercontent.com/JacksonFergusonDev/ci-cd-release-infrastructure/f343ede6fbd788dc56732d08c01428561d82d012"
in_turn := "uv run --no-project " + infra + "/scripts/one_at_a_time.py"
script_python := "uv run --directory scripts --no-project python"
script_tools := "uv run --directory scripts --locked"
upscale_config := if os() + "-" + arch() == "macos-aarch64" { "--config src-tauri/tauri.upscale.conf.json" } else { "" }
bundle_targets := if os() == "macos" { "app" } else if os() == "windows" { "nsis" } else { "appimage,deb" }
app_binary := if os() == "windows" { "target/release/Parallax.exe" } else { "target/release/Parallax" }

# --- ANSI Colors ---

blue := '\033[1;34m'
green := '\033[1;32m'
nc := '\033[0m'

# Show available commands
default:
    just --list

# Install locked frontend dependencies and fetch the native kepubify sidecar
sync:
    printf "\n{{ blue }}=== Installing Dependencies ==={{ nc }}\n"
    {{ script_python }} fetch_kepubify.py
    pnpm --dir app install --frozen-lockfile
    pnpm --dir site install --frozen-lockfile

# Write app/src/api/bindings.ts from the Rust commands, events and types
bindings:
    PARALLAX_WRITE_BINDINGS=1 {{ in_turn }} cargo test --locked -p parallax-app --lib bindings::
    pnpm --dir app typecheck

# Format Rust, frontend, and Python code
format: sync
    printf "\n{{ blue }}=== Formatting Code ==={{ nc }}\n"
    cargo fmt --all
    pnpm --dir app format
    pnpm --dir site format
    {{ script_tools }} ruff format .

# Check formatting without editing files
fmt-check: sync fmt-check-scripts
    cargo fmt --all --check
    pnpm --dir app format:check

# Run Rust, frontend, and Python linters
lint: build-cache sync lint-scripts
    printf "\n{{ blue }}=== Running Linters ==={{ nc }}\n"
    {{ in_turn }} cargo clippy --locked --workspace --all-targets -- -D warnings
    pnpm --dir app lint

# Check TypeScript and Python types
typecheck: sync typecheck-scripts
    printf "\n{{ blue }}=== Running Type Checks ==={{ nc }}\n"
    pnpm --dir app typecheck

# Run the development script, Rust workspace, and frontend tests
test: build-cache sync test-scripts
    printf "\n{{ blue }}=== Running Tests ==={{ nc }}\n"
    {{ in_turn }} cargo test --locked --workspace
    {{ in_turn }} pnpm --dir app test

# Check Python scripts without setting up Rust or the frontend
check-scripts: fmt-check-scripts lint-scripts typecheck-scripts test-scripts

[private]
fmt-check-scripts:
    {{ script_tools }} ruff format --check .

[private]
lint-scripts:
    {{ script_tools }} ruff check .

[private]
typecheck-scripts:
    {{ script_tools }} mypy

[private]
test-scripts:
    {{ script_tools }} pytest -q

# Check the site's formatting and types, and test it against fixed releases
check-site: sync
    pnpm --dir site format:check
    pnpm --dir site check
    pnpm --dir site test

# Refreeze the app's library window for the site's hero (site/public/app-snapshot)
site-snapshot: sync
    node site/scripts/snapshot-app.mjs

# Run the site locally at http://127.0.0.1:4600
site: sync
    pnpm --dir site dev

# Release VERSION (e.g. 1.2.3 or minor/patch): check main is clean and current, bump, commit, tag and push both (--dry-run, --no-push)
release version *flags:
    uv run {{ infra }}/scripts/tauri_release.py release --name Parallax {{ version }} {{ flags }}

# --all-files keeps prek from stashing unstaged edits while the hook runs.
# Copy compiled third-party crates into an empty target/ (after `cargo clean`), and prune old builds
[private]
build-cache:
    prek run --all-files --hook-stage pre-push worktree-target

# Run the local CI suite on demand
ci: fmt-check lint typecheck test check-site
    printf "\n{{ green }}✔ Local CI pipeline completed successfully.{{ nc }}\n"

alias setup := sync
alias fmt := format
alias check := ci

# Build the Core ML cover upscalers on Apple Silicon (slow, once)
upscale-model:
    {{ script_python }} build_upscale_model.py

[private]
maybe-upscale-model:
    if [ "{{ os() }}-{{ arch() }}" = "macos-aarch64" ]; then {{ script_python }} build_upscale_model.py; fi

# Run the desktop app with hot reload
dev: build-cache sync maybe-upscale-model
    {{ script_python }} dev.py

# Build and run the app as a release behaves, without hot reload
dev-optimized: build-cache sync maybe-upscale-model
    pnpm --dir app tauri build --no-bundle {{ upscale_config }}
    {{ app_binary }}

# Fuzz the file parsers, SECONDS per format (engineering/fuzzing.md)
fuzz seconds="60" *packages="-p parallax-device-kindle -p parallax-epub -p parallax-comic -p parallax-convert -p parallax-core -p parallax-dictionary":
    PARALLAX_FUZZ_SECONDS={{ seconds }} PARALLAX_FUZZ_ITERS="${PARALLAX_FUZZ_ITERS:-1000000000}" cargo test --locked --no-fail-fast {{ packages }} --test fuzz -- --ignored long --test-threads=1 --nocapture

# Time the library, on demand, with synthetic libraries (book counts optional)
bench-library *sizes:
    cargo run --locked --release -p parallax-core --example large_library -- {{ sizes }}

# Time the library window in the browser mock with WebKit (book counts optional)
bench-ui *args: sync
    node scripts/bench-ui.mjs {{ args }}

# Compare library speed with another commit: `prepare`, then `run` on an idle machine
bench-compare *args:
    node scripts/bench-compare.mjs {{ args }}

# Run tests that mount FAT32 disk images (macOS only)
test-fat:
    cargo test --locked -p parallax-device-kobo -- --ignored
    cargo test --locked -p parallax-core --test send -- --ignored

# Exercise the reader and Settings in a real WebView (opens app windows)
test-reader: sync
    node --test scripts/reader-e2e.mjs

# Build the app bundle for this platform (target/release/bundle/)
build: build-cache sync maybe-upscale-model
    pnpm --dir app tauri build --bundles {{ bundle_targets }} {{ upscale_config }}
