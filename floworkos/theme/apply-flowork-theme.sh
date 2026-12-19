#!/usr/bin/env bash
# =============================================================================
# Flowork OS theme manager
# Co-authored-by: Flowork OS <agent@floworkos.com>
# =============================================================================
set -e

apply_theme() {
  echo "=========================================================="
  echo "⚡ APPLYING FLOWORK ACCENTS"
  echo "=========================================================="

  # Keep Xfwm on its stock theme; Flowork WM owns its own frames.
  if command -v xfconf-query >/dev/null 2>&1; then
    xfconf-query -c xfwm4 -p /general/theme -s "Default" --create -t string 2>/dev/null || true
    xfconf-query -c xfwm4 -p /general/button_layout -s "|HMC" --create -t string 2>/dev/null || true
  fi

  # Set Plank's own theme without changing desktop-wide GTK/GNOME settings.
  gsettings set net.launchpad.plank.dock.settings:/net/launchpad/plank/docks/dock1/ theme "Flowork-Modern" 2>/dev/null || true

  echo "✅ Flowork accents, Plank theme, and stock Xfwm settings applied successfully."
}

case "$1" in
  --status|-s)
    if [ -x /opt/floworkos/bin/flowork-theme-engine ]; then
      /opt/floworkos/bin/flowork-theme-engine get
    else
      echo "📊 CURRENT FLOWORK THEME STATUS"
      echo "=========================================================="
      echo "🎨 Theme state is managed by the Flowork accent engine."
      echo "=========================================================="
    fi
    ;;
  *)
    apply_theme
    if [ -x /opt/floworkos/bin/flowork-theme-engine ]; then
      TARGET_THEME="${1:-matrix-razor}"
      /opt/floworkos/bin/flowork-theme-engine set "$TARGET_THEME" 2>/dev/null || true
    fi
    ;;
esac
