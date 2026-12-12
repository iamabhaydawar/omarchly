#!/usr/bin/env bash
# Removes Omarchly. Settings, keys and saved sessions stay unless --purge.
set -euo pipefail

APP_ID="dev.omarchly.Omarchly"
HYPR_DIR="$HOME/.config/hypr"

"$HOME/.local/bin/omarchly" quit 2>/dev/null || true
rm -f "$HOME/.local/bin/omarchly" \
  "$HOME/.local/share/applications/$APP_ID.desktop" \
  "$HOME/.local/share/icons/hicolor/scalable/apps/$APP_ID.svg" \
  "$HYPR_DIR/omarchly.lua" \
  "$HOME/.local/share/omarchly/source"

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
