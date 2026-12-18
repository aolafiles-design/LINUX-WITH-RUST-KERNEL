#!/usr/bin/env bash
# =============================================================================
# 🚀 Flowork Sovereign Linux OS — Integrated Desktop Session Runner
# Architecture: Slint shell with transitional Xfwm4 window management
# Ultra-Lightweight, Modern & Blazingly Fast (<50MB RAM Footprint)
# Co-authored-by: Flowork OS <agent@floworkos.com>
# =============================================================================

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

# The Slint shell replaces the legacy Xfce panel.
if ! install -D -m 0644 "$FLOWORK_OS_ROOT/session/flowork-panel.desktop" \
  "$HOME/.config/autostart/flowork-panel.desktop"; then
  printf '[Flowork] Failed to disable the legacy Xfce panel autostart.\n' >&2
  exit 1
fi

# Enforce Pure Optical Crystal Glass 32-bit RGBA visuals across GTK3 applications
if [ -f "/usr/lib/x86_64-linux-gnu/libflowork-glass.so" ]; then
  export LD_PRELOAD="/usr/lib/x86_64-linux-gnu/libflowork-glass.so${LD_PRELOAD:+:$LD_PRELOAD}"
fi

# Propagate environment to systemd user session so all services inherit PATH & display vars
systemctl --user import-environment PATH DISPLAY XDG_CURRENT_DESKTOP FLOWORK_OS_ROOT LD_PRELOAD 2>/dev/null || true

# Load Mr. Flow Sovereign Engine Configuration
if [ -f "$FLOWORK_OS_ROOT/system/mrflow.env" ]; then
  # shellcheck disable=SC1090
  source "$FLOWORK_OS_ROOT/system/mrflow.env"
fi

TARGET_DISPLAY="${DISPLAY:-:0}"
echo "=========================================================="
echo "⚡ FLOWORK SOVEREIGN LINUX DESKTOP INITIALIZING"
echo "🖥️  Target Display: $TARGET_DISPLAY"
echo "🔒 Architecture:   Flowork Sovereign Standalone Shell"
echo "=========================================================="

# Register Flowork application icons for system pixmaps and user theme cache
if [ -d "$FLOWORK_OS_ROOT/icons" ]; then
  mkdir -p "$HOME/.local/share/icons/hicolor/48x48/apps"
  cp -u "$FLOWORK_OS_ROOT"/icons/*.png "$HOME/.local/share/icons/hicolor/48x48/apps/" 2>/dev/null || true
  gtk-update-icon-cache -f "$HOME/.local/share/icons/hicolor" 2>/dev/null || true
  if [ -w "/usr/share/pixmaps" ]; then
    cp -u "$FLOWORK_OS_ROOT"/icons/*.png /usr/share/pixmaps/ 2>/dev/null || true
  fi
fi

# 2. Use the system Adwaita theme for remaining GTK applications; Flowork
#    icon assets remain a separate icon theme.
mkdir -p "$HOME/.config/gtk-3.0" "$HOME/.config/xsettingsd"
cat << 'EOF_GTK3' > "$HOME/.config/gtk-3.0/settings.ini"
[Settings]
gtk-theme-name=Adwaita-dark
gtk-icon-theme-name=Flowork-Quantum-Glass
gtk-cursor-theme-name=Adwaita
gtk-font-name=Inter 10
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
EOF_GTK3

cat << 'EOF_GTK2' > "$HOME/.gtkrc-2.0"
gtk-theme-name="Adwaita-dark"
gtk-icon-theme-name="Flowork-Quantum-Glass"
gtk-font-name="Inter 10"
gtk-cursor-theme-name="Adwaita"
EOF_GTK2

cat << 'EOF_XSETTINGS' > "$HOME/.config/xsettingsd/xsettingsd.conf"
Net/ThemeName "Adwaita-dark"
Net/IconThemeName "Flowork-Quantum-Glass"
Gtk/CursorThemeName "Adwaita"
Gtk/FontName "Inter 10"
Net/EnableEventSounds 0
Net/EnableInputFeedbackSounds 0
Xft/Antialias 1
Xft/Hinting 1
Xft/HintStyle "hintslight"
Xft/RGBA "rgb"
Gtk/DecorationLayout ":minimize,maximize,close"
EOF_XSETTINGS

# Remove the obsolete Flowork GTK theme overrides so GTK uses its installed
# Adwaita theme without old CSS leaking through.
rm -f "$HOME/.config/gtk-3.0/gtk.css" "$HOME/.config/gtk-4.0/gtk.css"

# 3. Configure the retained X11 fallback window manager with its stock theme.
FLOWORK_SW_COMPOSITOR=0
if [ -x "$FLOWORK_OS_ROOT/bin/flowork-compositor" ] && "$FLOWORK_OS_ROOT/bin/flowork-compositor" --is-software >/dev/null 2>&1; then
  FLOWORK_SW_COMPOSITOR=1
fi

if command -v xfconf-query >/dev/null 2>&1; then
  xfconf-query -c xsettings -p /Net/ThemeName -s 'Adwaita-dark' --create -t string 2>/dev/null || true
  xfconf-query -c xsettings -p /Net/IconThemeName -s 'Flowork-Quantum-Glass' --create -t string 2>/dev/null || true
  xfconf-query -c xsettings -p /Gtk/CursorThemeName -s 'Adwaita' --create -t string 2>/dev/null || true
  xfconf-query -c xfwm4 -p /general/theme -s 'Default' --create -t string 2>/dev/null || true
  xfconf-query -c xfwm4 -p /general/button_layout -s '|HMC' --create -t string 2>/dev/null || true
  xfconf-query -c xfwm4 -p /general/use_compositing -s false --create -t bool 2>/dev/null || true
fi

# Keep profile manager command aliases available to desktop actions.
mkdir -p "$HOME/.local/bin"
if [ ! -e "$HOME/.local/bin/mugshot" ]; then
  ln -sf /opt/floworkos/bin/flowork-profile "$HOME/.local/bin/mugshot" 2>/dev/null || true
fi
if [ ! -e "$HOME/.local/bin/flowork-profile" ]; then
  ln -sf /opt/floworkos/bin/flowork-profile "$HOME/.local/bin/flowork-profile" 2>/dev/null || true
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
mkdir -p "$HOME/.config/gtk-3.0" "$HOME/Desktop" "$HOME/Documents" "$HOME/Downloads" "$HOME/Music" "$HOME/Pictures" "$HOME/Pictures/Screenshots" "$HOME/Videos"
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

gsettings set org.nemo.desktop home-icon-visible false 2>/dev/null || true
gsettings set org.nemo.desktop trash-icon-visible false 2>/dev/null || true
gsettings set org.nemo.window-state sidebar-bookmark-breakpoint 20 2>/dev/null || true
gsettings set org.nemo.window-state start-with-menu-bar false 2>/dev/null || true

# Enforce Flowork OS themes across Cinnamon & GNOME environments
gsettings set org.cinnamon.desktop.interface gtk-theme 'Adwaita-dark' 2>/dev/null || true
gsettings set org.cinnamon.desktop.interface icon-theme 'Flowork-Quantum-Glass' 2>/dev/null || true
gsettings set org.cinnamon.desktop.interface cursor-theme 'Adwaita' 2>/dev/null || true
gsettings set org.cinnamon.theme name 'Adwaita-dark' 2>/dev/null || true
gsettings set org.gnome.desktop.interface gtk-theme 'Adwaita-dark' 2>/dev/null || true
gsettings set org.gnome.desktop.interface icon-theme 'Flowork-Quantum-Glass' 2>/dev/null || true
gsettings set org.gnome.desktop.interface cursor-theme 'Adwaita' 2>/dev/null || true
gsettings set org.gnome.desktop.interface color-scheme 'prefer-dark' 2>/dev/null || true

# Ensure custom GTK 3.0 CSS is initialized


# Clean standard and sovereign bookmarks (Dynamic $HOME + Apps + 11 Canonical Pillars)
mkdir -p "$HOME/.config/gtk-3.0"
mkdir -p "$HOME"/{Documents,Downloads,Music,Pictures,Videos} 2>/dev/null || true
mkdir -p /opt/floworkos/{.fl_brain,history,history/chats,apps,screenshots,tools,agents,mcp,policies,skills,connector,system/triger,system/system_promp/promps} 2>/dev/null || true
chmod 777 /opt/floworkos/.fl_brain /opt/floworkos/history /opt/floworkos/history/chats 2>/dev/null || true
if [ -x "$FLOWORK_OS_ROOT/bin/flowork-sync-bookmarks" ]; then
  "$FLOWORK_OS_ROOT/bin/flowork-sync-bookmarks" 2>/dev/null || true
else
  cat << EOF > "$HOME/.config/gtk-3.0/bookmarks"
file://${HOME}/Documents Documents
file://${HOME}/Downloads Downloads
file://${HOME}/Music Music
file://${HOME}/Pictures Pictures
file://${HOME}/Videos Videos
file:///opt/floworkos 👑 /opt/floworkos
file:///opt/floworkos/apps 🚀 Apps
file:///opt/floworkos/screenshots 📸 Screenshots
file:///opt/floworkos/system/system_promp/promps ⚡ Prompts
file:///opt/floworkos/tools 🛠️ Tools
file:///opt/floworkos/agents 🤖 Subagents
file:///opt/floworkos/mcp 🔌 MCP Servers
file:///opt/floworkos/policies ⚖️ Policies
file:///opt/floworkos/skills 💡 Skills
file:///opt/floworkos/system/triger 🎯 Active Triggers
file:///opt/floworkos/system/system_promp 📜 Rules & Triggers
file:///opt/floworkos/history/chats 💬 Chat History
file:///opt/floworkos/connector ⚡ Connector Gateway
EOF
fi


# 9. Use a solid desktop background and disable image backdrops.
if command -v xfconf-query >/dev/null 2>&1; then
  for property in \
    /backdrop/screen0/monitor0/color-style \
    /backdrop/screen0/monitor0/workspace0/color-style; do
    xfconf-query -c xfce4-desktop -p "$property" --create -t int -s 0 2>/dev/null || true
  done
  for property in \
    /backdrop/screen0/monitor0/color1 \
    /backdrop/screen0/monitor0/workspace0/color1; do
    xfconf-query -c xfce4-desktop -p "$property" --create -t string -s "#000000" 2>/dev/null || true
  done
  for property in \
    /backdrop/screen0/monitor0/image-style \
    /backdrop/screen0/monitor0/workspace0/image-style; do
    xfconf-query -c xfce4-desktop -p "$property" --create -t int -s 0 2>/dev/null || true
  done
  for property in \
    /backdrop/screen0/monitor0/last-image \
    /backdrop/screen0/monitor0/workspace0/last-image; do
    xfconf-query -c xfce4-desktop -p "$property" -r 2>/dev/null || true
  done
fi
if command -v xprop >/dev/null 2>&1; then
  xprop -root -remove _XROOTPMAP_ID 2>/dev/null || true
  xprop -root -remove ESETROOT_PMAP_ID 2>/dev/null || true
fi
xsetroot -solid "#000000" 2>/dev/null || true

# 10. Start XSettings Daemon (Ultra-Lightweight Theme Engine)
if command -v xsettingsd >/dev/null 2>&1 && ! pgrep -f "xsettingsd" >/dev/null 2>&1; then
  xsettingsd &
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

# 14. Ensure Downflow Automation API is enabled for agent MCP integration
if [ -x "$FLOWORK_OS_ROOT/apps/downflow/misterdownloadmanager-cli" ]; then
  "$FLOWORK_OS_ROOT/apps/downflow/misterdownloadmanager-cli" api on >/dev/null 2>&1 &
fi

# 15. Ensure Live Mount Compatibility for Calamares Installer
if [ -d "/run/live/medium" ] && [ ! -e "/cdrom" ]; then
  sudo ln -s /run/live/medium /cdrom 2>/dev/null || true
fi

# 16. Sync Desktop Applications & Enforce Sovereign Anti-Duplicate Menu Shield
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

# Enforce clean Start Menu: suppress duplicate and legacy system entries
for hidden_entry in \
    "com.microsoft.VSCode.desktop" \
    "plank.desktop" \
    "picom.desktop" \
    "xfce4-file-manager.desktop" \
    "cinnamon.desktop" \
    "cinnamon2d.desktop" \
    "cinnamon-wayland.desktop" \
    "cinnamon-menu-editor.desktop" \
    "cinnamon-killer-daemon.desktop"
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
  systemctl --user start flowork-compositor.service 2>/dev/null || true
  systemctl --user start flowork-menu-autoclose.service 2>/dev/null || true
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

# Nemo Desktop & Disk Visibility (Show C:, D:, E:, USB, Network Shares on Desktop)
if command -v gsettings >/dev/null 2>&1; then
  gsettings set org.nemo.desktop volumes-visible true 2>/dev/null || true
  gsettings set org.nemo.desktop computer-icon-visible true 2>/dev/null || true
  gsettings set org.nemo.desktop show-desktop-icons true 2>/dev/null || true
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

# Default Sovereign Media Player for Video Formats
if command -v xdg-mime >/dev/null 2>&1; then
  xdg-mime default flowork-player.desktop video/mp4 video/x-matroska video/webm video/quicktime image/gif 2>/dev/null || true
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
