#!/usr/bin/env bash
# =============================================================================
# Flowork OS theme manager
# Co-authored-by: Flowork OS <agent@floworkos.com>
# =============================================================================
set -e

GTK_THEME_NAME="Adwaita-dark"
ICON_THEME="Flowork-Quantum-Glass"
CURSOR_THEME="Adwaita"
FONT_NAME="Inter 10"

apply_theme() {
  echo "=========================================================="
  echo "⚡ APPLYING FLOWORK ACCENTS (GTK fallback: $GTK_THEME_NAME)"
  echo "=========================================================="

  # 1. Keep the Xfwm fallback on its stock theme; Flowork WM owns its own frames.
  if command -v xfconf-query >/dev/null 2>&1; then
    xfconf-query -c xsettings -p /Net/ThemeName -s "$GTK_THEME_NAME" --create -t string 2>/dev/null || true
    xfconf-query -c xsettings -p /Net/IconThemeName -s "$ICON_THEME" --create -t string 2>/dev/null || true
    xfconf-query -c xsettings -p /Gtk/CursorThemeName -s "$CURSOR_THEME" --create -t string 2>/dev/null || true
    xfconf-query -c xfwm4 -p /general/theme -s "Default" --create -t string 2>/dev/null || true
    xfconf-query -c xfwm4 -p /general/button_layout -s "|HMC" --create -t string 2>/dev/null || true
  fi

  # 2. XSettings Daemon & GTK3/GTK4 configs
  mkdir -p "$HOME/.config/gtk-3.0" "$HOME/.config/xsettingsd"
  cat << EOF_GTK > "$HOME/.config/gtk-3.0/settings.ini"
[Settings]
gtk-theme-name=$GTK_THEME_NAME
gtk-icon-theme-name=$ICON_THEME
gtk-cursor-theme-name=$CURSOR_THEME
gtk-font-name=$FONT_NAME
gtk-application-prefer-dark-theme=1
gtk-button-images=1
gtk-menu-images=1
gtk-enable-event-sounds=0
gtk-enable-input-feedback-sounds=0
gtk-xft-antialias=1
gtk-xft-hinting=1
gtk-xft-hintstyle=hintslight
gtk-xft-rgba=rgb
gtk-decoration-layout=:minimize,maximize,close
EOF_GTK

  cat << EOF_GTK2 > "$HOME/.gtkrc-2.0"
gtk-theme-name="$GTK_THEME_NAME"
gtk-icon-theme-name="$ICON_THEME"
gtk-font-name="$FONT_NAME"
gtk-cursor-theme-name="$CURSOR_THEME"
EOF_GTK2

  cat << EOF_XSET > "$HOME/.config/xsettingsd/xsettingsd.conf"
Net/ThemeName "$GTK_THEME_NAME"
Net/IconThemeName "$ICON_THEME"
Gtk/CursorThemeName "$CURSOR_THEME"
Gtk/FontName "$FONT_NAME"
Net/EnableEventSounds 0
Net/EnableInputFeedbackSounds 0
Xft/Antialias 1
Xft/Hinting 1
Xft/HintStyle "hintslight"
Xft/RGBA "rgb"
Gtk/DecorationLayout ":minimize,maximize,close"
EOF_XSET

  rm -f "$HOME/.config/gtk-3.0/gtk.css" "$HOME/.config/gtk-4.0/gtk.css"
  gsettings set org.gnome.desktop.interface color-scheme 'prefer-dark' 2>/dev/null || true

  # 4. Reload xsettingsd
  pkill -HUP xsettingsd 2>/dev/null || true

  # 5. Plank Dock Theme
  gsettings set net.launchpad.plank.dock.settings:/net/launchpad/plank/docks/dock1/ theme "Flowork-Modern" 2>/dev/null || true

  echo "✅ Flowork accents, Adwaita GTK, and stock Xfwm settings applied successfully."
}

case "$1" in
  --status|-s)
    if [ -x /opt/floworkos/bin/flowork-theme-engine ]; then
      /opt/floworkos/bin/flowork-theme-engine get
    else
      echo "📊 CURRENT FLOWORK THEME STATUS"
      echo "=========================================================="
      echo "🎨 GTK Theme:    $GTK_THEME_NAME"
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
