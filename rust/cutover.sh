#!/usr/bin/env bash
set -euo pipefail

REPO_DIR="/Users/tawsifx/yt-dlp-rs"
APP_DIR="${REPO_DIR}/rust/app"
BIN_PATH="${APP_DIR}/target/release/yt-dlp-rs"
LOCAL_BIN_DIR="${HOME}/.local/bin"
SYMLINK_PATH="${LOCAL_BIN_DIR}/yt-dlp-rs"

wait_for_enter() {
  local prompt="${1:-Press Enter to continue (or Ctrl-C to abort)...}"
  printf '\n%s' "$prompt"
  read -r _ || true
}

confirm_yes_no() {
  local prompt="$1"
  local reply=""
  printf '%s [y/N]: ' "$prompt"
  read -r reply || true
  case "$reply" in
    [yY]|[yY][eE][sS]) return 0 ;;
    *) return 1 ;;
  esac
}

print_header() {
  printf '\n============================================================\n'
  printf '%s\n' "$1"
  printf '============================================================\n'
}

print_header "yt-dlp-rs Interactive Cutover (Pure-Rust, Zero-Python)"
printf 'Repository : %s\n' "$REPO_DIR"
printf 'Binary     : %s\n' "$BIN_PATH"
printf 'Symlink    : %s\n' "$SYMLINK_PATH"
printf '\nNote: yt-dlp-rs is a 100%% pure-Rust, zero-Python binary (adult site\n'
printf 'extractors removed). Your existing Python yt-dlp binary is never\n'
printf 'modified or removed and remains beside yt-dlp-rs as reference.\n'
wait_for_enter "Press Enter to begin Step 1 (or Ctrl-C to abort)..."

# ---------------------------------------------------------------------------
# Step 1: Verify (or build) the release binary
# ---------------------------------------------------------------------------
print_header "Step 1/4: Verify Release Binary"
printf 'Checking for: %s\n' "$BIN_PATH"

if [[ -x "$BIN_PATH" ]]; then
  printf 'OK: Release binary exists and is executable.\n'
  ls -lh "$BIN_PATH"
else
  printf 'Release binary not found at %s.\n' "$BIN_PATH"
  if confirm_yes_no "Build it now with 'cargo build --release' in ${APP_DIR}?"; then
    if ! command -v cargo >/dev/null 2>&1; then
      printf 'Error: cargo not found in PATH.\n' >&2
      exit 1
    fi
    cargo build --release --manifest-path "${APP_DIR}/Cargo.toml"
    if [[ ! -x "$BIN_PATH" ]]; then
      printf 'Error: Build finished but %s was not found.\n' "$BIN_PATH" >&2
      exit 1
    fi
    printf 'OK: Built %s\n' "$BIN_PATH"
    ls -lh "$BIN_PATH"
  else
    printf 'Aborted before cutover. No system files were changed.\n'
    exit 1
  fi
fi

printf '\nRollback for Step 1: Remove the release artifact if unwanted:\n'
printf '  rm -f "%s"\n' "$BIN_PATH"
wait_for_enter "Press Enter to continue to Step 2 (smoke check)..."

# ---------------------------------------------------------------------------
# Step 2: Run quick smoke check and app replay
# ---------------------------------------------------------------------------
print_header "Step 2/4: Smoke Check & App Replay"

printf '\n[1/4] Running: %s --version\n' "$BIN_PATH"
"$BIN_PATH" --version

printf '\n[2/4] Running: %s --help | head -n 5\n' "$BIN_PATH"
set +o pipefail
"$BIN_PATH" --help | head -n 5
set -o pipefail

printf '\n[3/4] Running: %s --list-extractors | wc -l\n' "$BIN_PATH"
"$BIN_PATH" --list-extractors | wc -l

printf '\n[4/4] Running: rust-anything app replay %s --build %s\n' "$REPO_DIR" "$BIN_PATH"
if command -v rust-anything >/dev/null 2>&1; then
  rust-anything app replay "$REPO_DIR" --build "$BIN_PATH"
else
  printf 'Warning: rust-anything not found in PATH; skipping app replay.\n'
  printf 'Run manually when available:\n'
  printf '  rust-anything app replay "%s" --build "%s"\n' "$REPO_DIR" "$BIN_PATH"
fi

printf '\nRollback for Step 2: Nothing has been installed to PATH yet.\n'
printf 'Your existing yt-dlp binary is untouched. Press Ctrl-C to stop here.\n'
wait_for_enter "Press Enter to continue to Step 3 (optional symlink install)..."

# ---------------------------------------------------------------------------
# Step 3: Optionally install symlink ~/.local/bin/yt-dlp-rs
# ---------------------------------------------------------------------------
print_header "Step 3/4: Optional Symlink Install"
printf 'This step optionally creates:\n'
printf '  %s -> %s\n' "$SYMLINK_PATH" "$BIN_PATH"
printf 'It will NOT touch your existing yt-dlp binary.\n\n'

if confirm_yes_no "Install symlink at ${SYMLINK_PATH}?"; then
  mkdir -p "$LOCAL_BIN_DIR"
  if [[ -e "$SYMLINK_PATH" && ! -L "$SYMLINK_PATH" ]]; then
    printf 'Warning: %s exists and is not a symlink.\n' "$SYMLINK_PATH"
    if ! confirm_yes_no "Overwrite ${SYMLINK_PATH} with a symlink?"; then
      printf 'Skipped symlink creation.\n'
    else
      ln -sfn "$BIN_PATH" "$SYMLINK_PATH"
    fi
  else
    ln -sfn "$BIN_PATH" "$SYMLINK_PATH"
  fi

  if [[ -L "$SYMLINK_PATH" ]]; then
    printf 'OK: Symlink installed:\n'
    ls -l "$SYMLINK_PATH"
    if [[ ":${PATH}:" != *":${LOCAL_BIN_DIR}:"* ]]; then
      printf '\nNote: %s is not currently in your PATH.\n' "$LOCAL_BIN_DIR"
      printf 'Add it to your shell profile if needed:\n'
      printf '  export PATH="%s:$PATH"\n' "$LOCAL_BIN_DIR"
    else
      printf 'OK: %s is in PATH. Verifying yt-dlp-rs --version:\n' "$LOCAL_BIN_DIR"
      yt-dlp-rs --version
    fi
  fi
else
  printf 'Skipped symlink installation.\n'
fi

if command -v yt-dlp >/dev/null 2>&1; then
  orig_ytdlp="$(command -v yt-dlp)"
  printf '\nReference original yt-dlp remains intact at: %s\n' "$orig_ytdlp"
fi

printf '\nRollback for Step 3: Remove the symlink at any time with:\n'
printf '  rm -f "%s"\n' "$SYMLINK_PATH"
wait_for_enter "Press Enter to continue to Step 4 (kill switches & rollback)..."

# ---------------------------------------------------------------------------
# Step 4: Pure-Rust notes & full rollback instructions
# ---------------------------------------------------------------------------
print_header "Step 4/4: Pure-Rust Reference & Rollback"

cat <<EOF
yt-dlp-rs is a 100% pure-Rust, zero-Python binary (per ADR-008):
  - No Python runtime or original.rs fallback is embedded.
  - Adult site extractors have been removed.

If you ever need the original Python yt-dlp for an unsupported site or
behavioral comparison, invoke it directly (kept untouched beside yt-dlp-rs):
  yt-dlp <args>

To completely roll back the symlink install:
  rm -f ~/.local/bin/yt-dlp-rs
EOF

wait_for_enter "Press Enter to finish cutover..."
printf '\nCutover guide complete.\n'
