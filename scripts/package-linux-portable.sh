#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-3.0-or-later
# Build, package, checksum, and smoke-test a portable Linux x86_64 tarball
# containing both `rwildfire` (CLI) and `rwildfire-desktop` (GUI studio),
# license/notice documents, and `SHA256SUMS.txt`.
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
OUT_DIR=""
VERSION=""
TARGET_DIR=""
ALLOW_DIRTY=0

usage() {
  cat <<'EOF'
Usage: scripts/package-linux-portable.sh [--out-dir DIR] [--version VER] [--target-dir DIR] [--allow-dirty]
EOF
}

while [[ $# -gt 0 ]]; do
  case "$1" in
    --out-dir)
      [[ $# -ge 2 ]] || { echo "missing value for --out-dir" >&2; exit 2; }
      OUT_DIR="$2"
      shift 2
      ;;
    --version)
      [[ $# -ge 2 ]] || { echo "missing value for --version" >&2; exit 2; }
      VERSION="$2"
      shift 2
      ;;
    --target-dir)
      [[ $# -ge 2 ]] || { echo "missing value for --target-dir" >&2; exit 2; }
      TARGET_DIR="$2"
      shift 2
      ;;
    --allow-dirty)
      ALLOW_DIRTY=1
      shift
      ;;
    -h|--help)
      usage
      exit 0
      ;;
    *)
      echo "unknown argument: $1" >&2
      usage >&2
      exit 2
      ;;
  esac
done

cd "$ROOT"

if [[ "$(uname -s)" != "Linux" || "$(uname -m)" != "x86_64" ]]; then
  echo "package-linux-portable.sh requires Linux x86_64 (got $(uname -s)/$(uname -m))" >&2
  exit 1
fi

if [[ "$ALLOW_DIRTY" -ne 1 ]]; then
  if [[ -n "$(git status --porcelain --untracked-files=no)" ]]; then
    echo "refusing to package dirty git checkout (pass --allow-dirty for local testing)" >&2
    exit 1
  fi
fi

CARGO_VERSION="$(python3 -c '
import pathlib, re
text = pathlib.Path("Cargo.toml").read_text(encoding="utf-8")
m = re.search(r"(?ms)^\[workspace\.package\]\s.*?^version\s*=\s*\"([0-9]+\.[0-9]+\.[0-9]+)\"", text)
if not m:
    raise SystemExit("could not determine workspace package version from Cargo.toml")
print(m.group(1))
')"

if [[ -z "$VERSION" ]]; then
  VERSION="$CARGO_VERSION"
fi

if [[ ! "$VERSION" =~ ^[0-9]+\.[0-9]+\.[0-9]+(-[A-Za-z0-9.]+)?$ ]]; then
  echo "invalid version string: $VERSION" >&2
  exit 2
fi

VERSION_BASE="${VERSION%%-*}"
if [[ "$VERSION_BASE" != "$CARGO_VERSION" ]]; then
  echo "package version base ($VERSION_BASE) does not match Cargo.toml workspace version ($CARGO_VERSION)" >&2
  exit 2
fi

if [[ -z "$OUT_DIR" ]]; then
  OUT_DIR="$ROOT/artifacts/linux-portable"
fi
mkdir -p "$OUT_DIR"
OUT_DIR="$(cd "$OUT_DIR" && pwd)"

if [[ -n "$TARGET_DIR" ]]; then
  export CARGO_TARGET_DIR="$TARGET_DIR"
fi

WORK="$(mktemp -d "${TMPDIR:-/tmp}/rwildfire-linux-pkg.XXXXXX")"
trap 'rm -rf "$WORK"' EXIT

echo "Building locked release binaries (rwildfire + rwildfire-desktop)..."
cargo build --locked --release -p rwildfire-cpu --bin rwildfire
cargo build --locked --release -p rwildfire-desktop

EFFECTIVE_TARGET="${CARGO_TARGET_DIR:-$ROOT/target}"
CLI_BIN="$EFFECTIVE_TARGET/release/rwildfire"
DESKTOP_BIN="$EFFECTIVE_TARGET/release/rwildfire-desktop"

for bin in "$CLI_BIN" "$DESKTOP_BIN"; do
  if [[ ! -x "$bin" ]]; then
    echo "expected built release binary at $bin" >&2
    exit 1
  fi
done

PREFIX="rwildfire-${VERSION}-linux-x86_64"
STAGE="$WORK/stage/$PREFIX"
STAGE_OUT="$WORK/out"
mkdir -p "$STAGE" "$STAGE_OUT"

install -m 0755 "$CLI_BIN" "$STAGE/rwildfire"
install -m 0755 "$DESKTOP_BIN" "$STAGE/rwildfire-desktop"

DOCS=(
  Cargo.lock
  README.md
  LICENSE
  LICENSE-APACHE-2.0
  LICENSE-FASTNOISE
  LICENSE-LGPL-2.1
  NOTICE.md
  THIRD-PARTY-NOTICES.txt
)
for doc in "${DOCS[@]}"; do
  if [[ ! -f "$ROOT/$doc" ]]; then
    echo "missing required notice/license document: $doc" >&2
    exit 1
  fi
  install -m 0644 "$ROOT/$doc" "$STAGE/$doc"
done

COMMIT="$(git rev-parse HEAD 2>/dev/null || echo unknown)"
DIRTY_NOTE="clean"
if [[ -n "$(git status --porcelain --untracked-files=no 2>/dev/null || true)" ]]; then
  DIRTY_NOTE="dirty-local"
fi
LOCK_SHA="$(python3 -c '
import hashlib, pathlib
raw = pathlib.Path("Cargo.lock").read_bytes().replace(b"\r\n", b"\n")
print(hashlib.sha256(raw).hexdigest())
')"
RUSTC_VV="$(rustc -Vv)"
SOURCE_DATE_EPOCH="${SOURCE_DATE_EPOCH:-$(git log -1 --format=%ct 2>/dev/null || echo 0)}"

cat > "$STAGE/SOURCE.txt" <<EOF
Package: $PREFIX
Workspace version: $CARGO_VERSION
Source commit: $COMMIT ($DIRTY_NOTE)
Cargo.lock LF SHA-256: $LOCK_SHA
Build host: $(uname -s) $(uname -m)
Dependency notices: Cargo.lock records the exact locked Rust dependency graph;
  THIRD-PARTY-NOTICES.txt is the shared Windows x64 baseline notice document.

Compiler:
$RUSTC_VV
EOF

ARCHIVE_NAME="rwildfire-linux-x86_64.tar.gz"
STAGED_ARCHIVE="$STAGE_OUT/$ARCHIVE_NAME"
tar \
  --sort=name \
  --mtime="@${SOURCE_DATE_EPOCH}" \
  --owner=0 \
  --group=0 \
  --numeric-owner \
  -C "$WORK/stage" \
  -cf - \
  "$PREFIX" | gzip -n > "$STAGED_ARCHIVE"

(
  cd "$STAGE_OUT"
  sha256sum "$ARCHIVE_NAME" > SHA256SUMS.txt
  sha256sum -c SHA256SUMS.txt
)

# Verify archive entry set exactly matches the expected staged files.
EXPECTED_LIST="$WORK/expected.txt"
ACTUAL_LIST="$WORK/actual.txt"
{
  echo "$PREFIX/rwildfire"
  echo "$PREFIX/rwildfire-desktop"
  for doc in "${DOCS[@]}"; do
    echo "$PREFIX/$doc"
  done
  echo "$PREFIX/SOURCE.txt"
} | LC_ALL=C sort > "$EXPECTED_LIST"

tar -tzf "$STAGED_ARCHIVE" | sed 's|/$||' | grep -v "^${PREFIX}$" | LC_ALL=C sort > "$ACTUAL_LIST"
if ! diff -u "$EXPECTED_LIST" "$ACTUAL_LIST"; then
  echo "unexpected tarball contents in $STAGED_ARCHIVE" >&2
  exit 1
fi

# Extract into a fresh directory and smoke-test both executables before publishing.
EXTRACT="$WORK/extracted"
mkdir -p "$EXTRACT"
tar -xzf "$STAGED_ARCHIVE" -C "$EXTRACT"

EXT_DESKTOP="$EXTRACT/$PREFIX/rwildfire-desktop"
EXT_CLI="$EXTRACT/$PREFIX/rwildfire"

DESKTOP_VER="$("$EXT_DESKTOP" --version)"
if [[ "$DESKTOP_VER" != "rwildfire-desktop ${CARGO_VERSION}" ]]; then
  echo "rwildfire-desktop --version mismatch: expected 'rwildfire-desktop ${CARGO_VERSION}', got '$DESKTOP_VER'" >&2
  exit 1
fi
echo "Extracted Linux desktop executable: $DESKTOP_VER"

CLI_VER="$("$EXT_CLI" --version)"
if [[ "$CLI_VER" != "rwildfire ${CARGO_VERSION}" ]]; then
  echo "rwildfire --version mismatch: expected 'rwildfire ${CARGO_VERSION}', got '$CLI_VER'" >&2
  exit 1
fi
echo "Extracted Linux CLI executable: $CLI_VER"

INSPECT_JSON="$("$EXT_CLI" inspect "$ROOT/fixtures/translation-only.flame" --json)"
python3 - "$INSPECT_JSON" <<'PY'
import json, sys
data = json.loads(sys.argv[1])
assert data.get("admitted") is True, f"expected admitted=true: {data}"
assert data.get("layout") == "flat", f"expected layout=flat: {data}"
PY

DRY_OUT="$WORK/dry-run.png"
DRY_JSON="$("$EXT_CLI" render "$ROOT/fixtures/translation-only.flame" -o "$DRY_OUT" --dry-run --json)"
python3 - "$DRY_JSON" "$DRY_OUT" <<'PY'
import json, pathlib, sys
data = json.loads(sys.argv[1])
assert data.get("ok") is True and data.get("dry_run") is True, f"unexpected dry-run JSON: {data}"
assert not pathlib.Path(sys.argv[2]).exists(), "dry-run must not write output file"
PY

SMOKE_PNG="$WORK/smoke.png"
RENDER_JSON="$("$EXT_CLI" render "$ROOT/fixtures/translation-only.flame" -o "$SMOKE_PNG" --width 64 --height 48 --quality 2 --threads 2 --json)"
python3 - "$RENDER_JSON" "$SMOKE_PNG" <<'PY'
import json, pathlib, sys
data = json.loads(sys.argv[1])
assert data.get("ok") is True, f"unexpected render JSON: {data}"
raw = pathlib.Path(sys.argv[2]).read_bytes()
assert raw[:8] == b"\x89PNG\r\n\x1a\n" and len(raw) > 64, "invalid PNG output"
PY

# All checks passed: publish staged tarball + checksums into OUT_DIR.
install -m 0644 "$STAGED_ARCHIVE" "$OUT_DIR/$ARCHIVE_NAME"
install -m 0644 "$STAGE_OUT/SHA256SUMS.txt" "$OUT_DIR/SHA256SUMS.txt"
(
  cd "$OUT_DIR"
  sha256sum -c SHA256SUMS.txt
)

echo "Packaged Linux x86_64 tarball and smoke tests passed: $OUT_DIR/$ARCHIVE_NAME"
