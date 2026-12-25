#!/usr/bin/env bash
# Template self-check: generate each preset, assert its exact file tree, then
# run the same quality gate as a generated project's `mise run check`.
#
# Usage:
#   mise run templates-check                 # all three presets, full gate
#   mise run templates-check -- minimal      # one preset
#   mise run templates-check -- minimal --static
#                                            # generate + file tree + fmt/taplo/typos
#                                            # (no compile; used by the lint job)
#
# Environment:
#   CARGO_GENERATE_BIN      cargo-generate binary (default: cargo-generate)
#   TEMPLATES_CHECK_WORK_DIR  directory that receives demo-<preset>/ projects
#                             (default: a fresh temp dir, removed on success)
#   CARGO_TARGET_DIR        shared build target (default in a stable temp dir so
#                             reruns and presets reuse dependency builds)
#   TEMPLATES_CHECK_KEEP=1  keep the generated projects even on success
#
# Exits non-zero if any assertion or generated-project check fails.
set -uo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
TEMPLATE_ROOT="$(cd "$SCRIPT_DIR/.." && pwd)"
EXPECTED_DIR="$TEMPLATE_ROOT/tools/templates-expected"
CARGO_GENERATE_BIN="${CARGO_GENERATE_BIN:-cargo-generate}"
STATIC=0
KEEP="${TEMPLATES_CHECK_KEEP:-0}"

ALL_PRESETS=(minimal standard full)
PRESETS=()

usage() {
  sed -n '2,24p' "${BASH_SOURCE[0]}" | sed 's/^# \{0,1\}//'
}

while [ "$#" -gt 0 ]; do
  case "$1" in
    --static) STATIC=1 ;;
    -h|--help) usage; exit 0 ;;
    -*) echo "unknown option: $1" >&2; exit 2 ;;
    minimal|standard|full) PRESETS+=("$1") ;;
    *)
      echo "unknown preset: $1 (expected minimal, standard or full)" >&2
      exit 2
      ;;
  esac
  shift
done
if [ "${#PRESETS[@]}" -eq 0 ]; then
  PRESETS=("${ALL_PRESETS[@]}")
fi

PASS=0
FAIL=0
pass() { PASS=$((PASS + 1)); printf 'PASS  %s\n' "$1"; }
fail() {
  FAIL=$((FAIL + 1))
  printf 'FAIL  %s\n' "$1" >&2
}

check_eq() { # got want label
  if [ "$1" = "$2" ]; then pass "$3"; else fail "$3 (got: [$1] want: [$2])"; fi
}
note() { printf '      %s\n' "$1"; }

ver_ge() { # a b -> 0 if a >= b
  local a1 a2 a3 b1 b2 b3
  IFS=. read -r a1 a2 a3 <<<"$1"
  IFS=. read -r b1 b2 b3 <<<"$2"
  a1=${a1:-0}; a2=${a2:-0}; a3=${a3:-0}
  b1=${b1:-0}; b2=${b2:-0}; b3=${b3:-0}
  [ "$a1" -gt "$b1" ] && return 0
  [ "$a1" -lt "$b1" ] && return 1
  [ "$a2" -gt "$b2" ] && return 0
  [ "$a2" -lt "$b2" ] && return 1
  [ "$a3" -ge "$b3" ]
}

# Work dir: stable when the caller provides one (CI), otherwise a fresh temp dir.
if [ -n "${TEMPLATES_CHECK_WORK_DIR:-}" ]; then
  WORK_DIR="$TEMPLATES_CHECK_WORK_DIR"
  AUTO_WORK_DIR=0
else
  WORK_DIR="$(mktemp -d "${TMPDIR:-/tmp}/gpui-foundry-templates-check.XXXXXX")"
  AUTO_WORK_DIR=1
fi
mkdir -p "$WORK_DIR"

# Shared target directory: all presets reuse one dependency build locally and
# rust-cache restores it in CI.
export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-${TMPDIR:-/tmp}/gpui-foundry-templates-target}"
mkdir -p "$CARGO_TARGET_DIR"

manifest_of() { # preset -> exact sorted paths, comments/blank lines removed
  grep -vE '^[[:space:]]*(#|$)' "$EXPECTED_DIR/$1.txt" | LC_ALL=C sort
}
files_of() { # dir -> sorted relative paths of regular files
  ( cd "$1" && find . -type f | sed 's|^\./||' | LC_ALL=C sort )
}
tree_diff() { # actual expected label
  local actual="$1" expected="$2" label="$3" diff_out
  diff_out="$(diff <(printf '%s\n' "$expected") <(printf '%s\n' "$actual") 2>/dev/null | grep -E '^[<>]' || true)"
  if [ -z "$diff_out" ]; then
    pass "$label"
  else
    fail "$label"
    while IFS= read -r line; do
      case "$line" in
        '< '*) note "missing:    ${line#< }" ;;
        '> '*) note "unexpected: ${line#> }" ;;
      esac
    done <<<"$diff_out"
  fi
}

echo "== tools =="
if ! command -v "$CARGO_GENERATE_BIN" >/dev/null 2>&1; then
  fail "cargo-generate is installed (not found: $CARGO_GENERATE_BIN)"
  printf '\nsummary: ok=%d FAIL=%d\n' "$PASS" "$FAIL"
  exit 1
fi
version_raw=$("$CARGO_GENERATE_BIN" --version 2>&1)
version=$(printf '%s\n' "$version_raw" | sed -E 's/^[^0-9]*([0-9]+\.[0-9]+\.[0-9]+).*/\1/')
echo "cargo-generate: $version_raw"
if ver_ge "$version" 0.23.14; then
  pass "cargo-generate >= 0.23.14 ($version)"
else
  fail "cargo-generate >= 0.23.14 (got $version)"
fi
for tool in cargo rustc taplo typos; do
  if command -v "$tool" >/dev/null 2>&1; then
    pass "$tool on PATH ($("$tool" --version 2>&1 | head -n 1))"
  else
    fail "$tool on PATH"
  fi
done
if [ "$STATIC" -eq 0 ]; then
  if command -v cargo-nextest >/dev/null 2>&1; then
    pass "cargo-nextest on PATH ($(cargo nextest --version 2>&1 | head -n 1))"
  else
    fail "cargo-nextest on PATH"
  fi
fi
NEEDS_STANDARD=0
NEEDS_FULL=0
for preset in "${PRESETS[@]}"; do
  if [ "$preset" != "minimal" ]; then NEEDS_STANDARD=1; fi
  if [ "$preset" = "full" ]; then NEEDS_FULL=1; fi
done
if [ "$NEEDS_STANDARD" -eq 1 ]; then
  for tool in cargo-deny cargo-machete gitleaks lefthook; do
    if command -v "$tool" >/dev/null 2>&1; then
      pass "$tool on PATH ($("$tool" --version 2>&1 | head -n 1))"
    else
      fail "$tool on PATH"
    fi
  done
  if [ "$STATIC" -eq 0 ]; then
    if command -v sccache >/dev/null 2>&1; then
      pass "sccache on PATH ($(sccache --version 2>&1 | head -n 1))"
    else
      fail "sccache on PATH"
    fi
  fi
fi
if [ "$NEEDS_FULL" -eq 1 ]; then
  # cargo-dist installs its binary as `dist`; cargo-about is a cargo subcommand.
  for tool in dist cargo-about; do
    if command -v "$tool" >/dev/null 2>&1; then
      pass "$tool on PATH ($("$tool" --version 2>&1 | head -n 1))"
    else
      fail "$tool on PATH"
    fi
  done
fi
# Windows commonly provides only `python.exe`; prefer `python3`, fall back to
# `python` for the renovate config check below.
PYTHON_BIN="python3"
if ! command -v python3 >/dev/null 2>&1 && command -v python >/dev/null 2>&1; then
  PYTHON_BIN="python"
fi
echo "work dir: $WORK_DIR"
echo "target dir: $CARGO_TARGET_DIR"

gen() { # preset name destination args...
  local preset="$1" name="$2" dest="$3"
  shift 3
  "$CARGO_GENERATE_BIN" generate --path "$TEMPLATE_ROOT" --name "$name" \
    --destination "$dest" --vcs none -d "preset=$preset" "$@"
}

echo
echo "== expected manifests =="
for preset in "${ALL_PRESETS[@]}"; do
  manifest="$EXPECTED_DIR/$preset.txt"
  if [ ! -f "$manifest" ]; then
    fail "manifest exists: $manifest"
    continue
  fi
  raw="$(grep -vE '^[[:space:]]*(#|$)' "$manifest")"
  sorted="$(printf '%s\n' "$raw" | LC_ALL=C sort)"
  if [ "$raw" = "$sorted" ]; then
    pass "$preset manifest is sorted ($(printf '%s\n' "$raw" | wc -l | tr -d ' ') files)"
  else
    fail "$preset manifest is sorted (run: sort -o the file)"
  fi
done
for pair in "minimal standard" "standard full"; do
  base="${pair% *}"
  next="${pair#* }"
  missing="$(comm -23 <(manifest_of "$base") <(manifest_of "$next") | sed '/^$/d')"
  if [ -z "$missing" ]; then
    pass "manifest chain: $base ⊂ $next"
  else
    fail "manifest chain: $base ⊂ $next"
    while IFS= read -r line; do note "only in $base: $line"; done <<<"$missing"
  fi
done

echo
echo "== preset validation and defaults =="
bogus_dir="$WORK_DIR/demo-bogus"
rm -rf "$bogus_dir"
bogus_log="$WORK_DIR/bogus.log"
if gen bogus demo-bogus "$WORK_DIR" --silent >"$bogus_log" 2>&1; then
  fail "preset=bogus is rejected (exit 0)"
else
  pass "preset=bogus is rejected (non-zero exit)"
fi
if grep -q 'not a valid value for preset' "$bogus_log"; then
  pass "preset=bogus reports the invalid choice"
else
  fail "preset=bogus reports the invalid choice"
  tail -n 20 "$bogus_log" >&2
fi
bogus_files="$( [ -d "$bogus_dir" ] && files_of "$bogus_dir" || true )"
check_eq "$bogus_files" "" "preset=bogus generates no files (directory may exist)"

# Non-silent mode works when the preset is provided on the command line.
rm -rf "$WORK_DIR/demo-nonsilent"
if gen minimal demo-nonsilent "$WORK_DIR" </dev/null >"$WORK_DIR/nonsilent.log" 2>&1; then
  pass "non-silent generate with -d preset=minimal succeeds"
else
  fail "non-silent generate with -d preset=minimal succeeds"
  tail -n 20 "$WORK_DIR/nonsilent.log" >&2
fi
tree_diff "$( [ -d "$WORK_DIR/demo-nonsilent" ] && files_of "$WORK_DIR/demo-nonsilent" || true )" \
  "$(manifest_of minimal)" "non-silent generate matches the minimal manifest"

# Silent generation without -d uses the default placeholder value (minimal).
rm -rf "$WORK_DIR/demo-default"
if "$CARGO_GENERATE_BIN" generate --path "$TEMPLATE_ROOT" --name demo-default \
  --destination "$WORK_DIR" --vcs none --silent >"$WORK_DIR/default.log" 2>&1; then
  pass "silent generate without -d succeeds"
else
  fail "silent generate without -d succeeds"
  tail -n 20 "$WORK_DIR/default.log" >&2
fi
tree_diff "$( [ -d "$WORK_DIR/demo-default" ] && files_of "$WORK_DIR/demo-default" || true )" \
  "$(manifest_of minimal)" "silent default preset matches the minimal manifest"

echo
echo "== generate presets =="
for preset in "${PRESETS[@]}"; do
  rm -rf "$WORK_DIR/demo-$preset"
  if gen "$preset" "demo-$preset" "$WORK_DIR" --silent >"$WORK_DIR/generate-$preset.log" 2>&1; then
    pass "generate preset=$preset (exit 0)"
  else
    fail "generate preset=$preset (non-zero exit)"
    tail -n 30 "$WORK_DIR/generate-$preset.log" >&2
  fi
done

FORBIDDEN=(
  cargo-generate.toml .git .claude target
  crates/cli mise.local.toml .DS_Store mise-tasks tools/templates-check.sh
  tools/templates-expected .github/workflows/templates.yml
)

for preset in "${PRESETS[@]}"; do
  dir="$WORK_DIR/demo-$preset"
  echo
  echo "== preset=$preset =="
  if [ ! -d "$dir" ]; then
    fail "generated project directory exists: $dir"
    continue
  fi
  actual="$(files_of "$dir")"
  echo "files: $(printf '%s\n' "$actual" | grep -c . || true)"
  tree_diff "$actual" "$(manifest_of "$preset")" "file tree equals $preset manifest"

  leaked=""
  for forbidden in "${FORBIDDEN[@]}"; do
    while IFS= read -r path; do
      case "$path" in
        ""|"$forbidden"|"$forbidden"/*) leaked="$leaked $path" ;;
      esac
    done < <(printf '%s\n' "$actual")
  done
  if [ -z "$leaked" ]; then
    pass "no template-only paths leak into $preset"
  else
    fail "no template-only paths leak into $preset"
    for path in $leaked; do note "leaked: $path"; done
  fi

  # GitHub expressions (`${{ ... }}`) are legitimate; a leftover Liquid tag or
  # the unrendered placeholder is not.
  leftovers="$(grep -rIlE '\{%|\{\{[[:space:]]*project-name[[:space:]]*\}\}' "$dir" 2>/dev/null || true)"
  if [ -z "$leftovers" ]; then
    pass "no unrendered Liquid in $preset"
  else
    fail "no unrendered Liquid in $preset"
    while IFS= read -r file; do note "leftover: ${file#"$dir"/}"; done <<<"$leftovers"
  fi

  if [ "$preset" = "full" ]; then
    if grep -q '^cargo-dist = ' "$dir/mise.toml" && \
       grep -q 'github:EmbarkStudios/cargo-about' "$dir/mise.toml"; then
      pass "full: mise.toml includes cargo-dist and cargo-about"
    else
      fail "full: mise.toml includes cargo-dist and cargo-about"
    fi
    mise_rust="$(sed -nE 's/^rust = "([^"]+)"$/\1/p' "$dir/mise.toml" | head -n 1)"
    dist_rust="$(sed -nE 's/^rust-toolchain-version = "([^"]+)"$/\1/p' "$dir/dist-workspace.toml" | head -n 1)"
    if [ -n "$mise_rust" ]; then
      check_eq "$dist_rust" "$mise_rust" \
        "full: dist-workspace.toml rust version matches mise.toml ($mise_rust)"
    else
      fail "full: mise.toml pins a rust version"
    fi
    targets_block="$(awk '/^targets = \[/{flag=1} flag{print} flag && /\]/{exit}' "$dir/dist-workspace.toml")"
    if printf '%s\n' "$targets_block" | grep -q '"x86_64-pc-windows-msvc"'; then
      pass "full: dist-workspace.toml targets include x86_64-pc-windows-msvc"
    else
      fail "full: dist-workspace.toml targets include x86_64-pc-windows-msvc"
    fi
  else
    if grep -qE 'cargo-dist|cargo-about' "$dir/mise.toml"; then
      fail "$preset: mise.toml excludes full release tools"
    else
      pass "$preset: mise.toml excludes full release tools"
    fi
  fi

  steps=(
    "fmt|cargo fmt --all -- --check"
    "taplo|taplo fmt --check"
    "typos|typos"
    "shell|find tools -type f -name '*.sh' -print0 | xargs -0 -n1 bash -n"
    "renovate|$PYTHON_BIN -m json.tool .github/renovate.json > /dev/null"
  )
  if [ "$preset" != "minimal" ]; then
    steps+=(
      "machete|cargo machete"
      "deny|cargo deny check"
      "gitleaks|gitleaks dir --config .gitleaks.toml --no-banner --redact ."
      "lefthook|lefthook validate"
    )
  fi
  if [ "$preset" = "full" ]; then
    # Mirrors the full `mise run check`: the dist-generated release workflow
    # must match `dist-workspace.toml`.
    steps+=("dist|dist generate --check")
  fi
  if [ "$STATIC" -eq 0 ]; then
    # The `screens` binary is excluded: standard/full compare against baselines
    # approved in the Linux container, and a plain host (or runner) is not that
    # renderer. `mise run screens` and the CI screens-linux job run it instead.
    steps+=(
      "clippy|cargo clippy --workspace --all-targets --all-features --locked -- -D warnings"
      "nextest|cargo nextest run --workspace --locked -E 'not binary(screens)'"
      "build|cargo build --workspace --locked"
    )
  fi
  for step in "${steps[@]}"; do
    name="${step%%|*}"
    command="${step#*|}"
    log="$WORK_DIR/demo-$preset.$name.log"
    if ( cd "$dir" && eval "$command" ) >"$log" 2>&1; then
      pass "$preset: $name"
      if [ "$name" = "nextest" ]; then
        summary="$(grep -E '^ *Summary|tests run:' "$log" | tail -n 1 || true)"
        [ -n "$summary" ] && note "${summary#"${summary%%[![:space:]]*}"}"
      fi
    else
      fail "$preset: $name"
      note "command: $command"
      note "log: $log"
      tail -n 40 "$log" >&2
    fi
  done
done

if [ "${#PRESETS[@]}" -eq 3 ] && \
   printf '%s\n' "${PRESETS[@]}" | grep -qx minimal && \
   printf '%s\n' "${PRESETS[@]}" | grep -qx standard && \
   printf '%s\n' "${PRESETS[@]}" | grep -qx full; then
  echo
  echo "== generated tree chain =="
  files_min="$(files_of "$WORK_DIR/demo-minimal" 2>/dev/null || true)"
  files_std="$(files_of "$WORK_DIR/demo-standard" 2>/dev/null || true)"
  files_full="$(files_of "$WORK_DIR/demo-full" 2>/dev/null || true)"
  missing_ms="$(comm -23 <(printf '%s\n' "$files_min") <(printf '%s\n' "$files_std") | sed '/^$/d')"
  missing_sf="$(comm -23 <(printf '%s\n' "$files_std") <(printf '%s\n' "$files_full") | sed '/^$/d')"
  check_eq "$missing_ms" "" "generated minimal ⊂ standard"
  check_eq "$missing_sf" "" "generated standard ⊂ full"
fi

# Rename regression: the full preset covers every rename rule (paths, socket,
# release repository URL, manifests and lock file). Copy the generated project
# so the checks above keep operating on the original tree.
if printf '%s\n' "${PRESETS[@]}" | grep -qx full && [ -d "$WORK_DIR/demo-full" ]; then
  echo
  echo "== rename regression (full) =="
  rename_dir="$WORK_DIR/demo-full-renamed"
  rm -rf "$rename_dir"
  cp -R "$WORK_DIR/demo-full" "$rename_dir"
  if ( cd "$rename_dir" && bash tools/rename.sh renamed-demo ) >"$WORK_DIR/rename-full.log" 2>&1; then
    pass "full: tools/rename.sh renamed the generated project"
  else
    fail "full: tools/rename.sh renamed the generated project"
    tail -n 20 "$WORK_DIR/rename-full.log" >&2
  fi
  old_leftovers="$(grep -rIl --exclude-dir=target --exclude='*.png' 'demo-full' "$rename_dir" 2>/dev/null || true)"
  if [ -z "$old_leftovers" ]; then
    pass "full: rename leaves no old project name"
  else
    fail "full: rename leaves no old project name"
    while IFS= read -r file; do note "old name in: ${file#"$rename_dir"/}"; done <<<"$old_leftovers"
  fi
  new_hits="$(grep -rIl --exclude-dir=target --exclude='*.png' 'renamed-demo' "$rename_dir" 2>/dev/null | wc -l | tr -d ' ')"
  if [ "$new_hits" -gt 0 ]; then
    pass "full: rename introduced the new project name ($new_hits files)"
  else
    fail "full: rename introduced the new project name"
  fi
fi

printf '\nsummary: ok=%d FAIL=%d\n' "$PASS" "$FAIL"
if [ "$FAIL" -eq 0 ]; then
  if [ "$AUTO_WORK_DIR" -eq 1 ] && [ "$KEEP" != "1" ]; then
    rm -rf "$WORK_DIR"
  fi
  exit 0
fi
echo "kept generated projects for inspection: $WORK_DIR" >&2
exit 1
