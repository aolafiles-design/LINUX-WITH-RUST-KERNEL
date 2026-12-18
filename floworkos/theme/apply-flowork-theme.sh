#!/usr/bin/env bash
# =============================================================================
# Flowork OS theme manager
# Co-authored-by: Flowork OS <agent@floworkos.com>
# =============================================================================
set -e

ICON_THEME="Flowork-Quantum-Glass"
CURSOR_THEME="Adwaita"
FONT_NAME="Inter 10"

apply_theme() {
  echo "=========================================================="
  echo "⚡ APPLYING FLOWORK ICONS AND ACCENTS"
  echo "=========================================================="

  # 1. Keep the Xfwm fallback on its stock theme; Flowork WM owns its own frames.
  if command -v xfconf-query >/dev/null 2>&1; then
    xfconf-query -c xsettings -p /Net/IconThemeName -s "$ICON_THEME" --create -t string 2>/dev/null || true
    xfconf-query -c xsettings -p /Gtk/CursorThemeName -s "$CURSOR_THEME" --create -t string 2>/dev/null || true
    xfconf-query -c xfwm4 -p /general/theme -s "Default" --create -t string 2>/dev/null || true
    xfconf-query -c xfwm4 -p /general/button_layout -s "|HMC" --create -t string 2>/dev/null || true
  fi

  # 2. Keep icon, cursor, and font preferences for legacy applications.
  mkdir -p "$HOME/.config/gtk-3.0" "$HOME/.config/xsettingsd"
  cat << EOF_GTK > "$HOME/.config/gtk-3.0/settings.ini"
[Settings]
gtk-icon-theme-name=$ICON_THEME
gtk-cursor-theme-name=$CURSOR_THEME
gtk-font-name=$FONT_NAME
EOF_GTK

  rm -f "$HOME/.gtkrc-2.0"

  cat << EOF_XSET > "$HOME/.config/xsettingsd/xsettingsd.conf"
Net/IconThemeName "$ICON_THEME"
Gtk/CursorThemeName "$CURSOR_THEME"
Gtk/FontName "$FONT_NAME"
EOF_XSET

  rm -f "$HOME/.config/gtk-3.0/gtk.css" "$HOME/.config/gtk-4.0/gtk.css"

  # 4. Reload xsettingsd and keep the fallback window manager unthemed.
  pkill -HUP xsettingsd 2>/dev/null || true

  # 5. Plank Dock Theme
  gsettings set net.launchpad.plank.dock.settings:/net/launchpad/plank/docks/dock1/ theme "Flowork-Modern" 2>/dev/null || true

  echo "✅ Flowork icons, accents, and stock Xfwm settings applied successfully."
}

case "$1" in
  --status|-s)
    if [ -x /opt/floworkos/bin/flowork-theme-engine ]; then
      /opt/floworkos/bin/flowork-theme-engine get
    else
      echo "📊 CURRENT FLOWORK THEME STATUS"
      echo "=========================================================="
      echo "🎨 Flowork theme: Slint palette"
      echo "🔘 Icons:        $ICON_THEME"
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
