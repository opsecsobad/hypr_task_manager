#!/usr/bin/env bash
# Build Task Manager and add it to your app launcher (per-user, no root needed).
#
#   ./install.sh             build (release) and install
#   ./install.sh --uninstall remove everything this script installed
set -euo pipefail

cd "$(dirname "$0")"

BIN_DIR="${XDG_BIN_HOME:-$HOME/.local/bin}"
DATA_DIR="${XDG_DATA_HOME:-$HOME/.local/share}"
APP_DIR="$DATA_DIR/applications"
ICON_DIR="$DATA_DIR/icons/hicolor/scalable/apps"

refresh() {
    command -v update-desktop-database >/dev/null && update-desktop-database -q "$APP_DIR" || true
    command -v gtk-update-icon-cache >/dev/null && gtk-update-icon-cache -q -t "$DATA_DIR/icons/hicolor" || true
}

if [[ "${1:-}" == "--uninstall" ]]; then
    rm -f "$BIN_DIR/task-manager" "$APP_DIR/task-manager.desktop" "$ICON_DIR/task-manager.svg"
    refresh
    echo "Task Manager uninstalled."
    exit 0
fi

if ! command -v cargo >/dev/null; then
    echo "error: cargo not found. Install Rust first (e.g. 'sudo pacman -S rustup && rustup default stable')." >&2
    exit 1
fi

echo "Building (release)... the first build takes a few minutes."
cargo build --release --locked

install -Dm755 target/release/task-manager "$BIN_DIR/task-manager"
install -Dm644 assets/task-manager.svg "$ICON_DIR/task-manager.svg"
# Point Exec at the installed binary so the launcher works even if ~/.local/bin isn't on PATH.
mkdir -p "$APP_DIR"
sed "s|^Exec=.*|Exec=$BIN_DIR/task-manager|" task-manager.desktop > "$APP_DIR/task-manager.desktop"
chmod 644 "$APP_DIR/task-manager.desktop"
refresh

echo "Installed:"
echo "  $BIN_DIR/task-manager"
echo "  $APP_DIR/task-manager.desktop"
echo "  $ICON_DIR/task-manager.svg"
echo "Search for \"Task Manager\" in your app launcher."
