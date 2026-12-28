#!/usr/bin/env bash
set -euo pipefail

REPO="RomaFka28/AdaptiveMind"
VERSION="${ADAPTIVEMIND_VERSION:-latest}"
INSTALL_DIR="${ADAPTIVEMIND_INSTALL_DIR:-$HOME/.local/bin}"
SKIP_PLUGIN=0
INSTALL_CODEX=1
INSTALL_OPENCODE=0

for arg in "$@"; do
  case "$arg" in
    --skip-plugin) SKIP_PLUGIN=1 ;;
    --skip-codex) INSTALL_CODEX=0 ;;
    --codex) INSTALL_CODEX=1 ;;
    --opencode) INSTALL_OPENCODE=1 ;;
    --version=*) VERSION="${arg#*=}" ;;
    --install-dir=*) INSTALL_DIR="${arg#*=}" ;;
    *)
      echo "Unknown option: $arg" >&2
      exit 1
      ;;
  esac
done

OS="$(uname -s)"
ARCH="$(uname -m)"
case "$OS:$ARCH" in
  Darwin:arm64)   ASSET="adaptivemind-macos-aarch64.tar.gz" ;;
  Darwin:x86_64)  ASSET="adaptivemind-macos-x86_64.tar.gz" ;;
  Linux:x86_64)   ASSET="adaptivemind-linux-x86_64.tar.gz" ;;
  *)
    echo "Unsupported platform: $OS/$ARCH. Build from source with: cargo build --release" >&2
    exit 1
    ;;
esac

if [ "$VERSION" = "latest" ]; then
  URL="https://github.com/$REPO/releases/latest/download/$ASSET"
else
  URL="https://github.com/$REPO/releases/download/$VERSION/$ASSET"
fi

TMP_DIR="$(mktemp -d)"
trap 'rm -rf "$TMP_DIR"' EXIT

echo "==> Downloading AdaptiveMind ($VERSION) from $URL ..."
curl -fsSL "$URL" -o "$TMP_DIR/$ASSET"
curl -fsSL "${URL%/*}/checksums.txt" -o "$TMP_DIR/checksums.txt"
expected="$(awk -v asset="$ASSET" '$2 == asset {print $1}' "$TMP_DIR/checksums.txt")"
if command -v sha256sum >/dev/null 2>&1; then
  actual="$(sha256sum "$TMP_DIR/$ASSET")"
else
  actual="$(shasum -a 256 "$TMP_DIR/$ASSET")"
fi
if [[ ! "$expected" =~ ^[0-9a-f]{64}$ || "$expected" != "${actual%% *}" ]]; then
  echo "SHA-256 verification failed for $ASSET" >&2
  exit 1
fi
mkdir -p "$TMP_DIR/extract" "$INSTALL_DIR"
tar -xzf "$TMP_DIR/$ASSET" -C "$TMP_DIR/extract"

install -m 0755 "$TMP_DIR/extract/adaptivemind" "$INSTALL_DIR/adaptivemind"
echo "==> Installed binary to $INSTALL_DIR/adaptivemind"

case ":$PATH:" in
  *":$INSTALL_DIR:"*) ;;
  *)
    echo "    Note: add $INSTALL_DIR to your PATH (e.g. export PATH=\"$INSTALL_DIR:\$PATH\")."
    ;;
esac

bin="$INSTALL_DIR/adaptivemind"
"$bin" check-mcp
for mode in --dry-run --yes; do
  if [ "$INSTALL_CODEX" -eq 1 ]; then
    "$bin" install --target codex --scope global "$mode"
  fi
  if [ "$SKIP_PLUGIN" -eq 0 ]; then
    "$bin" install --target antigravity --scope global "$mode"
  fi
  if [ "$INSTALL_OPENCODE" -eq 1 ]; then
    "$bin" install --target opencode --scope global "$mode"
  fi
done

echo "AdaptiveMind installed. Restart your clients and review MCP and hook permissions."
