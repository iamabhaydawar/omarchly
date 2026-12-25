#!/usr/bin/env bash
# Builds and installs Omarchly for the current user on Omarchy / Arch.
#   ./install.sh            build, install, hook into Hyprland
#   ./install.sh --no-deps  skip the pacman step
set -euo pipefail
cd "$(dirname "$0")"

BIN_DIR="$HOME/.local/bin"
APPS_DIR="$HOME/.local/share/applications"
ICON_DIR="$HOME/.local/share/icons/hicolor/scalable/apps"
HYPR_DIR="$HOME/.config/hypr"
APP_ID="dev.omarchly.Omarchly"

say() { printf '\033[1;34m==>\033[0m %s\n' "$*"; }
warn() { printf '\033[1;33m!!\033[0m %s\n' "$*"; }

if [[ "${1:-}" != "--no-deps" ]]; then
  say "Checking packages"
  pkgs=(gtk4 gtk4-layer-shell pkgconf base-devel openssl grim slurp libpulse xdg-utils poppler libnotify git)
  command -v cargo >/dev/null || pkgs+=(rust)
  missing=()
  for p in "${pkgs[@]}"; do pacman -Qq "$p" &>/dev/null || missing+=("$p"); done
  if ((${#missing[@]})); then
    say "Installing: ${missing[*]}"
    sudo pacman -S --needed "${missing[@]}"
  fi
fi

say "Building (release, takes a few minutes the first time)"
locked=()
[[ -f Cargo.lock ]] && locked=(--locked)
cargo build --release "${locked[@]}" -p omarchly

say "Installing to $BIN_DIR"
install -Dm755 target/release/omarchly "$BIN_DIR/omarchly"
mkdir -p "$APPS_DIR"
# The icon. On Omarchy it follows the theme like the other app icons: a
# template in each of Omarchy's icon sets (laid over the built-in set of
# that name) that omarchy-theme-set-icons redraws on every theme switch. A
# black and white PNG stands behind it for the "original" set and other
# desktops; the dock prefers the themed SVG whenever there is one.
install -Dm644 packaging/omarchly-256.png "$HOME/.local/share/icons/hicolor/256x256/apps/$APP_ID.png"
install -Dm644 "packaging/icons/$APP_ID-symbolic.svg" "$HOME/.local/share/icons/hicolor/symbolic/apps/$APP_ID-symbolic.svg"
OMARCHY_ICONS="${OMARCHY_PATH:-/usr/share/omarchy}/icons"
if command -v omarchy-theme-set-icons >/dev/null && [[ -d $OMARCHY_ICONS ]]; then
  # An icon file of our own here would stop Omarchy linking the themed one.
  if [[ -f "$ICON_DIR/$APP_ID.svg" && ! -L "$ICON_DIR/$APP_ID.svg" ]]; then rm -f "$ICON_DIR/$APP_ID.svg"; fi
  for set in "$OMARCHY_ICONS"/*/; do
    set=$(basename "$set")
    [[ $set == original ]] && continue
    install -Dm644 "packaging/icons/$APP_ID.svg.tpl" "$HOME/.config/omarchy/icons/$set/$APP_ID.svg.tpl"
  done
  omarchy-theme-set-icons >/dev/null 2>&1 || warn "Couldn't draw the themed icon yet; it appears after the next theme switch."
else
  install -Dm644 packaging/omarchly.svg "$ICON_DIR/$APP_ID.svg"
fi
sed "s|^Exec=omarchly|Exec=$BIN_DIR/omarchly|" packaging/$APP_ID.desktop >"$APPS_DIR/$APP_ID.desktop.tmp"
install -Dm644 "$APPS_DIR/$APP_ID.desktop.tmp" "$APPS_DIR/$APP_ID.desktop"
rm -f "$APPS_DIR/$APP_ID.desktop.tmp"
command -v update-desktop-database >/dev/null && update-desktop-database "$APPS_DIR" 2>/dev/null || true

mkdir -p "$HOME/.config/omarchly/context" "$HOME/.config/omarchly/modes"
# The dashboard's "Check for updates" pulls from this checkout.
mkdir -p "$HOME/.local/share/omarchly"
if [[ -d .git ]]; then
  pwd >"$HOME/.local/share/omarchly/source"
fi

# The capture plugin: whole-screen shares and screenshots show what's behind
# Omarchly in undetectable mode instead of a black box. Built against the
# installed Hyprland, so it's rebuilt on every install (run this again after a
# Hyprland update). Skip it with OMARCHLY_NO_CAPTURE_PLUGIN=1.
PLUGIN_DIR="$HOME/.local/lib/omarchly"
PLUGIN="$PLUGIN_DIR/omarchly-capture.so"
if [[ -z "${OMARCHLY_NO_CAPTURE_PLUGIN:-}" ]] && command -v Hyprland >/dev/null && pkg-config --exists hyprland 2>/dev/null; then
  say "Building the Hyprland capture plugin"
  if make -s -C hyprland-plugin >/dev/null; then
    install -Dm755 hyprland-plugin/omarchly-capture.so "$PLUGIN"
    if [[ -n "${HYPRLAND_INSTANCE_SIGNATURE:-}" ]] && hyprctl plugin list 2>/dev/null | grep -q 'omarchly-capture'; then
      # Swap in the new build now; the config loads it from here on.
      hyprctl plugin unload "$PLUGIN" >/dev/null 2>&1 || true
      hyprctl plugin load "$PLUGIN" >/dev/null 2>&1 || warn "Couldn't load the capture plugin; see omarchly doctor."
    fi
  else
    warn "Couldn't build the capture plugin; whole-screen shares will show Omarchly as a black box."
  fi
fi

if [[ -f "$HYPR_DIR/hyprland.lua" ]]; then
  say "Adding window rules and keybindings to Hyprland"
  if [[ -f "$HYPR_DIR/omarchly.lua" ]] && ! cmp -s omarchy/omarchly.lua "$HYPR_DIR/omarchly.lua"; then
    cp "$HYPR_DIR/omarchly.lua" "$HYPR_DIR/omarchly.lua.bak"
    warn "Your edited omarchly.lua was saved as omarchly.lua.bak"
  fi
  install -Dm644 omarchy/omarchly.lua "$HYPR_DIR/omarchly.lua"
  if ! grep -q 'hypr.omarchly' "$HYPR_DIR/hyprland.lua"; then
    cp "$HYPR_DIR/hyprland.lua" "$HYPR_DIR/hyprland.lua.bak-omarchly"
    printf '\n-- Omarchly overlay: window rules and keybindings\nrequire("default.hypr.require_optional").module("hypr.omarchly")\n' >>"$HYPR_DIR/hyprland.lua"
  fi
  if [[ -n "${HYPRLAND_INSTANCE_SIGNATURE:-}" ]]; then
    hyprctl reload >/dev/null && say "Hyprland reloaded"
  fi
else
  warn "No ~/.config/hypr/hyprland.lua (Omarchy 4). Add rules and keybindings yourself; see omarchy/omarchly.lua."
fi

case ":$PATH:" in
  *":$BIN_DIR:"*) ;;
  *) warn "$BIN_DIR is not on your PATH; Hyprland keys use the full path, but add it for the terminal." ;;
esac

say "Starting Omarchly in the background"
"$BIN_DIR/omarchly" quit 2>/dev/null || true
sleep 1
(setsid "$BIN_DIR/omarchly" --background >/dev/null 2>&1 &)

echo
"$BIN_DIR/omarchly" doctor || true
cat <<'EOF'

Next:
  1. Sign in to Claude:   ant auth login    (or paste an API key in the dashboard)
  2. Listening needs a transcription key: GROQ_API_KEY, or paste it in the dashboard.
  3. SUPER + ALT + D opens the dashboard (settings, sessions, modes, calendar).
     SUPER + ALT + \  shows the overlay.  SUPER + ALT + A assists.  SUPER + ALT + M starts a session.
EOF
