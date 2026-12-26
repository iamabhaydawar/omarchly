#!/usr/bin/env bash
# Removes Omarchly. Settings, keys and saved sessions stay unless --purge.
set -euo pipefail

APP_ID="dev.omarchly.Omarchly"
HYPR_DIR="$HOME/.config/hypr"

"$HOME/.local/bin/omarchly" quit 2>/dev/null || true
if [[ -n "${HYPRLAND_INSTANCE_SIGNATURE:-}" ]] && hyprctl plugin list 2>/dev/null | grep -q 'omarchly-capture'; then
  hyprctl plugin unload "$HOME/.local/lib/omarchly/omarchly-capture.so" >/dev/null 2>&1 || true
fi
rm -f "$HOME/.local/bin/omarchly" \
  "$HOME/.local/share/applications/$APP_ID.desktop" \
  "$HOME/.local/share/icons/hicolor/256x256/apps/$APP_ID.png" \
  "$HOME/.local/share/icons/hicolor/symbolic/apps/$APP_ID-symbolic.svg" \
  "$HYPR_DIR/omarchly.lua" \
  "$HOME/.local/lib/omarchly/omarchly-capture.so" \
  "$HOME/.local/lib/omarchly/omarchly-offline" \
  "$HOME/.local/share/omarchly/source"

# The offline helper's speech models (offline-helper/install.sh fetches them).
rm -rf "$HOME/.local/share/omarchly/offline"

# The themed icon: its templates, then let Omarchy drop the drawn icon and
# its link. Without Omarchy's icon sets it's a plain file.
rm -f "$HOME"/.config/omarchy/icons/*/"$APP_ID.svg.tpl"
if command -v omarchy-theme-set-icons >/dev/null; then
  omarchy-theme-set-icons >/dev/null 2>&1 || true
fi
icon="$HOME/.local/share/icons/hicolor/scalable/apps/$APP_ID.svg"
if [[ -f $icon && ! -L $icon ]]; then rm -f "$icon"; fi

if [[ -f "$HYPR_DIR/hyprland.lua" ]]; then
  sed -i '/^-- Omarchly overlay: window rules and keybindings$/d; /hypr\.omarchly/d' "$HYPR_DIR/hyprland.lua"
  [[ -n "${HYPRLAND_INSTANCE_SIGNATURE:-}" ]] && hyprctl reload >/dev/null || true
fi

if [[ "${1:-}" == "--purge" ]]; then
  rm -rf "$HOME/.config/omarchly" "$HOME/.local/share/omarchly"
  echo "Omarchly removed, with its settings, keys and sessions."
else
  echo "Omarchly removed. Kept ~/.config/omarchly (settings, keys) and ~/.local/share/omarchly (sessions); use --purge to delete them."
fi
