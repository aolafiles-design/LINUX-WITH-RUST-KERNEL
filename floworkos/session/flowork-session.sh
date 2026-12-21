#!/usr/bin/env bash
# =============================================================================
# 🚀 Flowork Sovereign Linux OS — Integrated Desktop Session Runner
# Architecture: Slint shell with transitional Xfwm4 window management
# Ultra-Lightweight, Modern & Blazingly Fast (<50MB RAM Footprint)
# Co-authored-by: Flowork OS <agent@floworkos.com>
# =============================================================================

if [ -n "${WAYLAND_DISPLAY:-}" ] || [ "${XDG_SESSION_TYPE:-}" = "wayland" ]; then
  printf '[Flowork] The legacy session runner still launches X11/Xfwm4 and cannot be used in a Wayland session.\n' >&2
  exit 1
fi
if [ -z "${DISPLAY:-}" ]; then
  printf '[Flowork] DISPLAY is unset; refusing to guess an X11 display for the legacy session.\n' >&2
  exit 1
fi

if [ -z "$FLOWORK_OS_ROOT" ]; then
  if [ -d "/opt/floworkos" ]; then
    FLOWORK_OS_ROOT="/opt/floworkos"
  elif [ -d "$HOME/floworkos" ]; then
    FLOWORK_OS_ROOT="$HOME/floworkos"
  else
    SESSION_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
    FLOWORK_OS_ROOT="$(cd "$SESSION_DIR/.." && pwd)"
  fi
fi

if [ -d "$HOME/.cargo/bin" ]; then
  export PATH="$FLOWORK_OS_ROOT/bin:$HOME/.cargo/bin:$HOME/.local/bin:/usr/local/bin:$PATH"
else
  export PATH="$FLOWORK_OS_ROOT/bin:$HOME/.local/bin:/usr/local/bin:$PATH"
fi
export FLOWORK_OS_SESSION=1
export FLOWORK_SOVEREIGN=1
export FLOWORK_VERSION="1.0.0"
export XDG_CURRENT_DESKTOP="Flowork"
export XDG_SESSION_DESKTOP="flowork"
export DESKTOP_SESSION="flowork"
export GTK_USE_PORTAL=1

for obsolete_profile_alias in "$HOME/.local/bin/mugshot" "$HOME/.local/bin/flowork-profile"; do
  if [ -L "$obsolete_profile_alias" ] \
    && [ "$(readlink -- "$obsolete_profile_alias")" = "/opt/floworkos/bin/flowork-profile" ]; then
    if ! rm -- "$obsolete_profile_alias"; then
      printf '[Flowork] Failed to remove obsolete profile alias: %s\n' "$obsolete_profile_alias" >&2
      exit 1
    fi
  fi
done

# The Slint shell replaces the legacy Xfce panel.
if ! install -D -m 0644 "$FLOWORK_OS_ROOT/session/flowork-panel.desktop" \
  "$HOME/.config/autostart/flowork-panel.desktop"; then
  printf '[Flowork] Failed to disable the legacy Xfce panel autostart.\n' >&2
  exit 1
fi

# Apply the optional Flowork glass compatibility shim to legacy applications.
if [ -f "/usr/lib/x86_64-linux-gnu/libflowork-glass.so" ]; then
  export LD_PRELOAD="/usr/lib/x86_64-linux-gnu/libflowork-glass.so${LD_PRELOAD:+:$LD_PRELOAD}"
fi

# Propagate the active display protocol to systemd user services. Importing
# both display variables lets Slint select Wayland when a Wayland session exists
# without changing the current X11 session's inherited DISPLAY.
if ! systemctl --user import-environment PATH DISPLAY WAYLAND_DISPLAY XDG_SESSION_TYPE XDG_RUNTIME_DIR XDG_CURRENT_DESKTOP FLOWORK_OS_ROOT LD_PRELOAD GTK_USE_PORTAL 2>/dev/null; then
  printf '[Flowork] Could not import session display variables into systemd user services; the Slint shell may not start.\n' >&2
fi

# Load Mr. Flow Sovereign Engine Configuration
if [ -f "$FLOWORK_OS_ROOT/system/mrflow.env" ]; then
  # shellcheck disable=SC1090
  source "$FLOWORK_OS_ROOT/system/mrflow.env"
fi

TARGET_DISPLAY="$DISPLAY"
echo "=========================================================="
echo "⚡ FLOWORK SOVEREIGN LINUX DESKTOP INITIALIZING"
echo "🖥️  Target Display: $TARGET_DISPLAY"
echo "🔒 Architecture:   Flowork Sovereign Standalone Shell"
echo "=========================================================="

# Register Flowork application icons for system pixmaps and user theme cache
if [ -d "$FLOWORK_OS_ROOT/icons" ]; then
  mkdir -p "$HOME/.local/share/icons/hicolor/48x48/apps"
  cp -u "$FLOWORK_OS_ROOT"/icons/*.png "$HOME/.local/share/icons/hicolor/48x48/apps/" 2>/dev/null || true
  if [ -w "/usr/share/pixmaps" ]; then
    cp -u "$FLOWORK_OS_ROOT"/icons/*.png /usr/share/pixmaps/ 2>/dev/null || true
  fi
fi

# 3. Configure the retained X11 fallback window manager with its stock theme.
FLOWORK_SW_COMPOSITOR=0
if [ -x "$FLOWORK_OS_ROOT/bin/flowork-compositor" ] && "$FLOWORK_OS_ROOT/bin/flowork-compositor" --is-software >/dev/null 2>&1; then
  FLOWORK_SW_COMPOSITOR=1
fi

if command -v xfconf-query >/dev/null 2>&1; then
  xfconf-query -c xfwm4 -p /general/theme -s 'Default' --create -t string 2>/dev/null || true
  xfconf-query -c xfwm4 -p /general/button_layout -s '|HMC' --create -t string 2>/dev/null || true
  xfconf-query -c xfwm4 -p /general/use_compositing -s false --create -t bool 2>/dev/null || true
fi

# 5. Configure Flowork Keyboard Shortcuts
mkdir -p "$HOME/.config/xfce4/xfconf/xfce-perchannel-xml"
cat << 'EOF_KB' > "$HOME/.config/xfce4/xfconf/xfce-perchannel-xml/xfce4-keyboard-shortcuts.xml"
<?xml version="1.0" encoding="UTF-8"?>
<channel name="xfce4-keyboard-shortcuts" version="1.0">
  <property name="commands" type="empty">
    <property name="custom" type="empty">
      <property name="Print" type="string" value="/opt/floworkos/bin/flowork-screenshot"/>
      <property name="&lt;Shift&gt;Print" type="string" value="/opt/floworkos/bin/flowork-screenshot -a"/>
      <property name="&lt;Super&gt;space" type="string" value="/usr/local/bin/flowork-spotlight"/>
      <property name="&lt;Super&gt;a" type="string" value="/usr/local/bin/flowork-launchpad"/>
      <property name="F4" type="string" value="/usr/local/bin/flowork-launchpad"/>
      <property name="&lt;Primary&gt;&lt;Alt&gt;Delete" type="string" value="flowork-power-menu"/>
      <property name="XF86MonBrightnessUp" type="string" value="/usr/local/bin/flowork-brightness up"/>
      <property name="XF86MonBrightnessDown" type="string" value="/usr/local/bin/flowork-brightness down"/>
      <property name="XF86AudioRaiseVolume" type="string" value="pactl set-sink-volume @DEFAULT_SINK@ +5%"/>
      <property name="XF86AudioLowerVolume" type="string" value="pactl set-sink-volume @DEFAULT_SINK@ -5%"/>
      <property name="XF86AudioMute" type="string" value="pactl set-sink-mute @DEFAULT_SINK@ toggle"/>
      <property name="XF86AudioMicMute" type="string" value="pactl set-source-mute @DEFAULT_SOURCE@ toggle"/>
    </property>
  </property>
  <property name="xfwm4" type="empty">
    <property name="default" type="empty">
      <property name="&lt;Alt&gt;Tab" type="string" value="cycle_windows_key"/>
      <property name="&lt;Alt&gt;F4" type="string" value="close_window_key"/>
      <property name="&lt;Alt&gt;F10" type="string" value="maximize_window_key"/>
      <property name="&lt;Alt&gt;F9" type="string" value="hide_window_key"/>
    </property>
  </property>
</channel>
EOF_KB

# 6. Pre-configure Alacritty Terminal (Glass HUD 0.60, JetBrains Mono Bold, Pure Obsidian)
mkdir -p "$HOME/.config/alacritty"
if [ ! -f "$HOME/.config/alacritty/alacritty.toml" ]; then
  cat << 'EOF_ALACRITTY' > "$HOME/.config/alacritty/alacritty.toml"
[window]
startup_mode = "Windowed"
opacity = 0.60
blur = true
padding = { x = 20, y = 16 }
decorations = "full"

[font]
size = 12.0

[font.normal]
family = "JetBrains Mono"
style = "Bold"

[font.bold]
family = "JetBrains Mono"
style = "Bold"

[font.italic]
family = "JetBrains Mono"
style = "Italic"

[selection]
save_to_clipboard = true

[mouse]
hide_when_typing = false
bindings = [
  { mouse = "Right", action = "Paste" },
  { mouse = "Middle", action = "PasteSelection" }
]

[keyboard]
bindings = [
  { key = "C", mods = "Control|Shift", action = "Copy" },
  { key = "V", mods = "Control|Shift", action = "Paste" },
  { key = "V", mods = "Control", action = "Paste" },
  { key = "Insert", mods = "Shift", action = "Paste" },
  { key = "Copy", action = "Copy" },
  { key = "Paste", action = "Paste" }
]

[colors]
transparent_background_colors = true

[colors.primary]
background = "#000000"
foreground = "#ffffff"

[colors.cursor]
text = "#000000"
cursor = "#ffffff"

[colors.selection]
text = "#000000"
background = "#00ffff"

[colors.normal]
black = "#000000"
red = "#ff5555"
green = "#00ff66"
yellow = "#ffff00"
blue = "#00d4ff"
magenta = "#ff00ff"
cyan = "#00ffff"
white = "#ffffff"

[colors.bright]
black = "#475569"
red = "#ff6666"
green = "#33ff88"
yellow = "#ffff33"
blue = "#33ddff"
magenta = "#ff33ff"
cyan = "#33ffff"
white = "#ffffff"
EOF_ALACRITTY
fi

# 7. Permanent Dock Eradication Guard
killall -9 plank flowork-muelle-dock flowork-muelle-daemon 2>/dev/null || true

# 8. Clean Desktop & User Directories
mkdir -p "$HOME/Desktop" "$HOME/Documents" "$HOME/Downloads" "$HOME/Music" "$HOME/Pictures" "$HOME/Pictures/Screenshots" "$HOME/Videos" "$HOME/Games" "$HOME/Applications" "$HOME/Audio" "$HOME/Skills"
cat << 'EOF_DIRS' > "$HOME/.config/user-dirs.dirs"
XDG_DESKTOP_DIR="$HOME/Desktop"
XDG_DOWNLOAD_DIR="$HOME/Downloads"
XDG_TEMPLATES_DIR="$HOME/Templates"
XDG_PUBLICSHARE_DIR="$HOME/Public"
XDG_DOCUMENTS_DIR="$HOME/Documents"
XDG_MUSIC_DIR="$HOME/Music"
XDG_PICTURES_DIR="$HOME/Pictures"
XDG_VIDEOS_DIR="$HOME/Videos"
EOF_DIRS

# Clean standard and sovereign Flowork Files bookmarks.
mkdir -p "$HOME"/{Documents,Downloads,Music,Pictures,Videos,Games,Applications,Audio,Skills} 2>/dev/null || true
mkdir -p "$HOME/Pictures/Screenshots"
mkdir -p /opt/floworkos/{.fl_brain,history,history/chats,apps,screenshots,tools,agents,mcp,policies,skills,connector,system/triger,system/system_promp/promps} 2>/dev/null || true
chmod 777 /opt/floworkos/.fl_brain /opt/floworkos/history /opt/floworkos/history/chats 2>/dev/null || true
if [ -x "$FLOWORK_OS_ROOT/bin/flowork-sync-bookmarks" ]; then
  if ! "$FLOWORK_OS_ROOT/bin/flowork-sync-bookmarks"; then
    printf '[Flowork] Failed to synchronize Flowork Files bookmarks.\n' >&2
    exit 1
  fi
else
  printf '[Flowork] Bookmark synchronizer is missing: %s\n' \
    "$FLOWORK_OS_ROOT/bin/flowork-sync-bookmarks" >&2
  exit 1
fi


# 9. Clear wallpaper pixmaps so the Slint holographic desktop stays visible.
if command -v xprop >/dev/null 2>&1; then
  xprop -root -remove _XROOTPMAP_ID 2>/dev/null || true
  xprop -root -remove ESETROOT_PMAP_ID 2>/dev/null || true
fi

# 11. Start Polkit Agent & Network Applet
if [ -x "/usr/lib/policykit-1-gnome/polkit-gnome-authentication-agent-1" ] && ! pgrep -f "polkit-gnome" >/dev/null 2>&1; then
  /usr/lib/policykit-1-gnome/polkit-gnome-authentication-agent-1 &
fi
if command -v nm-applet >/dev/null 2>&1 && ! pgrep -f "nm-applet" >/dev/null 2>&1; then
  nm-applet &
fi

# 13. Launch Flowork System Daemon (Pure Rust on port 18090)
if [ -x "$FLOWORK_OS_ROOT/bin/flowork-sysd" ] && ! pgrep -f "flowork-sysd" >/dev/null 2>&1; then
  echo "[Flowork Session] Starting Flowork System Daemon (flowork-sysd)..."
  "$FLOWORK_OS_ROOT/bin/flowork-sysd" &
elif command -v flowork-sysd >/dev/null 2>&1 && ! pgrep -f "flowork-sysd" >/dev/null 2>&1; then
  flowork-sysd &
fi

# 14. Ensure Live Mount Compatibility for Calamares Installer
if [ -d "/run/live/medium" ] && [ ! -e "/cdrom" ]; then
  sudo ln -s /run/live/medium /cdrom 2>/dev/null || true
fi

# 15. Sync Desktop Applications & Enforce Sovereign Anti-Duplicate Menu Shield
mkdir -p "$HOME/.local/share/applications"

is_allowed_app_desktop() {
  local desktop_name="$1"
  local pattern
  while IFS= read -r pattern; do
    case "$pattern" in ""|\#*) continue ;; esac
    case "$desktop_name" in $pattern) return 0 ;; esac
  done < "$FLOWORK_OS_ROOT/system/desktop-app-allowlist.txt"
  return 1
}

# Keep only approved app launchers in the per-user menu; system settings stay available.
for app_entry in "$HOME/.local/share/applications/"*.desktop "$HOME/Desktop/"*.desktop; do
  [ -f "$app_entry" ] || continue
  if ! is_allowed_app_desktop "${app_entry##*/}"; then
    rm -f -- "$app_entry"
  fi
done

for app_dir in "$FLOWORK_OS_ROOT/apps" /usr/share/applications; do
  for app_entry in "$app_dir/"*.desktop; do
    [ -f "$app_entry" ] || continue
    is_allowed_app_desktop "${app_entry##*/}" || continue
    cp -f "$app_entry" "$HOME/.local/share/applications/"
  done
done

MIME_APPS_SOURCE="$FLOWORK_OS_ROOT/theme/mimeapps.list"
if [ ! -r "$MIME_APPS_SOURCE" ]; then
  printf '[Flowork] MIME default map is missing: %s\n' "$MIME_APPS_SOURCE" >&2
  exit 1
fi
if ! command -v update-desktop-database >/dev/null 2>&1; then
  printf '[Flowork] update-desktop-database is required to register application MIME types.\n' >&2
  exit 1
fi
if ! update-desktop-database "$HOME/.local/share/applications"; then
  printf '[Flowork] Failed to update the user desktop application database.\n' >&2
  exit 1
fi

if ! command -v xdg-mime >/dev/null 2>&1; then
  printf '[Flowork] xdg-mime is required to register default applications by file type.\n' >&2
  exit 1
fi
while IFS='=' read -r mime_type desktop_id; do
  [ -n "$mime_type" ] || continue
  case "$mime_type" in \#*) continue ;; esac
  desktop_id="${desktop_id%%;*}"
  if [ -z "$desktop_id" ] || ! xdg-mime default "$desktop_id" "$mime_type"; then
    printf '[Flowork] Failed to register %s as the default handler for %s.\n' \
      "$desktop_id" "$mime_type" >&2
    exit 1
  fi
  registered_id="$(xdg-mime query default "$mime_type" 2>/dev/null || true)"
  if [ "$registered_id" != "$desktop_id" ]; then
    printf '[Flowork] MIME handler verification failed for %s: expected %s, got %s.\n' \
      "$mime_type" "$desktop_id" "${registered_id:-<none>}" >&2
    exit 1
  fi
done < <(awk '
  /^\[Default Applications\]$/ { in_defaults = 1; next }
  /^\[/ { in_defaults = 0 }
  in_defaults && /=/ { print }
' "$MIME_APPS_SOURCE")

PORTAL_SOURCE="$FLOWORK_OS_ROOT/system/xdg-desktop-portal"
PORTAL_SERVICE_SOURCE="$FLOWORK_OS_ROOT/system/dbus-1/services/org.freedesktop.impl.portal.desktop.flowork.service"
if [ ! -r "$PORTAL_SOURCE/flowork.portal" ] \
  || [ ! -r "$PORTAL_SOURCE/flowork-portals.conf" ] \
  || [ ! -r "$PORTAL_SERVICE_SOURCE" ]; then
  printf '[Flowork] Slint file chooser portal configuration is incomplete.\n' >&2
  exit 1
fi
install -D -m 0644 "$PORTAL_SOURCE/flowork.portal" \
  "$HOME/.local/share/xdg-desktop-portal/portals/flowork.portal"
install -D -m 0644 "$PORTAL_SOURCE/flowork-portals.conf" \
  "$HOME/.config/xdg-desktop-portal/flowork-portals.conf"
install -D -m 0644 "$PORTAL_SERVICE_SOURCE" \
  "$HOME/.local/share/dbus-1/services/org.freedesktop.impl.portal.desktop.flowork.service"
if command -v systemctl >/dev/null 2>&1 \
  && systemctl --user is-active --quiet xdg-desktop-portal.service; then
  if ! systemctl --user restart xdg-desktop-portal.service; then
    printf '[Flowork] Failed to reload xdg-desktop-portal with the Flowork FileChooser backend.\n' >&2
    exit 1
  fi
fi

# Enforce clean Start Menu: suppress duplicate and legacy system entries
for hidden_entry in \
    "nemo.desktop" \
    "com.microsoft.VSCode.desktop" \
    "plank.desktop" \
    "picom.desktop" \
    "xfce4-file-manager.desktop"
do
  cat << 'EOF_HIDE_APP' > "$HOME/.local/share/applications/${hidden_entry}"
[Desktop Entry]
Type=Application
Name=Hidden System Component
NoDisplay=true
Hidden=true
EOF_HIDE_APP
done

# 16. Start Flowork UI & Session Services (Direct + systemd resilient)
if [ -f "$FLOWORK_OS_ROOT/tools/memory_crystallizer/run.py" ] && [ ! -s "$FLOWORK_OS_ROOT/history/episodic_memory.db" ]; then
  (python3 "$FLOWORK_OS_ROOT/tools/memory_crystallizer/run.py" --sync-brain >/dev/null 2>&1 || true) &
fi
if command -v systemctl >/dev/null 2>&1; then
  systemctl --user daemon-reload 2>/dev/null || true
  systemctl --user start xfce4-notifyd.service 2>/dev/null || true
  systemctl --user start flowork-voice-daemon.service 2>/dev/null || true
  if [ "${XDG_SESSION_TYPE:-}" = "wayland" ]; then
    printf '[Flowork] Skipping the legacy X11 compositor helper in this Wayland session.\n'
  else
    systemctl --user start flowork-compositor.service 2>/dev/null || true
  fi
  systemctl --user start flowork-neural-bus.service 2>/dev/null || true
  systemctl --user start mrflow-router.service 2>/dev/null || true
  systemctl --user start flowork-active-triggers.service 2>/dev/null || true
  systemctl --user start flowork-sentinel.service 2>/dev/null || true
  systemctl --user start flowork-android-subsystem.service 2>/dev/null || true
fi

# Universal Laptop Touchpad Hardware Activation
if [ -f "/opt/floworkos/hardware/xorg/40-touchpad.conf" ] && [ ! -e "/etc/X11/xorg.conf.d/40-touchpad.conf" ]; then
  mkdir -p /etc/X11/xorg.conf.d 2>/dev/null || true
  cp /opt/floworkos/hardware/xorg/40-touchpad.conf /etc/X11/xorg.conf.d/40-touchpad.conf 2>/dev/null || true
fi
if command -v xfconf-query >/dev/null 2>&1; then
  xfconf-query -c pointers -p /Default/Properties/libinput_Tapping_Enabled -n -t int -s 1 2>/dev/null || true
  xfconf-query -c pointers -p /Default/Properties/libinput_Natural_Scrolling_Enabled -n -t int -s 1 2>/dev/null || true
fi

# Remove stale Whisker-menu binding left by older Flowork sessions.
if command -v xfconf-query >/dev/null 2>&1; then
  xfconf-query -c xfce4-keyboard-shortcuts -p /commands/custom/'<Alt>F1' -r 2>/dev/null || true

  # Audio & Brightness Keyboard Shortcuts
  xfconf-query -c xfce4-keyboard-shortcuts -p /commands/custom/XF86AudioRaiseVolume -n -t string -s "pactl set-sink-volume @DEFAULT_SINK@ +5%" 2>/dev/null || true
  xfconf-query -c xfce4-keyboard-shortcuts -p /commands/custom/XF86AudioLowerVolume -n -t string -s "pactl set-sink-volume @DEFAULT_SINK@ -5%" 2>/dev/null || true
  xfconf-query -c xfce4-keyboard-shortcuts -p /commands/custom/XF86AudioMute -n -t string -s "pactl set-sink-mute @DEFAULT_SINK@ toggle" 2>/dev/null || true
  xfconf-query -c xfce4-keyboard-shortcuts -p /commands/custom/XF86AudioMicMute -n -t string -s "pactl set-source-mute @DEFAULT_SOURCE@ toggle" 2>/dev/null || true
  xfconf-query -c xfce4-keyboard-shortcuts -p /commands/custom/XF86MonBrightnessUp -n -t string -s "/usr/local/bin/flowork-brightness up" 2>/dev/null || true
  xfconf-query -c xfce4-keyboard-shortcuts -p /commands/custom/XF86MonBrightnessDown -n -t string -s "/usr/local/bin/flowork-brightness down" 2>/dev/null || true
fi

# Connector Clean Vault Enforcement (Prevent user token leakage on Live ISO)
if [ -d "/run/live" ] || [ "$USER" = "flowork" ] || [ "$USER" = "live" ]; then
  if [ -f "$FLOWORK_OS_ROOT/connector/data/vault.clean.json" ]; then
    cp -f "$FLOWORK_OS_ROOT/connector/data/vault.clean.json" "$FLOWORK_OS_ROOT/connector/data/vault.json" 2>/dev/null || true
    chmod 600 "$FLOWORK_OS_ROOT/connector/data/vault.json" 2>/dev/null || true
  fi
fi

if command -v xfsettingsd >/dev/null 2>&1 && ! pgrep -f "xfsettingsd" >/dev/null 2>&1; then
  nohup xfsettingsd --daemon --disable-wm-check </dev/null >/dev/null 2>&1 & disown
fi


# Standby Android Micro-VM Subsystem Daemon (Always-On Instant APK Launches)
if [ -x "$FLOWORK_OS_ROOT/bin/flowork-apk" ] && ! pgrep -f "flowork-apk daemon" >/dev/null 2>&1 && ! pgrep -f "qemu-system-.*FlowOS_Desktop" >/dev/null 2>&1; then
  (nohup "$FLOWORK_OS_ROOT/bin/flowork-apk" daemon </dev/null >/dev/null 2>&1 &) &
fi

# Dock lifecycle is exclusively managed via systemd flowork-dock.service


# Conversational Voice Daemon
if [ -f "$FLOWORK_OS_ROOT/engine/personaplex/voice_daemon.py" ] && ! pgrep -f "voice_daemon.py" >/dev/null 2>&1; then
  python3 -u "$FLOWORK_OS_ROOT/engine/personaplex/voice_daemon.py" >/dev/null 2>&1 &
fi

# 19. Start Adaptive Display Compositor (HW Picom vs Software Lightweight XFWM4)
if [ "${FLOWORK_SW_COMPOSITOR:-0}" -eq 0 ]; then
  if command -v picom >/dev/null 2>&1 && ! pgrep -x "picom" >/dev/null 2>&1; then
    picom --config "$FLOWORK_OS_ROOT/theme/picom-quantum.conf" -b 2>/dev/null || \
    picom --backend xrender --config "$FLOWORK_OS_ROOT/theme/picom-quantum.conf" -b 2>/dev/null || true
  fi
fi

# 20. F-Cleaner Sentinel: Autonomous Low-Priority Background Hygiene Sweep (Auto-Trigger)
if [ -x "$FLOWORK_OS_ROOT/bin/f-cleaner" ]; then
  (nice -n 19 "$FLOWORK_OS_ROOT/bin/f-cleaner" --clean-login >/dev/null 2>&1 &) &
fi

# 21. First-Boot Welcome Notification & Rolling Status (Auto-Trigger)
if [ ! -f "$HOME/.config/flowork/.firstboot_done" ] && [ ! -d "/run/live" ]; then
  mkdir -p "$HOME/.config/flowork"
  touch "$HOME/.config/flowork/.firstboot_done"
  (sleep 5 && notify-send -u normal -a "Flowork OS" "👑 Welcome to Flowork OS!" "Sovereign desktop online." 2>/dev/null || true) &
fi

# 21b. Sovereign User Identity Gate (Full Name & Birth Date)
if [ -x "$FLOWORK_OS_ROOT/bin/flowork-user-profile" ]; then
  (sleep 2 && "$FLOWORK_OS_ROOT/bin/flowork-user-profile" --check-autostart >/dev/null 2>&1) &
fi

# 22. Launch Sovereign Window Manager with Crash-Resistant Loop (Never Logout)
echo "[Flowork Session] Launching X11 fallback window manager on $TARGET_DISPLAY..."
while true; do
  xfwm4 --compositor=off "$@" || true
  sleep 1
done
