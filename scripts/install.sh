#!/usr/bin/env bash
set -euo pipefail

REPO="RomaFka28/AdaptiveMind"
VERSION="${ADAPTIVEMIND_VERSION:-latest}"
INSTALL_DIR="${ADAPTIVEMIND_INSTALL_DIR:-$HOME/.local/bin}"
SKIP_PLUGIN=0
INSTALL_CODEX=0
INSTALL_OPENCODE=0

for arg in "$@"; do
  case "$arg" in
    --skip-plugin) SKIP_PLUGIN=1 ;;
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

AGY_CONFIG_DIR="$HOME/.gemini/config"
if [ "$SKIP_PLUGIN" -eq 0 ] && [ -d "$AGY_CONFIG_DIR" ] && [ -d "$TMP_DIR/extract/plugin" ]; then
  PLUGIN_DST="$AGY_CONFIG_DIR/plugins/adaptivemind"
  mkdir -p "$PLUGIN_DST"
  cp -R "$TMP_DIR/extract/plugin/." "$PLUGIN_DST/"

  if [ -f "$AGY_CONFIG_DIR/mcp_config.json" ] && grep -q '"adaptivemind"' "$AGY_CONFIG_DIR/mcp_config.json"; then
    rm -f "$PLUGIN_DST/mcp_config.json"
    echo "==> Installed AdaptiveMind plugin to $PLUGIN_DST"
    echo "    Note: skipped plugin/mcp_config.json because your standalone mcp_config.json already defines 'adaptivemind'."
  else
    echo "==> Installed AdaptiveMind plugin (with MCP + rule + skill) to $PLUGIN_DST"
  fi
fi

if [ "$INSTALL_CODEX" -eq 1 ]; then
  "$INSTALL_DIR/adaptivemind" install --target codex --scope global --yes
fi
if [ "$INSTALL_OPENCODE" -eq 1 ]; then
  "$INSTALL_DIR/adaptivemind" install --target opencode --scope global --yes
fi

echo ""
echo "AdaptiveMind installed! Quick check:"
echo "  adaptivemind stats --global-db"
echo "  adaptivemind projects --global-db"
