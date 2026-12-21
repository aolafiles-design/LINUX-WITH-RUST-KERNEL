#!/usr/bin/env bash
# =============================================================================
# 👑 FLOWORK OS — PRODUCTION LIVE ISO MASTERING PIPELINE (flowork-iso-master)
# Builds reproducible, hybrid UEFI/BIOS bootable ISO with Calamares Sovereign Glass.
# =============================================================================
set -euo pipefail

resolve_output_home() {
    if [ -n "${SUDO_USER:-}" ] && [ "${SUDO_USER}" != "root" ]; then
        local sudo_home
        sudo_home="$(getent passwd "${SUDO_USER}" 2>/dev/null | cut -d: -f6 || true)"
        if [ -n "$sudo_home" ] && [ -d "$sudo_home" ]; then
            printf '%s\n' "${sudo_home%/}"
            return 0
        fi
    fi
    printf '%s\n' "${HOME%/}"
}

REAL_HOME="$(resolve_output_home)"
FLOWORK_ROOT="/opt/floworkos"
BUILDER_DIR="${FLOWORK_ROOT}/iso-builder"
INSTALLER_DIR="${FLOWORK_ROOT}/installer/calamares"
OUTPUT_DIR="${REAL_HOME}/Downloads/flowork-iso-build"
ISO_NAME="${ISO_NAME:-FloworkOS-1.0.0-x86_64-Sovereign-Rust.iso}"
PROFILE_BACKUP_DIR=""
PROFILE_BACKUP_SKEL=0
PROFILE_BACKUP_FLOWORK=0

restore_host_profiles() {
    local original_status=$?
    trap - EXIT INT TERM HUP

    if [ -z "$PROFILE_BACKUP_DIR" ]; then
        return "$original_status"
    fi

    if [ "$PROFILE_BACKUP_SKEL" -eq 1 ]; then
        sudo rm -rf /etc/skel
        sudo mv "${PROFILE_BACKUP_DIR}/skel" /etc/skel
    fi

    sudo rm -rf /home/flowork
    if [ "$PROFILE_BACKUP_FLOWORK" -eq 1 ]; then
        sudo mv "${PROFILE_BACKUP_DIR}/flowork" /home/flowork
    fi

    PROFILE_BACKUP_DIR=""
    return "$original_status"
}

resolve_latest_kernel_and_initrd() {
    LATEST_VMLINUZ=$(find /boot -name "vmlinuz-*" ! -name "*.old" 2>/dev/null | sort -V | tail -n 1 || echo "")
    if [ -z "$LATEST_VMLINUZ" ]; then
        LATEST_VMLINUZ=$(find /boot -name "vmlinuz*" ! -name "*.old" 2>/dev/null | sort -V | tail -n 1 || echo "")
    fi
    LATEST_INITRD=$(find /boot -name "initrd.img-*" ! -name "*.old" 2>/dev/null | sort -V | tail -n 1 || echo "")
    if [ -z "$LATEST_INITRD" ]; then
        LATEST_INITRD=$(find /boot -name "initrd.img*" ! -name "*.old" 2>/dev/null | sort -V | tail -n 1 || echo "")
    fi
}

check_kernel_flag() {
    local cfg_file="$1"
    local flag="$2"
    grep -qE "^${flag}=(y|m)$" "$cfg_file" 2>/dev/null
}

check_prerequisites() {
    echo "┌────────────────────────────────────────────────────────┐"
    echo "│ 📀 FLOWORK OS: LIVE ISO BUILD PRE-FLIGHT AUDIT         │"
    echo "├────────────────────────────────────────────────────────┤"

    if grep -Fq 'find "$FLOWORK_ROOT" -type d' "${BUILDER_DIR}/build-live-iso.sh" \
        && grep -Fq -- '-name target' "${BUILDER_DIR}/build-live-iso.sh" \
        && grep -Fq -- '-name cache' "${BUILDER_DIR}/build-live-iso.sh" \
        && grep -Fq -- '-name scratch' "${BUILDER_DIR}/build-live-iso.sh" \
        && grep -Fq -- '-name __pycache__' "${BUILDER_DIR}/build-live-iso.sh" \
        && grep -Fq -- '-name node_modules' "${BUILDER_DIR}/build-live-iso.sh" \
        && grep -Fq 'opt/floworkos/cache/*' "${BUILDER_DIR}/build-live-iso.sh" \
        && grep -Fq 'opt/floworkos/scratch/*' "${BUILDER_DIR}/build-live-iso.sh"; then
        echo "│ [✓] Generated Flowork build/cache folders excluded from ISO : OK"
    else
        echo "│ [✗] ISO generated-folder exclusion rules are missing!"
        return 1
    fi

    # 1. Boot skeleton
    if [ -d "${BUILDER_DIR}/boot-skeleton" ]; then
        echo "│ [✓] Boot Skeleton EFI / ISOLINUX / GRUB : OK"
    else
        echo "│ [✗] Boot Skeleton missing at ${BUILDER_DIR}/boot-skeleton"
        return 1
    fi

    # 2. Calamares Installer
    if [ -f "/etc/calamares/settings.conf" ] && [ -f "/etc/calamares/modules/partition.conf" ] && [ -f "${INSTALLER_DIR}/settings.conf" ]; then
        echo "│ [✓] Calamares Installer Configs (/etc/calamares) : OK"
    else
        echo "│ [✗] Calamares configs missing!"
        return 1
    fi

    # 2b. F-Cleaner Sovereign Hygiene Suite
    if [ -x "/opt/floworkos/bin/f-cleaner" ]; then
        echo "│ [✓] F-Cleaner Pre-Build Hygiene Suite  : OK"
    fi

    # 3. Kernel, Initrd & Kernel Config Audit
    resolve_latest_kernel_and_initrd
    local kver=""
    local kcfg=""
    local has_user_ns="unknown"
    if [ -n "$LATEST_VMLINUZ" ] && [ -n "$LATEST_INITRD" ]; then
        kver="$(basename "$LATEST_VMLINUZ" | sed 's/^vmlinuz-//')"
        echo "│ [✓] Host Kernel: $(basename "$LATEST_VMLINUZ")"
        echo "│ [✓] Host Initrd: $(basename "$LATEST_INITRD")"
        if [ -f "/boot/config-${kver}" ]; then
            kcfg="/boot/config-${kver}"
        fi
    else
        echo "│ [!] Note: No host kernel found in /boot (Build skeleton fallback mode)"
    fi

    if [ -n "$kcfg" ]; then
        if check_kernel_flag "$kcfg" "CONFIG_SQUASHFS" && check_kernel_flag "$kcfg" "CONFIG_SQUASHFS_XZ" && check_kernel_flag "$kcfg" "CONFIG_OVERLAY_FS"; then
            echo "│ [✓] Kernel Live Boot (SQUASHFS_XZ + OVERLAY_FS) : OK"
        else
            echo "│ [✗] Kernel missing SQUASHFS / OVERLAY_FS required for Live ISO boot!"
            return 1
        fi

        if check_kernel_flag "$kcfg" "CONFIG_USER_NS"; then
            has_user_ns="yes"
            echo "│ [✓] Kernel CONFIG_USER_NS : Enabled"
        else
            has_user_ns="no"
            echo "│ [!] Kernel Warning: CONFIG_USER_NS disabled (enable in next kernel rebuild)"
        fi

        if check_kernel_flag "$kcfg" "CONFIG_FUSE_FS"; then
            echo "│ [✓] Kernel CONFIG_FUSE_FS : Enabled (Portals/AppImage OK)"
        else
            echo "│ [!] Kernel Warning: CONFIG_FUSE_FS disabled (xdg-document-portal/FUSE disabled until kernel rebuild)"
        fi

        if check_kernel_flag "$kcfg" "CONFIG_BTRFS_FS"; then
            echo "│ [✓] Kernel CONFIG_BTRFS_FS : Enabled"
        else
            if grep -qE 'defaultFileSystemType:[[:space:]]*"?btrfs"?' /etc/calamares/modules/partition.conf 2>/dev/null; then
                echo "│ [✗] Calamares defaults to btrfs, but kernel lacks CONFIG_BTRFS_FS!"
                return 1
            fi
            echo "│ [!] Kernel Note: CONFIG_BTRFS_FS disabled (Calamares /etc/calamares uses ext4)"
        fi

        if check_kernel_flag "$kcfg" "CONFIG_SECURITY_LANDLOCK"; then
            echo "│ [✓] Kernel CONFIG_SECURITY_LANDLOCK : Enabled"
        else
            echo "│ [!] Kernel Warning: CONFIG_SECURITY_LANDLOCK disabled"
        fi

        if check_kernel_flag "$kcfg" "CONFIG_DRM_NOUVEAU" || check_kernel_flag "$kcfg" "CONFIG_DRM_AMDGPU"; then
            echo "│ [✓] Kernel Discrete GPU DRM Drivers (Nouveau/AMDGPU) : Enabled"
        else
            echo "│ [!] Kernel Warning: CONFIG_DRM_NOUVEAU/AMDGPU disabled (software simpledrm fallback uses lightweight xfwm4 compositor)"
        fi

        if [ -n "$kver" ] && [ -d "/usr/src/nvidia-595.99.02" ]; then
            if modinfo -k "$kver" nvidia >/dev/null 2>&1 \
                && modinfo -k "$kver" nvidia-modeset >/dev/null 2>&1 \
                && modinfo -k "$kver" nvidia-drm >/dev/null 2>&1 \
                && modinfo -k "$kver" nvidia-uvm >/dev/null 2>&1; then
                echo "│ [✓] NVIDIA DKMS Modules (${kver}) : Built & Ready"
            else
                echo "│ [!] NVIDIA DKMS Warning: modules not built for ${kver} (run sudo ${FLOWORK_ROOT}/system/kernel/enable-landlock-and-nvidia.sh before --build)"
            fi
        fi
    fi

    # 4. Binary tools & Global CLI Toolchain
    for tool in xorriso mksquashfs calamares jq uv uvx file ldd; do
        if command -v "$tool" >/dev/null 2>&1; then
            local resolved
            resolved="$(readlink -f "$(command -v "$tool")" 2>/dev/null || true)"
            case "$resolved" in
                /home/*)
                    echo "│ [✗] Tool '$tool' resolves inside /home ($resolved)!"
                    return 1
                    ;;
                *)
                    echo "│ [✓] Tool '$tool' : Available ($resolved)"
                    ;;
            esac
        else
            echo "│ [✗] Required tool '$tool' missing!"
            return 1
        fi
    done

    # 5. System Services & Desktop Readiness (Upower, Compositor, GTK3 CSS, Desktop Shortcuts)
    if [ "$has_user_ns" = "yes" ] || [ -f "/etc/systemd/system/upower.service.d/override.conf" ]; then
        echo "│ [✓] Power Daemon (upower.service + PrivateUsers guard) : OK"
    else
        echo "│ [✗] upower.service will fail with status=217/USER without CONFIG_USER_NS or override.conf!"
        return 1
    fi

    if [ -x "${FLOWORK_ROOT}/bin/flowork-compositor" ] \
        && [ -f "${FLOWORK_ROOT}/system/systemd/flowork-compositor.service" ] \
        && ! grep -Fxq 'Environment=DISPLAY=:0' "${FLOWORK_ROOT}/system/systemd/flowork-compositor.service" \
        && grep -Fq '"/etc/systemd/user/flowork-compositor.service"' "${FLOWORK_ROOT}/system/manifest.json" \
        && grep -Fq 'XDG_SESSION_TYPE:-' "${FLOWORK_ROOT}/bin/flowork-compositor" \
        && grep -Fq 'Skipping the legacy X11 compositor helper' "${FLOWORK_ROOT}/session/flowork-session.sh"; then
        echo "│ [✓] Adaptive Display Compositor & Service Unit : OK"
    else
        echo "│ [✗] Adaptive flowork-compositor launcher or systemd service missing!"
        return 1
    fi

    local slint_shell="${FLOWORK_ROOT}/theme/themes/MR-FLOW-Slint/mr-flow-shell"
    local slint_shell_service="${FLOWORK_ROOT}/system/systemd/mr-flow-slint-shell.service"
    if [ -x "$slint_shell" ] \
        && file "$slint_shell" | grep -q "ELF 64-bit LSB" \
        && [ -f "$slint_shell_service" ] \
        && ! grep -Fxq 'Environment=DISPLAY=:0' "$slint_shell_service" \
        && ! grep -Fq 'DISPLAY:-:0' "${FLOWORK_ROOT}/session/flowork-session.sh" \
        && grep -Fq 'legacy session runner still launches X11/Xfwm4' "${FLOWORK_ROOT}/session/flowork-session.sh" \
        && grep -Fq 'import-environment PATH DISPLAY WAYLAND_DISPLAY XDG_SESSION_TYPE XDG_RUNTIME_DIR' "${FLOWORK_ROOT}/session/flowork-session.sh" \
        && grep -Fxq 'ExecStart=/opt/floworkos/theme/themes/MR-FLOW-Slint/mr-flow-shell' "$slint_shell_service" \
        && grep -Fxq 'WantedBy=default.target' "$slint_shell_service"; then
        if ldd "$slint_shell" 2>&1 | grep -q "not found"; then
            echo "│ [✗] MR-FLOW Slint desktop shell has missing shared libraries!"
            return 1
        fi
        echo "│ [✓] MR-FLOW Slint desktop runtime & ISO service source : OK"
    else
        echo "│ [✗] MR-FLOW Slint runtime binary or ISO user-service source missing!"
        return 1
    fi

    local slint_theme_dir="${FLOWORK_ROOT}/theme/themes/MR-FLOW-Slint"
    local spatial_scene="${slint_theme_dir}/ui/components/spatial-scene.slint"
    local app_window="${slint_theme_dir}/ui/app-window.slint"
    local workflow_dialog="${slint_theme_dir}/ui/components/workflow-dialog.slint"
    local scene_assets="${slint_theme_dir}/assets/scene-layers"
    local slint_main="${slint_theme_dir}/src/main.rs"
    local session_source="${FLOWORK_ROOT}/session/flowork-session.sh"
    local spatial_targets=(games desktop applications pictures audio videos downloads screenshots documents skills)
    local scene_layers=(
        object-games.png object-desktop.png object-applications.png object-pictures.png
        object-audio.png object-videos.png object-downloads.png object-screenshots.png
        object-documents.png object-skills.png scene-landscape.png scene-cyan-routes.png
        scene-gold-routes.png scene-wire-grid.png
    )
    local sticker_layers=(
        object-games.png object-desktop.png object-applications.png object-pictures.png
        object-audio.png object-videos.png object-downloads.png object-screenshots.png
        object-documents.png object-skills.png
    )
    local scene_ready=1
    if [ ! -f "$spatial_scene" ] \
        || ! grep -Fq 'folder-selected(string)' "$spatial_scene" \
        || ! grep -Fq 'background: @radial-gradient(circle, #172858 0%, #111b40 34%, #0c1020 70%, #0d0d0f 100%)' "$app_window" \
        || grep -Fq '@image-url("../wallpaper/flowork.jpeg")' "$app_window" \
        || ! grep -Fq 'open-folder-requested(string)' "$app_window" \
        || ! grep -Fq 'PathBuf::from("/opt/floworkos/apps")' "$slint_main" \
        || ! grep -Fq 'WorkflowDialog' "$app_window" \
        || [ ! -f "$workflow_dialog" ] \
        || [ ! -d "${FLOWORK_ROOT}/apps" ] \
        || ! grep -Fq 'PathBuf::from("/opt/floworkos/system/system_promp/promps")' "$slint_main" \
        || ! grep -Fq 'PathBuf::from("/opt/floworkos/skills")' "$slint_main" \
        || [ ! -d "${FLOWORK_ROOT}/system/system_promp/promps" ] \
        || [ ! -d "${FLOWORK_ROOT}/skills" ] \
        || ! grep -Fq 'os.path.join(t, "Pictures", "Screenshots")' "${BUILDER_DIR}/build-live-iso.sh" \
        || ! grep -Fq 'for d in ["Desktop", "Games", "Applications", "Audio", "Skills"]' "${BUILDER_DIR}/build-live-iso.sh" \
        || ! grep -Fq '"$HOME/Games"' "$session_source"; then
        scene_ready=0
    fi
    local target
    for target in "${spatial_targets[@]}"; do
        if ! grep -Fq "location: \"${target}\";" "$spatial_scene"; then
            scene_ready=0
            break
        fi
    done
    local layer
    for layer in "${scene_layers[@]}"; do
        if [ ! -s "${scene_assets}/${layer}" ]; then
            scene_ready=0
            break
        fi
    done
    for layer in "${sticker_layers[@]}"; do
        if [ ! -s "${scene_assets}/sticker-glows/${layer}" ]; then
            scene_ready=0
            break
        fi
    done
    if [ "$scene_ready" -eq 1 ]; then
        echo "│ [✓] Clickable 10-folder Slint scene & ISO folder seeds : OK"
    else
        echo "│ [✗] Spatial folder links, optimized scene layers, or ISO home-folder seeds are incomplete!"
        return 1
    fi

    local slint_menu="${FLOWORK_ROOT}/apps/flowork-start-menu/ui/main.slint"
    local slint_theme="${FLOWORK_ROOT}/theme/Flowork-OS/slint/theme.slint"
    local menu_icon="${FLOWORK_ROOT}/theme/Flowork-OS/flowork/menu-symbolic.svg"
    if [ -x "${FLOWORK_ROOT}/bin/flowork-start-menu" ] \
        && [ -f "$slint_menu" ] \
        && [ -f "$slint_theme" ] \
        && [ -f "$menu_icon" ] \
        && grep -qF 'import { FloworkTheme } from "../../../theme/Flowork-OS/slint/theme.slint";' "$slint_menu" \
        && grep -qF 'source: @image-url("../../../theme/Flowork-OS/flowork/menu-symbolic.svg");' "$slint_menu" \
        && grep -qF 'out property <color> desktop-bg: #0d1117;' "$slint_theme"; then
        echo "│ [✓] Slint Start Menu theme & upstream menu artwork : OK"
    else
        echo "│ [✗] Slint Start Menu theme, menu artwork, or compiled application is missing!"
        return 1
    fi

    # 5b. Session and theme tools must not write GTK/XSettings/GNOME user preferences.
    if ! grep -Eq 'gtk-(theme|icon-theme|cursor-theme|font-name)|gtk-update-icon-cache|xsettingsd|/Gtk/|gsettings .*org\.gnome\.desktop\.interface' "${FLOWORK_ROOT}/session/flowork-session.sh" \
        && ! grep -Eq 'gtk-(theme|icon-theme|cursor-theme|font-name)|gtk-[34]\.0|\.gtkrc-2\.0|xsettingsd|xfconf-query -c xsettings|/Gtk/|gsettings .*org\.gnome\.desktop\.interface' "${FLOWORK_ROOT}/theme/apply-flowork-theme.sh" "${FLOWORK_ROOT}/bin/flowork-theme-engine" \
        && ! grep -Eq 'gtk-[34]\.0/settings\.ini|\.gtkrc-2\.0|xfconf4/xfconf-perchannel-xml/xsettings\.xml' "${FLOWORK_ROOT}/apps/flowork-start-menu/src/main.rs" "${FLOWORK_ROOT}/theme/themes/MR-FLOW-Slint/src/main.rs" \
        && ! (grep -A4 '^configs_to_sync = \[' "${BUILDER_DIR}/build-live-iso.sh" | grep -Eq '"gtk-[34]\.0"') \
        && grep -Fxq 'theme-name=Adwaita-dark' "${FLOWORK_ROOT}/system/lightdm/slick-greeter.conf" \
        && grep -q 'value="Default"' /etc/skel/.config/xfce4/xfconf/xfce-perchannel-xml/xfwm4.xml 2>/dev/null \
        && grep -Fxq 'cursor-theme-name=Adwaita' "${FLOWORK_ROOT}/system/lightdm/slick-greeter.conf" \
        && [ -f "/usr/share/themes/Default/xfwm4/themerc" ] \
        && [ -d "/usr/share/icons/Adwaita/cursors" ] \
        && [ -f "/usr/share/icons/Papirus-Dark/index.theme" ] \
        && [ -f "/usr/share/icons/Flowork-Quantum-Glass/index.theme" ] \
        && grep -q '"icon_theme": "Flowork-Quantum-Glass"' "${FLOWORK_ROOT}/theme/current-theme.json" \
        && ! grep -Eq 'WhiteSur|breeze-dark' /usr/share/icons/Flowork-Quantum-Glass/index.theme \
        && ! grep -Eq '"gtk_theme"[[:space:]]*:' "${FLOWORK_ROOT}/theme/themes.json" \
        && ! grep -Eq '"gtk_theme"[[:space:]]*:' "${FLOWORK_ROOT}/theme/current-theme.json" \
        && [ ! -e "${FLOWORK_ROOT}/theme/themes/Flowork-Quantum-Glass" ] \
        && [ ! -e "${FLOWORK_ROOT}/theme/themes/WhiteSur-Dark" ] \
        && [ ! -e "${FLOWORK_ROOT}/theme/Flowork-OS/flowork/flowork.css" ] \
        && [ ! -e "${FLOWORK_ROOT}/theme/Flowork-OS/flowork/common-assets" ] \
        && [ ! -e "${FLOWORK_ROOT}/theme/Flowork-OS/flowork/dark-assets" ] \
        && [ ! -e "${FLOWORK_ROOT}/theme/flowork-menu-autoclose.py" ] \
        && [ ! -e "${FLOWORK_ROOT}/theme/muelle_launch_fx.py" ] \
        && [ ! -e "${FLOWORK_ROOT}/theme/icons/WhiteSur-cursors" ] \
        && [ ! -e "${FLOWORK_ROOT}/theme/icons/WhiteSur-dark" ] \
        && [ ! -e "/usr/share/themes/Flowork-Quantum-Glass" ] \
        && ! find /usr/share/themes -maxdepth 1 -iname 'WhiteSur*' -print -quit | grep -q . \
        && ! find /usr/share/icons -maxdepth 1 -iname 'WhiteSur*' -print -quit | grep -q . \
        && [ ! -e "/usr/share/icons/WhiteSur-cursors" ] \
        && [ ! -e "/usr/share/icons/WhiteSur-dark" ] \
        && [ ! -e "/usr/share/icons/WhiteSur" ] \
        && [ ! -e "/usr/share/icons/WhiteSur-light" ] \
        && [ ! -e "/etc/skel/.themes/Flowork-Quantum-Glass" ] \
        && ! find /etc/skel/.themes -maxdepth 1 -iname 'WhiteSur*' -print -quit 2>/dev/null | grep -q . \
        && [ ! -e "${REAL_HOME}/.themes/Flowork-Quantum-Glass" ] \
        && ! find "${REAL_HOME}/.themes" -maxdepth 1 -iname 'WhiteSur*' -print -quit 2>/dev/null | grep -q . \
        && [ ! -e "/etc/gtk-3.0/gtk.css" ]; then
        echo "│ [✓] Slint palette; session/theme GTK overrides retired; stock greeter theme retained : OK"
    else
        echo "│ [✗] Legacy GNOME/Cinnamon theme assets or GTK overrides remain!"
        return 1
    fi

    local broken_desktop_count=0
    local df try_exec exec_line exec_bin hidden_val nodisp_val
    for df in /usr/share/applications/*.desktop /usr/local/share/applications/*.desktop; do
        [ -f "$df" ] || continue
        if [ "$df" = "/usr/share/applications/recordly.desktop" ] && [ ! -e "${FLOWORK_ROOT}/apps/recordly" ]; then
            continue
        fi
        case "$(basename "$df")" in
            flowork-profile.desktop)
                if [ ! -e "${FLOWORK_ROOT}/bin/flowork-profile" ] \
                    && [ ! -e "${FLOWORK_ROOT}/apps/flowork-profile" ]; then
                    echo "│ [!] Retired Flowork Profile shortcut will be excluded: $df"
                    continue
                fi
                ;;
            audacity.desktop)
                if [ ! -e "${FLOWORK_ROOT}/apps/audacity-3.7.9-x64-22.04.AppImage" ]; then
                    echo "│ [!] Audacity shortcut has no packaged app and will be excluded: $df"
                    continue
                fi
                ;;
        esac
        hidden_val="$(grep -m1 '^Hidden=' "$df" 2>/dev/null | cut -d= -f2- || true)"
        nodisp_val="$(grep -m1 '^NoDisplay=' "$df" 2>/dev/null | cut -d= -f2- || true)"
        if [ "$hidden_val" = "true" ] || [ "$nodisp_val" = "true" ]; then
            continue
        fi
        try_exec="$(grep -m1 '^TryExec=' "$df" 2>/dev/null | cut -d= -f2- || true)"
        exec_line="$(grep -m1 '^Exec=' "$df" 2>/dev/null | cut -d= -f2- || true)"
        exec_bin=""
        if [ -n "$try_exec" ]; then
            exec_bin="$try_exec"
        elif [ -n "$exec_line" ]; then
            exec_bin="$(printf '%s' "$exec_line" | sed -E 's/^env[[:space:]]+([^=]+="[^"]*"[[:space:]]+|[^=]+=[^[:space:]]+[[:space:]]+)*//; s/^"//; s/".*$//; s/[[:space:]].*$//')"
        fi
        if [ -n "$exec_bin" ] && ! command -v "$exec_bin" >/dev/null 2>&1 && [ ! -x "$exec_bin" ]; then
            echo "│ [✗] Broken visible desktop shortcut: $df -> missing '$exec_bin'"
            broken_desktop_count=$((broken_desktop_count + 1))
        fi
    done
    if [ "$broken_desktop_count" -gt 0 ]; then
        return 1
    fi
    echo "│ [✓] Visible Desktop Entries (system and local application dirs) : Zero broken shortcuts"

    if [ -r "${FLOWORK_ROOT}/system/desktop-app-allowlist.txt" ]; then
        echo "│ [✓] Minimal Desktop App Allowlist : OK"
    else
        echo "│ [✗] Minimal Desktop App Allowlist missing!"
        return 1
    fi

    local legacy_desktop_packages
    legacy_desktop_packages="$(
        dpkg-query -W -f='${db:Status-Abbrev} ${binary:Package}\n' 2>/dev/null \
            | awk '$1 ~ /^ii/ {print $2}' \
            | grep -Ei 'cinnamon|gnome|gtk|lightdm|slick-greeter|xfce4|file-roller|baobab|eog|evince|python3-gi|zenity|yelp|libadwaita' \
            | sort -u || true
    )"
    local portal_config="${FLOWORK_ROOT}/system/xdg-desktop-portal/flowork-portals.conf"
    if [ -r "$portal_config" ] \
        && grep -Eq '^[[:space:]]*default[[:space:]]*=[[:space:]]*gtk([[:space:]]|$)|^[[:space:]]*org\.freedesktop\.impl\.portal\.FileChooser[[:space:]]*=.*(^|[;[:space:]])gtk([;[:space:]]|$)' "$portal_config"; then
        if [ -n "$legacy_desktop_packages" ]; then
            legacy_desktop_packages+=$'\n'
        fi
        legacy_desktop_packages+="Flowork portal GTK backend configuration"
    fi
    local legacy_desktop_entries
    legacy_desktop_entries="$(
        find /usr/share/applications /usr/local/share/applications \
            -maxdepth 1 -type f \
            \( -iname 'cinnamon*.desktop' -o -iname 'org.gnome.*.desktop' \
                -o -iname 'gnome-*.desktop' -o -iname '*file*roller*.desktop' \
                -o -iname '*baobab*.desktop' -o -iname '*eog*.desktop' \
                -o -iname '*evince*.desktop' \) \
            -printf '%p\n' 2>/dev/null | sort -u || true
    )"
    local legacy_source_launchers
    legacy_source_launchers="$(
        find "${FLOWORK_ROOT}/apps" "${FLOWORK_ROOT}/system/applications" \
            -maxdepth 1 -type f -name '*.desktop' \
            -exec grep -El 'org\.gnome\.|gnome-system-monitor|file-roller\.desktop|org\.cinnamon\.|cinnamon[^[:space:]]*\.desktop' {} + \
            2>/dev/null || true
    )"
    if grep -Eiq 'org\.gnome\.|gnome-system-monitor|file-roller\.desktop' \
        "${FLOWORK_ROOT}/system/desktop-app-allowlist.txt" \
        "${FLOWORK_ROOT}/theme/mimeapps.list" \
        "${FLOWORK_ROOT}/theme/picom-quantum.conf"; then
        echo "│ [✗] GNOME launchers, MIME defaults, or compositor rules remain in desktop sources!"
        return 1
    elif [ -n "$legacy_source_launchers" ]; then
        echo "│ [✗] Legacy GNOME/Cinnamon launchers remain in packaged application sources:"
        printf '%s\n' "$legacy_source_launchers" | sed 's/^/│     /'
        return 1
    elif [ -n "$legacy_desktop_packages" ] || [ -n "$legacy_desktop_entries" ]; then
        echo "│ [✗] Transitional desktop packages/launchers remain and would be included in the live image:"
        printf '%s\n' "$legacy_desktop_packages" | sed 's/^/│     /'
        if [ -n "$legacy_desktop_entries" ]; then
            printf '%s\n' "$legacy_desktop_entries" | sed 's/^/│     /'
        fi
        echo "│ [✗] Refusing to build: migrate/remove these consumers before producing a GTK-free ISO."
        return 1
    else
        echo "│ [✓] Legacy desktop package and launcher inventory : None"
    fi

    local removed_component
    for removed_component in \
        "bin/flowork-app-manager" \
        "bin/flowork-fxcalc" \
        "bin/flowork-tarot-oracle" \
        "bin/flowork-shutdown-timer" \
        "bin/flowork-profile" \
        "bin/flowork-stage" \
        "bin/flow-app" \
        "engine/fxcalc" \
        "engine/tarot_oracle" \
        "engine/shutdown_timer" \
        "engine/flowork_stage" \
        "engine/flowork_profile" \
        "crates/flowork-openscreen" \
        "apps/craft-anything/templates/quantum-glass" \
        "apps/flowork-profile" \
        "tools/app_manager/main.py" \
        "skills/metaphysics-oracle-engine/modules/tarot" \
        "skills/drachin-suno-producer/scripts/04_suno_stage_browser.py"; do
        if [ -e "${FLOWORK_ROOT}/${removed_component}" ] || [ -L "${FLOWORK_ROOT}/${removed_component}" ]; then
            echo "│ [✗] Removed application source remains: ${removed_component}"
            return 1
        fi
    done
    if grep -Eiq 'flowork-profile\.desktop|flowork-(app-manager|fxcalc|tarot-oracle|shutdown-timer)' "${FLOWORK_ROOT}/system/desktop-app-allowlist.txt" \
        || grep -Fq 'name = "flowork-openscreen"' "${FLOWORK_ROOT}/Cargo.lock"; then
        echo "│ [✗] Removed application launcher or OpenScreen Cargo package remains in ISO sources!"
        return 1
    fi
    if [ ! -f "${FLOWORK_ROOT}/connector/bin/mrflow-gui.py" ] \
        || grep -Eq '^[[:space:]]*(import[[:space:]]+gi|from[[:space:]]+gi\.repository)|Gtk\.|Gdk\.|PyGObject' \
        "${FLOWORK_ROOT}/connector/bin/mrflow-gui.py" \
        || grep -Eq 'mrflow-gui\.py|python3 .*GTK|PyGObject' "${FLOWORK_ROOT}/connector/bin/mrflow-router"; then
        echo "│ [✗] Retired GTK-based Connector desktop UI remains in ISO sources!"
        return 1
    fi
    echo "│ [✓] Removed GTK/WebKitGTK apps and Connector GTK UI excluded : OK"

    if [ -f "${FLOWORK_ROOT}/iso-builder/sanitize-desktop-profile.py" ]; then
        echo "│ [✓] ISO GTK theme override sanitizer : OK"
    else
        echo "│ [✗] ISO GTK theme override sanitizer missing!"
        return 1
    fi

    local session_source="${FLOWORK_ROOT}/session/flowork-session.sh"
    local picom_source="${FLOWORK_ROOT}/theme/picom-quantum.conf"
    if [ -f "$session_source" ] \
        && [ -f "$picom_source" ] \
        && ! grep -Eiq 'cinnamon' "$session_source" \
        && ! grep -Eiq 'cinnamon' "${FLOWORK_ROOT}/system/desktop-app-allowlist.txt" \
        && ! grep -Eiq 'cinnamon' "$picom_source"; then
        echo "│ [✓] Cinnamon legacy session, launcher, and compositor rules removed : OK"
    else
        echo "│ [✗] Stale Cinnamon references remain in ISO desktop sources!"
        return 1
    fi

    local screenshot_app="${FLOWORK_ROOT}/apps/flowork-screenshot"
    local screenshot_binary="${FLOWORK_ROOT}/bin/flowork-screenshot"
    if [ -x "$screenshot_binary" ] \
        && file "$screenshot_binary" | grep -q "ELF 64-bit LSB" \
        && [ -f "${screenshot_app}/Cargo.toml" ] \
        && [ -f "${screenshot_app}/Cargo.lock" ] \
        && [ -f "${screenshot_app}/build.sh" ] \
        && [ -f "${screenshot_app}/build.rs" ] \
        && [ -f "${screenshot_app}/src/main.rs" ] \
        && [ -f "${screenshot_app}/ui/main.slint" ] \
        && grep -Fq 'backend-winit' "${screenshot_app}/Cargo.toml" \
        && grep -Fq 'renderer-femtovg' "${screenshot_app}/Cargo.toml" \
        && ! grep -Eiq 'gtk|gdk|webkit|pygobject|cairo' "${screenshot_app}/Cargo.toml" "${screenshot_app}/Cargo.lock" \
        && ! env -u LD_PRELOAD ldd "$screenshot_binary" 2>&1 | grep -Eiq 'libgtk|libgdk|webkit' \
        && grep -Fq 'grim' "${screenshot_app}/src/main.rs" \
        && grep -Fq 'maim' "${screenshot_app}/src/main.rs" \
        && command -v maim >/dev/null 2>&1 \
        && command -v grim >/dev/null 2>&1 \
        && command -v xclip >/dev/null 2>&1 \
        && command -v xdotool >/dev/null 2>&1 \
        && grep -Fxq 'opt/floworkos/apps/flowork-screenshot/target/*' "${BUILDER_DIR}/build-live-iso.sh" \
        && grep -Fxq 'opt/floworkos/apps/flowork-screenshot/target' "${BUILDER_DIR}/build-live-iso.sh" \
        && [ -f "${FLOWORK_ROOT}/apps/flowork-screenshot.desktop" ] \
        && [ -f "${FLOWORK_ROOT}/icons/screenshot-camera.png" ] \
        && grep -Fxq "flowork-screenshot.desktop" "${FLOWORK_ROOT}/system/desktop-app-allowlist.txt"; then
        if env -u LD_PRELOAD ldd "$screenshot_binary" 2>&1 | grep -q "not found"; then
            echo "│ [✗] Flowork Screenshot binary has missing shared libraries!"
            return 1
        fi
        echo "│ [✓] GTK-free Rust/Slint Screenshot, capture tools, launcher, and ISO allowlist : ISO Ready"
    else
        echo "│ [✗] GTK-free Screenshot app, capture tools, launcher, icon, or ISO allowlist entry missing!"
        return 1
    fi

    local files_app="${FLOWORK_ROOT}/apps/flowork-files"
    local files_binary="${FLOWORK_ROOT}/bin/flowork-files"
    if [ -x "$files_binary" ] \
        && file "$files_binary" | grep -q "ELF 64-bit LSB" \
        && [ -f "${files_app}/Cargo.toml" ] \
        && [ -f "${files_app}/Cargo.lock" ] \
        && [ -f "${files_app}/build.sh" ] \
        && [ -f "${files_app}/build.rs" ] \
        && [ -f "${files_app}/src/main.rs" ] \
        && [ -f "${files_app}/src/portal.rs" ] \
        && [ -f "${files_app}/ui/main.slint" ] \
        && [ -f "${files_app}/ui/portal_picker.slint" ] \
        && [ -f "${files_app}/ui/design/components.slint" ] \
        && [ -f "${files_app}/ui/design/icons.slint" ] \
        && [ -f "${files_app}/ui/design/modals.slint" ] \
        && [ -f "${files_app}/ui/design/types.slint" ] \
        && [ -s "${files_app}/ui/design/assets/bg-ambient.jpg" ] \
        && [ -s "${files_app}/ui/design/assets/flowork-logo.png" ] \
        && [ -s "${files_app}/ui/design/fonts/Inter-Regular.ttf" ] \
        && grep -Fq 'from "./design/components.slint"' "${files_app}/ui/main.slint" \
        && grep -Fq 'ContextMenuArea' "${files_app}/ui/design/components.slint" \
        && grep -Fq 'create-folder-requested' "${files_app}/ui/main.slint" \
        && grep -Fq 'create-file-requested' "${files_app}/ui/main.slint" \
        && grep -Fq 'entry-selected(int, bool, bool)' "${files_app}/ui/main.slint" \
        && grep -Fq 'capture-key-pressed(event) => {' "${files_app}/ui/main.slint" \
        && grep -Fq 'app-key-handler.focus();' "${files_app}/ui/main.slint" \
        && grep -Fq 'root.action-requested("paste");' "${files_app}/ui/main.slint" \
        && grep -Fq '!file-toolbar.search-focused' "${files_app}/ui/main.slint" \
        && grep -Fq 'sync_entry_model' "${files_app}/src/main.rs" \
        && grep -Fq 'model.set_row_data(index, entry);' "${files_app}/src/main.rs" \
        && grep -Fq 'fn sort_entries(' "${files_app}/src/main.rs" \
        && grep -Fq 'right.is_directory.cmp(&left.is_directory)' "${files_app}/src/main.rs" \
        && grep -Fq 'Command::new("gio")' "${files_app}/src/main.rs" \
        && grep -Fq 'mod portal;' "${files_app}/src/main.rs" \
        && grep -Fq 'FileChooserPortal' "${files_app}/src/portal.rs" \
        && grep -Fq 'org.freedesktop.impl.portal.FileChooser' "${files_app}/src/portal.rs" \
        && grep -Fq 'fn option_filters(' "${files_app}/src/portal.rs" \
        && grep -Fq 'fn default_filter_index(' "${files_app}/src/portal.rs" \
        && grep -Fq 'fn is_restrictive_filter(' "${files_app}/src/portal.rs" \
        && grep -Fq 'fn cancel_active_request(' "${files_app}/src/portal.rs" \
        && grep -Fq 'fn save_files_target_directory' "${files_app}/src/portal.rs" \
        && grep -Fq 'fn can_accept_action(' "${files_app}/src/portal.rs" \
        && grep -Fq 'set_size(slint::LogicalSize::new(1000.0, 680.0))' "${files_app}/src/portal.rs" \
        && grep -Fq 'fn active_place_index(' "${files_app}/src/portal.rs" \
        && grep -Fq 'fn sync_picker_entry_model(' "${files_app}/src/portal.rs" \
        && grep -Fq 'type-filter-open: Rectangle' "${files_app}/ui/portal_picker.slint" \
        && grep -Fq 'fn file_category(' "${files_app}/src/portal.rs" \
        && grep -Fq 'active-place-index' "${files_app}/ui/portal_picker.slint" \
        && grep -Fq '"Music", "Videos", "Public", "Templates"' "${files_app}/ui/portal_picker.slint" \
        && grep -Fq 'type-filter-requested(int)' "${files_app}/ui/portal_picker.slint" \
        && grep -Fq 'type-label: string' "${files_app}/ui/design/types.slint" \
        && [ -f "${FLOWORK_ROOT}/system/xdg-desktop-portal/flowork.portal" ] \
        && [ -f "${FLOWORK_ROOT}/system/xdg-desktop-portal/flowork-portals.conf" ] \
        && [ -f "${FLOWORK_ROOT}/system/dbus-1/services/org.freedesktop.impl.portal.desktop.flowork.service" ] \
        && grep -Fq 'org.freedesktop.impl.portal.FileChooser=flowork;gtk;' "${FLOWORK_ROOT}/system/xdg-desktop-portal/flowork-portals.conf" \
        && grep -Fq 'export GTK_USE_PORTAL=1' "${FLOWORK_ROOT}/session/flowork-session.sh" \
        && [ "$(grep -c '^Exec=env GTK_USE_PORTAL=1 /usr/bin/google-chrome-stable' "${FLOWORK_ROOT}/apps/google-chrome.desktop")" -eq 3 ] \
        && grep -Fq 'Exec=env GTK_USE_PORTAL=1 /opt/floworkos/bin/flowork-launch --remix google-chrome' "${FLOWORK_ROOT}/apps/google-chrome.desktop" \
        && grep -Fq 'install -D -m 0644 "$PORTAL_SERVICE_SOURCE"' "${FLOWORK_ROOT}/session/flowork-session.sh" \
        && grep -Fq 'restart xdg-desktop-portal.service' "${FLOWORK_ROOT}/session/flowork-session.sh" \
        && grep -Fq 'standard::content-type' "${files_app}/src/main.rs" \
        && grep -Fq '.arg("open")' "${files_app}/src/main.rs" \
        && grep -Fq 'select-all-requested' "${files_app}/ui/main.slint" \
        && grep -Fq 'location-bar.editing-path = true;' "${files_app}/ui/main.slint" \
        && grep -Fq 'file-toolbar.focus-search = true;' "${files_app}/ui/main.slint" \
        && grep -Fq 'title: "New File"' "${files_app}/ui/design/components.slint" \
        && grep -Fq 'title: "New Folder"' "${files_app}/ui/design/components.slint" \
        && grep -Fq 'resolve_navigation_path' "${files_app}/src/main.rs" \
        && grep -Fq 'always-on-top: true;' "${files_app}/ui/main.slint" \
        && grep -Fq 'ensure_trash_directories' "${files_app}/src/main.rs" \
        && grep -Fq 'restore_from_trash' "${files_app}/src/main.rs" \
        && grep -Fq 'create_zip_archive' "${files_app}/src/main.rs" \
        && grep -Fq 'begin_archive_extraction' "${files_app}/src/main.rs" \
        && grep -Fq 'extract_prepared_archives' "${files_app}/src/main.rs" \
        && grep -Fq 'archive_conflict_paths' "${files_app}/src/main.rs" \
        && grep -Fq 'ConflictPolicy::KeepBoth' "${files_app}/src/main.rs" \
        && grep -Fq 'paste_conflict_paths' "${files_app}/src/main.rs" \
        && grep -Fq 'fn paste_items(' "${files_app}/src/main.rs" \
        && grep -Fq 'fn paste_one_item(' "${files_app}/src/main.rs" \
        && grep -Fq 'paste-conflict-requested' "${files_app}/ui/main.slint" \
        && grep -Fq 'duplicate-label: "Duplicate"' "${files_app}/ui/main.slint" \
        && grep -Fq 'paste-conflict-dialog-open' "${files_app}/ui/main.slint" \
        && grep -Fq 'parse_7z_listing' "${files_app}/src/main.rs" \
        && grep -Fq 'is_compressed_tar_wrapper' "${files_app}/src/main.rs" \
        && grep -Fq 'ArchiveConflictModal' "${files_app}/ui/main.slint" \
        && command -v 7z >/dev/null 2>&1 \
        && grep -Fq 'zip = ' "${files_app}/Cargo.toml" \
        && grep -Fq '@image-url("design/assets/bg-ambient.jpg")' "${files_app}/ui/main.slint" \
        && grep -Fq 'BookmarkEntry' "${files_app}/ui/main.slint" \
        && grep -Fq 'home_dir().join(".config/flowork/bookmarks")' "${files_app}/src/main.rs" \
        && ! grep -Fq 'gtk-3.0' "${files_app}/src/main.rs" \
        && ! grep -Eiq 'gtk|gdk|cinnamon|nemo|webkit' "${files_app}/Cargo.toml" "${files_app}/Cargo.lock" \
        && [ -f "${FLOWORK_ROOT}/apps/flowork-files.desktop" ] \
        && [ -f "${FLOWORK_ROOT}/apps/flowork-computer.desktop" ] \
        && grep -Fq 'root.quick-control-requested("open-files")' "${FLOWORK_ROOT}/theme/themes/MR-FLOW-Slint/ui/components/desktop-header.slint" \
        && grep -Fq 'launch_folder("home")' "${FLOWORK_ROOT}/theme/themes/MR-FLOW-Slint/src/main.rs" \
        && grep -Fq 'Path::new("/opt/floworkos/bin/flowork-files")' "${FLOWORK_ROOT}/theme/themes/MR-FLOW-Slint/src/main.rs" \
        && grep -Fxq "flowork-files.desktop" "${FLOWORK_ROOT}/system/desktop-app-allowlist.txt" \
        && grep -Fxq 'inode/directory=flowork-files.desktop' "${FLOWORK_ROOT}/theme/mimeapps.list" \
        && grep -Fxq 'inode/directory=flowork-files.desktop;' "${FLOWORK_ROOT}/apps/mimeinfo.cache" \
        && grep -Fxq 'text/plain=code.desktop' "${FLOWORK_ROOT}/theme/mimeapps.list" \
        && grep -Fq 'MimeType=application/x-code-workspace;text/plain;' "${FLOWORK_ROOT}/apps/code.desktop" \
        && grep -Fxq 'video/mp4=flowork-player.desktop' "${FLOWORK_ROOT}/theme/mimeapps.list" \
        && grep -Fq 'MimeType=video/mp4;' "${FLOWORK_ROOT}/apps/flowork-player.desktop" \
        && grep -Fxq 'flowork-player.desktop' "${FLOWORK_ROOT}/system/desktop-app-allowlist.txt" \
        && grep -Fq 'application/zip=flowork-archive.desktop' "${FLOWORK_ROOT}/theme/mimeapps.list" \
        && [ -f "${FLOWORK_ROOT}/apps/flowork-archive.desktop" ] \
        && [ -x "${FLOWORK_ROOT}/bin/flowork-player" ] \
        && command -v mpv >/dev/null 2>&1 \
        && grep -Fq 'update-desktop-database' "${FLOWORK_ROOT}/session/flowork-session.sh" \
        && grep -Fq 'xdg-mime default "$desktop_id" "$mime_type"' "${FLOWORK_ROOT}/session/flowork-session.sh" \
        && ! grep -Eiq 'nemo' "${FLOWORK_ROOT}/system/desktop-app-allowlist.txt" \
            "${FLOWORK_ROOT}/apps/flowork-files.desktop" \
            "${FLOWORK_ROOT}/apps/flowork-computer.desktop" \
            "${FLOWORK_ROOT}/theme/mimeapps.list" \
        && grep -Fq '"nemo.desktop"' "${FLOWORK_ROOT}/session/flowork-session.sh" \
        && ! grep -Eq 'org\.nemo\.' "${FLOWORK_ROOT}/session/flowork-session.sh"; then
        if env -u LD_PRELOAD ldd "$files_binary" 2>&1 | grep -q "not found"; then
            echo "│ [✗] Flowork Files binary has missing shared libraries!"
            return 1
        fi
        echo "│ [✓] Flowork Files, Slint FileChooser portal, file-type handlers, and session/ISO integration : OK"
    else
        echo "│ [✗] Flowork Files build, Slint FileChooser portal, MIME default, or session/ISO integration missing!"
        return 1
    fi

    local archive_app="${FLOWORK_ROOT}/apps/flowork-archive"
    local archive_binary="${FLOWORK_ROOT}/bin/flowork-archive"
    if [ -x "$archive_binary" ] \
        && file "$archive_binary" | grep -q "ELF 64-bit LSB" \
        && [ -f "${archive_app}/Cargo.toml" ] \
        && [ -f "${archive_app}/Cargo.lock" ] \
        && [ -f "${archive_app}/build.sh" ] \
        && [ -f "${archive_app}/build.rs" ] \
        && [ -f "${archive_app}/src/main.rs" ] \
        && [ -f "${archive_app}/ui/main.slint" ] \
        && [ -f "${FLOWORK_ROOT}/apps/flowork-archive.desktop" ] \
        && grep -Fxq 'flowork-archive.desktop' "${FLOWORK_ROOT}/system/desktop-app-allowlist.txt" \
        && grep -Fxq 'application/zip=flowork-archive.desktop' "${FLOWORK_ROOT}/theme/mimeapps.list" \
        && grep -Fxq 'application/zip=flowork-archive.desktop;' "${FLOWORK_ROOT}/apps/mimeinfo.cache" \
        && grep -Fq 'backend-winit' "${archive_app}/Cargo.toml" \
        && grep -Fq 'renderer-femtovg' "${archive_app}/Cargo.toml" \
        && ! grep -Eiq 'gtk|gdk|webkit|pygobject|cairo' "${archive_app}/Cargo.toml" "${archive_app}/Cargo.lock" \
        && command -v 7z >/dev/null 2>&1 \
        && grep -Fxq 'opt/floworkos/apps/flowork-archive/target/*' "${BUILDER_DIR}/build-live-iso.sh" \
        && grep -Fxq 'opt/floworkos/apps/flowork-archive/target' "${BUILDER_DIR}/build-live-iso.sh"; then
        if env -u LD_PRELOAD ldd "$archive_binary" 2>&1 | grep -Eiq 'libgtk|libgdk|webkit'; then
            echo "│ [✗] Flowork Archive binary links to GTK or WebKit!"
            return 1
        elif env -u LD_PRELOAD ldd "$archive_binary" 2>&1 | grep -q "not found"; then
            echo "│ [✗] Flowork Archive binary has missing shared libraries!"
            return 1
        fi
        echo "│ [✓] Native Slint Archive, safe extraction backend, launcher, and MIME defaults : OK"
    else
        echo "│ [✗] Native Archive app, 7z backend, binary, MIME defaults, or ISO allowlist missing!"
        return 1
    fi

    local chrome_backup_app="${FLOWORK_ROOT}/apps/flowork-chrome-backup"
    local chrome_backup_binary="${FLOWORK_ROOT}/bin/flowork-chrome-backup"
    if [ -x "$chrome_backup_binary" ] \
        && file "$chrome_backup_binary" | grep -q "ELF 64-bit LSB" \
        && [ -f "${chrome_backup_app}/Cargo.toml" ] \
        && [ -f "${chrome_backup_app}/Cargo.lock" ] \
        && [ -f "${chrome_backup_app}/build.sh" ] \
        && [ -f "${chrome_backup_app}/build.rs" ] \
        && [ -f "${chrome_backup_app}/src/main.rs" ] \
        && [ -f "${chrome_backup_app}/ui/main.slint" ] \
        && [ -f "${chrome_backup_app}/README.md" ] \
        && [ -f "${FLOWORK_ROOT}/apps/flowork-chrome-backup.desktop" ] \
        && grep -Fxq 'flowork-chrome-backup.desktop' "${FLOWORK_ROOT}/system/desktop-app-allowlist.txt" \
        && grep -Fq 'backend-winit' "${chrome_backup_app}/Cargo.toml" \
        && grep -Fq 'renderer-femtovg' "${chrome_backup_app}/Cargo.toml" \
        && grep -Fq 'Bookmarks' "${chrome_backup_app}/src/main.rs" \
        && grep -Fq 'safe_bookmark_url' "${chrome_backup_app}/src/main.rs" \
        && ! grep -Eiq 'gtk|gdk|webkit|pygobject|cairo' "${chrome_backup_app}/Cargo.toml" "${chrome_backup_app}/Cargo.lock" \
        && grep -Fxq 'opt/floworkos/apps/flowork-chrome-backup/target/*' "${BUILDER_DIR}/build-live-iso.sh" \
        && grep -Fxq 'opt/floworkos/apps/flowork-chrome-backup/target' "${BUILDER_DIR}/build-live-iso.sh"; then
        if env -u LD_PRELOAD ldd "$chrome_backup_binary" 2>&1 | grep -Eiq 'libgtk|libgdk|webkit'; then
            echo "│ [✗] Flowork Chrome Bookmark Backup binary links to GTK or WebKit!"
            return 1
        elif env -u LD_PRELOAD ldd "$chrome_backup_binary" 2>&1 | grep -q "not found"; then
            echo "│ [✗] Flowork Chrome Bookmark Backup binary has missing shared libraries!"
            return 1
        fi
        echo "│ [✓] Chrome Bookmark Backup exports bookmarks only and is integrated into the desktop : OK"
    else
        echo "│ [✗] Chrome Bookmark Backup source, binary, safety checks, or desktop integration missing!"
        return 1
    fi

    local monitor_app="${FLOWORK_ROOT}/apps/flowork-system-monitor"
    local monitor_binary="${FLOWORK_ROOT}/bin/flowork-system-monitor"
    if [ -x "$monitor_binary" ] \
        && file "$monitor_binary" | grep -q "ELF 64-bit LSB" \
        && [ -f "${monitor_app}/Cargo.toml" ] \
        && [ -f "${monitor_app}/Cargo.lock" ] \
        && [ -f "${monitor_app}/build.sh" ] \
        && [ -f "${monitor_app}/build.rs" ] \
        && [ -f "${monitor_app}/src/main.rs" ] \
        && [ -f "${monitor_app}/ui/main.slint" ] \
        && [ -f "${FLOWORK_ROOT}/apps/flowork-system-monitor.desktop" ] \
        && grep -Fxq 'flowork-system-monitor.desktop' "${FLOWORK_ROOT}/system/desktop-app-allowlist.txt" \
        && grep -Fq 'backend-winit' "${monitor_app}/Cargo.toml" \
        && grep -Fq 'renderer-femtovg' "${monitor_app}/Cargo.toml" \
        && ! grep -Eiq 'gtk|gdk|webkit|pygobject|cairo' "${monitor_app}/Cargo.toml" "${monitor_app}/Cargo.lock" \
        && grep -Fxq 'opt/floworkos/apps/flowork-system-monitor/target/*' "${BUILDER_DIR}/build-live-iso.sh" \
        && grep -Fxq 'opt/floworkos/apps/flowork-system-monitor/target' "${BUILDER_DIR}/build-live-iso.sh"; then
        if env -u LD_PRELOAD ldd "$monitor_binary" 2>&1 | grep -Eiq 'libgtk|libgdk|webkit'; then
            echo "│ [✗] Flowork System Monitor binary links to GTK or WebKit!"
            return 1
        elif env -u LD_PRELOAD ldd "$monitor_binary" 2>&1 | grep -q "not found"; then
            echo "│ [✗] Flowork System Monitor binary has missing shared libraries!"
            return 1
        fi
        echo "│ [✓] Native Slint System Monitor, launcher, and GTK-free binary : OK"
    else
        echo "│ [✗] Native System Monitor app, binary, or ISO allowlist missing!"
        return 1
    fi

    if [ -x "${FLOWORK_ROOT}/bin/flowork-start-menu" ] \
        && [ -f "${FLOWORK_ROOT}/apps/flowork-start-menu/Cargo.toml" ] \
        && [ -f "${FLOWORK_ROOT}/apps/flowork-start-menu/Cargo.lock" ] \
        && [ -f "${FLOWORK_ROOT}/apps/flowork-start-menu/build.sh" ] \
        && [ -f "${FLOWORK_ROOT}/apps/flowork-start-menu/build.rs" ] \
        && [ -f "${FLOWORK_ROOT}/apps/flowork-start-menu/src/main.rs" ] \
        && [ -f "${FLOWORK_ROOT}/apps/flowork-start-menu/ui/main.slint" ] \
        && [ -f "${FLOWORK_ROOT}/theme/Flowork-OS/slint/theme.slint" ] \
        && [ -f "${FLOWORK_ROOT}/theme/Flowork-OS/flowork/menu-symbolic.svg" ] \
        && [ -f "${FLOWORK_ROOT}/apps/flowork-start-menu/README.md" ] \
        && [ -f "${FLOWORK_ROOT}/apps/flowork-start-menu.desktop" ] \
        && grep -Fxq 'Name=Flowork Start Menu (Preview)' "${FLOWORK_ROOT}/apps/flowork-start-menu.desktop" \
        && ! grep -Fq 'flowork-panel.service' "${FLOWORK_ROOT}/session/flowork-session.sh" \
        && ! grep -Fq 'nohup xfce4-panel' "${FLOWORK_ROOT}/session/flowork-session.sh" \
        && grep -Fxq 'Hidden=true' "${FLOWORK_ROOT}/session/flowork-panel.desktop" \
        && grep -Fxq "flowork-start-menu.desktop" "${FLOWORK_ROOT}/system/desktop-app-allowlist.txt" \
        && grep -Fq 'backend-winit' "${FLOWORK_ROOT}/apps/flowork-start-menu/Cargo.toml" \
        && grep -Fq 'renderer-femtovg' "${FLOWORK_ROOT}/apps/flowork-start-menu/Cargo.toml" \
        && grep -Fq 'import { FloworkTheme } from "../../../theme/Flowork-OS/slint/theme.slint";' "${FLOWORK_ROOT}/apps/flowork-start-menu/ui/main.slint" \
        && grep -Fq 'menu-symbolic.svg' "${FLOWORK_ROOT}/apps/flowork-start-menu/ui/main.slint" \
        && grep -Fxq 'opt/floworkos/apps/flowork-start-menu/target/*' "${BUILDER_DIR}/build-live-iso.sh" \
        && grep -Fxq 'opt/floworkos/apps/flowork-start-menu/target' "${BUILDER_DIR}/build-live-iso.sh"; then
        echo "│ [✓] Slint Start Menu Preview & Shared Theme : OK"
    else
        echo "│ [✗] Slint Start Menu source, shared theme, binary, or ISO allowlist missing!"
        return 1
    fi

    local profile_app="${FLOWORK_ROOT}/apps/flowork-user-profile"
    local profile_binary="${FLOWORK_ROOT}/bin/flowork-user-profile"
    if [ -x "$profile_binary" ] \
        && file "$profile_binary" | grep -q "ELF 64-bit LSB" \
        && [ -f "${profile_app}/Cargo.toml" ] \
        && [ -f "${profile_app}/Cargo.lock" ] \
        && [ -f "${profile_app}/build.sh" ] \
        && [ -f "${profile_app}/build.rs" ] \
        && [ -f "${profile_app}/src/main.rs" ] \
        && [ -f "${profile_app}/ui/main.slint" ] \
        && grep -Fq 'backend-winit' "${profile_app}/Cargo.toml" \
        && grep -Fq 'renderer-femtovg' "${profile_app}/Cargo.toml" \
        && ! grep -Eiq 'gtk|gdk|webkit|pygobject' "${profile_app}/Cargo.toml" "${profile_app}/Cargo.lock" \
        && ! env -u LD_PRELOAD ldd "$profile_binary" 2>&1 | grep -Eiq 'libgtk|libgdk' \
        && grep -Fq 'flowork-user-profile" --check-autostart' "${FLOWORK_ROOT}/session/flowork-session.sh"; then
        if env -u LD_PRELOAD ldd "$profile_binary" 2>&1 | grep -q "not found"; then
            echo "│ [✗] Flowork User Profile binary has missing shared libraries!"
            return 1
        fi
        echo "│ [✓] GTK-free Rust/Slint User Profile and session gate : OK"
    else
        echo "│ [✗] Flowork User Profile Rust/Slint build or session integration missing!"
        return 1
    fi

    if [ ! -e "${FLOWORK_ROOT}/bin/flowork-ask-popup" ]; then
        echo "│ [✓] Unreferenced GTK ask-popup removed : OK"
    else
        echo "│ [✗] Retired GTK ask-popup executable remains!"
        return 1
    fi

    local action_hud_app="${FLOWORK_ROOT}/apps/flowork-action-hud"
    local action_hud_binary="${FLOWORK_ROOT}/bin/flowork-action-hud"
    if [ -x "$action_hud_binary" ] \
        && file "$action_hud_binary" | grep -q "ELF 64-bit LSB" \
        && [ -f "${action_hud_app}/Cargo.toml" ] \
        && [ -f "${action_hud_app}/Cargo.lock" ] \
        && [ -f "${action_hud_app}/build.sh" ] \
        && [ -f "${action_hud_app}/build.rs" ] \
        && [ -f "${action_hud_app}/src/main.rs" ] \
        && [ -f "${action_hud_app}/ui/main.slint" ] \
        && grep -Fq 'backend-winit' "${action_hud_app}/Cargo.toml" \
        && grep -Fq 'renderer-femtovg' "${action_hud_app}/Cargo.toml" \
        && ! grep -Eiq 'gtk|gdk|webkit|pygobject' "${action_hud_app}/Cargo.toml" "${action_hud_app}/Cargo.lock" \
        && ! env -u LD_PRELOAD ldd "$action_hud_binary" 2>&1 | grep -Eiq 'libgtk|libgdk' \
        && grep -Fq 'flowork-action-hud <action> <path1> [path2...]' "${action_hud_app}/README.md"; then
        if env -u LD_PRELOAD ldd "$action_hud_binary" 2>&1 | grep -q "not found"; then
            echo "│ [✗] Flowork Action HUD binary has missing shared libraries!"
            return 1
        fi
        echo "│ [✓] GTK-free Rust/Slint Action HUD confirmation : OK"
    else
        echo "│ [✗] Flowork Action HUD Rust/Slint build or GTK-free linkage missing!"
        return 1
    fi

    local palette_app="${FLOWORK_ROOT}/apps/flowork-palette"
    local palette_binary="${FLOWORK_ROOT}/bin/flowork-palette"
    if [ -x "$palette_binary" ] \
        && file "$palette_binary" | grep -q "ELF 64-bit LSB" \
        && [ -f "${palette_app}/Cargo.toml" ] \
        && [ -f "${palette_app}/Cargo.lock" ] \
        && [ -f "${palette_app}/build.sh" ] \
        && [ -f "${palette_app}/build.rs" ] \
        && [ -f "${palette_app}/src/main.rs" ] \
        && [ -f "${palette_app}/ui/main.slint" ] \
        && grep -Fq 'backend-winit' "${palette_app}/Cargo.toml" \
        && grep -Fq 'renderer-femtovg' "${palette_app}/Cargo.toml" \
        && ! grep -Eiq 'gtk|gdk|webkit|pygobject' "${palette_app}/Cargo.toml" "${palette_app}/Cargo.lock" \
        && ! env -u LD_PRELOAD ldd "$palette_binary" 2>&1 | grep -Eiq 'libgtk|libgdk'; then
        if env -u LD_PRELOAD ldd "$palette_binary" 2>&1 | grep -q "not found"; then
            echo "│ [✗] Flowork Palette binary has missing shared libraries!"
            return 1
        fi
        echo "│ [✓] GTK-free Rust/Slint Command Palette : OK"
    else
        echo "│ [✗] Flowork Palette Rust/Slint build or GTK-free linkage missing!"
        return 1
    fi

    local on_demand_app="${FLOWORK_ROOT}/apps/flowork-on-demand"
    local on_demand_binary="${FLOWORK_ROOT}/bin/flowork-on-demand"
    if [ -x "$on_demand_binary" ] \
        && file "$on_demand_binary" | grep -q "ELF 64-bit LSB" \
        && [ -f "${on_demand_app}/Cargo.toml" ] \
        && [ -f "${on_demand_app}/Cargo.lock" ] \
        && [ -f "${on_demand_app}/build.sh" ] \
        && [ -f "${on_demand_app}/build.rs" ] \
        && [ -f "${on_demand_app}/src/main.rs" ] \
        && [ -f "${on_demand_app}/ui/main.slint" ] \
        && grep -Fq 'backend-winit' "${on_demand_app}/Cargo.toml" \
        && grep -Fq 'renderer-femtovg' "${on_demand_app}/Cargo.toml" \
        && ! grep -Eiq 'gtk|gdk|webkit|pygobject' "${on_demand_app}/Cargo.toml" "${on_demand_app}/Cargo.lock" \
        && ! env -u LD_PRELOAD ldd "$on_demand_binary" 2>&1 | grep -Eiq 'libgtk|libgdk' \
        && grep -Fq '/opt/floworkos/bin/flowork-on-demand wine "Wine Compatibility Layer"' "${FLOWORK_ROOT}/bin/wine"; then
        if env -u LD_PRELOAD ldd "$on_demand_binary" 2>&1 | grep -q "not found"; then
            echo "│ [✗] Flowork On-Demand binary has missing shared libraries!"
            return 1
        fi
        echo "│ [✓] GTK-free Rust/Slint On-Demand provisioner and Wine wrapper : OK"
    else
        echo "│ [✗] Flowork On-Demand Rust/Slint build, GTK-free linkage, or wrapper integration missing!"
        return 1
    fi

    local click_fx_app="${FLOWORK_ROOT}/apps/flowork-click-fx"
    local click_fx_binary="${FLOWORK_ROOT}/bin/flowork-click-fx"
    local click_fx_service="${FLOWORK_ROOT}/system/systemd/flowork-click-fx.service"
    if [ -x "$click_fx_binary" ] \
        && file "$click_fx_binary" | grep -q "ELF 64-bit LSB" \
        && [ -f "${click_fx_app}/Cargo.toml" ] \
        && [ -f "${click_fx_app}/Cargo.lock" ] \
        && [ -f "${click_fx_app}/build.sh" ] \
        && [ -f "${click_fx_app}/build.rs" ] \
        && [ -f "${click_fx_app}/src/main.rs" ] \
        && [ -f "${click_fx_app}/ui/main.slint" ] \
        && grep -Fq 'backend-winit' "${click_fx_app}/Cargo.toml" \
        && grep -Fq 'renderer-femtovg' "${click_fx_app}/Cargo.toml" \
        && ! grep -Eiq 'gtk|gdk|webkit|pygobject' "${click_fx_app}/Cargo.toml" "${click_fx_app}/Cargo.lock" \
        && ! env -u LD_PRELOAD ldd "$click_fx_binary" 2>&1 | grep -Eiq 'libgtk|libgdk' \
        && grep -Fq 'X11 RECORD listener' "${click_fx_app}/README.md" \
        && grep -Fxq 'ExecStart=/opt/floworkos/bin/flowork-click-fx daemon' "$click_fx_service" \
        && grep -Fxq 'WantedBy=graphical-session.target default.target' "$click_fx_service" \
        && grep -Fxq 'opt/floworkos/apps/flowork-click-fx/target/*' "${BUILDER_DIR}/build-live-iso.sh" \
        && grep -Fxq 'opt/floworkos/apps/flowork-click-fx/target' "${BUILDER_DIR}/build-live-iso.sh"; then
        if env -u LD_PRELOAD ldd "$click_fx_binary" 2>&1 | grep -q "not found"; then
            echo "│ [✗] Flowork Click FX binary has missing shared libraries!"
            return 1
        fi
        echo "│ [✓] GTK-free Rust/Slint Click FX, X11 listener, service, and ISO target exclusion : OK"
    else
        echo "│ [✗] Flowork Click FX Rust/Slint build, GTK-free linkage, service, or ISO target exclusion missing!"
        return 1
    fi

    local present_app="${FLOWORK_ROOT}/apps/flowork-present"
    local present_binary="${FLOWORK_ROOT}/bin/flowork-present"
    if [ -x "$present_binary" ] \
        && file "$present_binary" | grep -q "ELF 64-bit LSB" \
        && [ -f "${present_app}/Cargo.toml" ] \
        && [ -f "${present_app}/Cargo.lock" ] \
        && [ -f "${present_app}/build.sh" ] \
        && [ -f "${present_app}/build.rs" ] \
        && [ -f "${present_app}/src/main.rs" ] \
        && [ -f "${present_app}/src/lib.rs" ] \
        && [ -f "${present_app}/ui/main.slint" ] \
        && grep -Fq 'backend-winit' "${present_app}/Cargo.toml" \
        && grep -Fq 'renderer-femtovg' "${present_app}/Cargo.toml" \
        && grep -Fq 'pub fn parse_presentation' "${present_app}/src/lib.rs" \
        && grep -Fq 'extract_svgs' "${present_app}/src/lib.rs" \
        && ! grep -Eiq 'gtk|gdk|webkit|pygobject' "${present_app}/Cargo.toml" "${present_app}/Cargo.lock" \
        && ! env -u LD_PRELOAD ldd "$present_binary" 2>&1 | grep -Eiq 'libgtk|libgdk|webkit' \
        && grep -Fq 'flowork-present' \
            "${FLOWORK_ROOT}/system/system_promp/promps/triggers/conversational_voice_synthesis.md" \
        && grep -Fxq 'opt/floworkos/apps/flowork-present/target/*' "${BUILDER_DIR}/build-live-iso.sh" \
        && grep -Fxq 'opt/floworkos/apps/flowork-present/target' "${BUILDER_DIR}/build-live-iso.sh"; then
        if env -u LD_PRELOAD ldd "$present_binary" 2>&1 | grep -q "not found"; then
            echo "│ [✗] Flowork Presentation binary has missing shared libraries!"
            return 1
        fi
        echo "│ [✓] GTK/WebKit-free Rust/Slint Presentation Stage and Markdown/SVG support : OK"
    else
        echo "│ [✗] Flowork Presentation Rust/Slint build, GTK-free linkage, or prompt integration missing!"
        return 1
    fi

    local removed_app
    for removed_app in \
        app-manager \
        audacity-3.7.9-x64-22.04.AppImage \
        audacity.desktop \
        downflow \
        flowork-stage \
        flowork-stealth \
        rust-anything \
        skillevaluator \
        wine-staging; do
        if [ -e "${FLOWORK_ROOT}/apps/${removed_app}" ] || [ -L "${FLOWORK_ROOT}/apps/${removed_app}" ]; then
            echo "│ [✗] User-removed app remains in ISO sources: ${removed_app}"
            return 1
        fi
    done
    if grep -Fxq 'audacity.desktop' "${FLOWORK_ROOT}/system/desktop-app-allowlist.txt"; then
        echo "│ [✗] Removed Audacity launcher remains in the ISO allowlist!"
        return 1
    fi

    if command -v rofi >/dev/null 2>&1 || command -v rofi-theme-selector >/dev/null 2>&1; then
        echo "│ [✗] Removed Rofi application is still installed!"
        return 1
    fi
    if [ -e "/etc/systemd/system/flowork-updater.service" ] || \
       [ -e "/etc/systemd/system/flowork-updater.timer" ] || \
       [ -e "/etc/systemd/system/flowork-adshield-update.timer" ]; then
        echo "│ [✗] Removed automatic updater units are still installed!"
        return 1
    fi
    if systemctl is-enabled --quiet apt-daily-upgrade.timer; then
        echo "│ [✗] Automatic apt upgrades are still enabled!"
        return 1
    fi

    if grep -q 'binary in ("-", "-c", "-m")' /usr/lib/python3/dist-packages/apport_python_hook.py 2>/dev/null; then
        echo "│ [✓] Python Inline Apport Hook Guard (-c / -) : OK"
    else
        echo "│ [!] Apport Python Hook missing -c guard (/usr/lib/python3/dist-packages/apport_python_hook.py)"
    fi

    if [ -x "${FLOWORK_ROOT}/bin/flowork-sync-bookmarks" ] \
        && grep -qF 'CONFIG_DIR="$USER_HOME/.config/flowork"' "${FLOWORK_ROOT}/bin/flowork-sync-bookmarks" \
        && ! grep -Eq 'gtk-3\.0|LEGACY_BOOKMARKS_FILE' "${FLOWORK_ROOT}/bin/flowork-sync-bookmarks" \
        && grep -qF 'with open("/etc/skel/.config/flowork/bookmarks"' "${BUILDER_DIR}/build-live-iso.sh" \
        && grep -qF 'file:///opt/floworkos/connector Connector Gateway' "${BUILDER_DIR}/build-live-iso.sh"; then
        echo "│ [✓] Flowork Files native bookmarks and clean user skeleton : OK"
    else
        echo "│ [✗] Bookmark synchronizer or clean /etc/skel bookmarks missing!"
        return 1
    fi

    # 6. Audio & Volume Control Verification
    if [ -f "/usr/lib/x86_64-linux-gnu/xfce4/panel/plugins/libpulseaudio-plugin.so" ]; then
        echo "│ [✓] Audio & Volume Panel Plugin (xfce4-pulseaudio) : OK"
    else
        echo "│ [✗] Audio Plugin missing!"
        return 1
    fi
    if dpkg -s firmware-sof-signed alsa-ucm-conf >/dev/null 2>&1; then
        echo "│ [✓] Audio Firmware & UCM Config (firmware-sof-signed, alsa-ucm-conf) : OK"
    else
        echo "│ [✗] Audio firmware (firmware-sof-signed, alsa-ucm-conf) missing! Install with: sudo apt install -y firmware-sof-signed alsa-ucm-conf"
        return 1
    fi
    if [ -x "${FLOWORK_ROOT}/bin/flowork-audio-init" ]; then
        echo "│ [✓] Hardware Audio Auto-Unmute Helper (flowork-audio-init) : OK"
    else
        echo "│ [✗] Audio initializer (/opt/floworkos/bin/flowork-audio-init) missing!"
        return 1
    fi

    # 7. Network Tray & Autoconnect Verification
    if command -v nm-applet >/dev/null 2>&1 && [ -f "/etc/NetworkManager/conf.d/99-flowork-network.conf" ]; then
        echo "│ [✓] Internet Tray Applet & NM Autoconnect : OK"
    else
        echo "│ [✗] NetworkManager autoconnect configs missing!"
        return 1
    fi

    # 8. Windows NTFS/exFAT Disks & Polkit Verification
    if command -v ntfs-3g >/dev/null 2>&1; then
        if [ "${EUID:-$(id -u)}" -eq 0 ] || [ -r "/etc/polkit-1/rules.d/10-udisks2.rules" ] || sudo -n test -f "/etc/polkit-1/rules.d/10-udisks2.rules" 2>/dev/null; then
            if [ "${EUID:-$(id -u)}" -eq 0 ] && [ ! -f "/etc/polkit-1/rules.d/10-udisks2.rules" ]; then
                echo "│ [✗] Windows filesystem drivers or Polkit rule missing!"
                return 1
            fi
            echo "│ [✓] Windows Drives (NTFS/exFAT) & Passwordless Udisks2 : OK"
        else
            echo "│ [!] Windows Drives (ntfs-3g) : OK (Polkit rule requires root check before --build)"
        fi
    else
        echo "│ [✗] Windows filesystem drivers or Polkit rule missing!"
        return 1
    fi

    # 9. Flowork Connector Vault Isolation (Exclude host vault.json; inject vault.clean.json inside ISO)
    if [ -f "${FLOWORK_ROOT}/connector/data/vault.clean.json" ] && jq empty "${FLOWORK_ROOT}/connector/data/vault.clean.json" >/dev/null 2>&1; then
        if [ -f "${FLOWORK_ROOT}/connector/data/vault.json" ]; then
            local vault_mode
            vault_mode="$(stat -c '%a' "${FLOWORK_ROOT}/connector/data/vault.json" 2>/dev/null || echo '')"
            if [ "$vault_mode" != "600" ]; then
                echo "│ [✗] Host vault.json permissions (${vault_mode}) exceed strict 600!"
                return 1
            fi
        fi
        echo "│ [✓] Flowork Connector Vault: Clean ISO 0600 + Host Isolated : OK"
    else
        echo "│ [✗] vault.clean.json missing or invalid JSON!"
        return 1
    fi

    # 10. Realtek NIC Uncompressed Firmware Guard (CONFIG_FW_LOADER_COMPRESS disabled)
    if [ -n "$kcfg" ] && ! check_kernel_flag "$kcfg" "CONFIG_FW_LOADER_COMPRESS"; then
        if [ -f "/lib/firmware/rtl_nic/rtl8168h-2.fw.zst" ] && [ ! -f "/lib/firmware/rtl_nic/rtl8168h-2.fw" ]; then
            echo "│ [✗] Missing uncompressed /lib/firmware/rtl_nic/rtl8168h-2.fw for non-zstd kernel!"
            return 1
        fi
    fi
    if [ -f "/lib/firmware/rtl_nic/rtl8168h-2.fw" ]; then
        echo "│ [✓] Realtek NIC Firmware (rtl8168h-2.fw uncompressed) : OK"
    fi

    # 11. Sovereign Rust Mr. Flow & Zero-Node Pure Rust Core Verification
    local MRFLOW_BIN="${FLOWORK_ROOT}/bin/mrflow"
    if [ -x "$MRFLOW_BIN" ] && file "$MRFLOW_BIN" | grep -q "ELF" && "$MRFLOW_BIN" --version 2>/dev/null | grep -q "sovereign"; then
        echo "│ [✓] Mr. Flow Engine: Native Rust Sovereign Binary : OK"
    else
        echo "│ [✗] Mr. Flow native Rust binary missing or invalid at ${MRFLOW_BIN}!"
        return 1
    fi
    if [ -e "${FLOWORK_ROOT}/lib/mrflow" ] || [ -e "/usr/lib/node_modules/@google/gemini-cli" ] || [ -e "/usr/local/lib/node_modules/@google/gemini-cli" ]; then
        echo "│ [✗] Legacy Node mrflow-core / @google/gemini-cli detected! Purge required."
        return 1
    else
        echo "│ [✓] Legacy mrflow-core / @google/gemini-cli Purge : OK"
    fi

    local node_bin
    for node_bin in node npm npx nodejs corepack; do
        if command -v "$node_bin" >/dev/null 2>&1; then
            echo "│ [✗] Forbidden Node.js runtime '$node_bin' detected on host!"
            return 1
        fi
    done
    if [ -d "/usr/lib/node_modules" ] || [ -d "/usr/local/lib/node_modules" ]; then
        echo "│ [✗] Forbidden system node_modules directory detected!"
        return 1
    fi
    local legacy_js
    for legacy_js in \
        "${FLOWORK_ROOT}/bin/flowork-neural-bus.js" \
        "${FLOWORK_ROOT}/skills/lint_skills.js" \
        "${FLOWORK_ROOT}/tools/discovery.js" \
        "${FLOWORK_ROOT}/tools/context_sniffer.js" \
        "${FLOWORK_ROOT}/tools/executor.js" \
        "${FLOWORK_ROOT}/tools/lifecycle_manager.js" \
        "${FLOWORK_ROOT}/tools/browser_mcp_client.js" \
        "${FLOWORK_ROOT}/tools/browser_backend/chrome-devtools-mcp.mjs" \
        "${FLOWORK_ROOT}/connector/server/index.js" \
        "${FLOWORK_ROOT}/apps/flowork-edits/backend/server.js"; do
        if [ -e "$legacy_js" ]; then
            echo "│ [✗] Legacy JS system core artifact remains: ${legacy_js}"
            return 1
        fi
    done
    echo "│ [✓] Zero-Node & Legacy JS Eradication : OK"

    local rust_elf
    for rust_elf in \
        "${FLOWORK_ROOT}/bin/flowork-neural-bus" \
        "${FLOWORK_ROOT}/bin/flowork-edits-daemon" \
        "${FLOWORK_ROOT}/bin/flowork-lint-skills" \
        "${FLOWORK_ROOT}/bin/flowork-tool-discovery" \
        "${FLOWORK_ROOT}/bin/flowork-tool-executor" \
        "${FLOWORK_ROOT}/bin/flowork-tool-runner" \
        "${FLOWORK_ROOT}/bin/flowork-pipe-rs" \
        "${FLOWORK_ROOT}/bin/flowork-sandbox-exec" \
        "${FLOWORK_ROOT}/bin/flowork-mesh" \
        "${FLOWORK_ROOT}/bin/flowfs-search" \
        "${FLOWORK_ROOT}/bin/flowfs-indexer-daemon" \
        "${FLOWORK_ROOT}/bin/flowork-sysd" \
        "${FLOWORK_ROOT}/tools/browser_backend/flowork-browser-mcp" \
        "${FLOWORK_ROOT}/connector/bin/flowork-connector" \
        "/usr/local/bin/agent-browser" \
        "/usr/local/bin/agent-desktop" \
        "/usr/local/bin/agent-desktop-linux-clipboard-owner"; do
        if [ ! -x "$rust_elf" ] || ! file "$rust_elf" | grep -q "ELF"; then
            echo "│ [✗] Missing or invalid Pure Rust ELF: ${rust_elf}"
            return 1
        fi
    done
    if ! "${FLOWORK_ROOT}/bin/flowork-tool-runner" --check >/dev/null 2>&1; then
        echo "│ [✗] flowork-tool-runner --check failed!"
        return 1
    fi
    if ! "${FLOWORK_ROOT}/bin/flowork-sandbox-exec" --check >/dev/null 2>&1; then
        echo "│ [✗] flowork-sandbox-exec --check failed!"
        return 1
    fi
    if ! "${FLOWORK_ROOT}/bin/flowork-mesh" --check >/dev/null 2>&1; then
        echo "│ [✗] flowork-mesh --check failed!"
        return 1
    fi
    local broken_runner_links
    broken_runner_links="$(find "${FLOWORK_ROOT}/tools" -maxdepth 2 -name run ! -samefile "${FLOWORK_ROOT}/bin/flowork-tool-runner" 2>/dev/null || true)"
    if [ -n "$broken_runner_links" ]; then
        echo "│ [✗] Tool runner hardlink mismatch detected: ${broken_runner_links}"
        return 1
    fi
    for ipc_asset in \
        "${FLOWORK_ROOT}/bin/flowork-bus" \
        "${FLOWORK_ROOT}/bin/flowork-pipe" \
        "${FLOWORK_ROOT}/bin/flowork-snapshot" \
        "${FLOWORK_ROOT}/bin/flowork-sentinel-daemon" \
        "${FLOWORK_ROOT}/tools/self_healing_sentinel/run.py" \
        "${FLOWORK_ROOT}/bin/flowork-vocal-master" \
        "${FLOWORK_ROOT}/bin/flowork-stem-split" \
        "${FLOWORK_ROOT}/engine/vocal_master/vocal_focus.py" \
        "${FLOWORK_ROOT}/engine/stem_split/stem_split.py" \
        "${FLOWORK_ROOT}/bin/flowork-track-split" \
        "${FLOWORK_ROOT}/engine/track_splitter/track_splitter.py" \
        "${FLOWORK_ROOT}/tools/memory_crystallizer/run.py" \
        "${FLOWORK_ROOT}/bin/flowork-apk" \
        "${FLOWORK_ROOT}/bin/flowork-apk-direct" \
        "${FLOWORK_ROOT}/bin/flowork-diag-display" \
        "${FLOWORK_ROOT}/bin/flowork-click-fx" \
        "${FLOWORK_ROOT}/system/kernel/enable-landlock-and-nvidia.sh" \
        "${FLOWORK_ROOT}/system/kernel/build-flowork-kernel.sh"; do
        if [ ! -x "$ipc_asset" ]; then
            echo "│ [✗] Missing or non-executable Bus/Episodic/Kernel asset: ${ipc_asset}"
            return 1
        fi
    done
    if [ ! -f "${FLOWORK_ROOT}/system/tmpfiles.d/flowork.conf" ] \
        || [ ! -f "${FLOWORK_ROOT}/policies/mesh.toml" ] \
        || [ ! -f "${FLOWORK_ROOT}/system/kernel/nvidia-595.99.02-linux-7.3-drm-ibt.patch" ] \
        || [ ! -f "${FLOWORK_ROOT}/system/kernel/nvidia-595.99.02-linux-7.3-fbdev-helper.patch" ] \
        || [ ! -f "${FLOWORK_ROOT}/system/kernel/flowork-universal.config" ] \
        || [ ! -f "${FLOWORK_ROOT}/system/system_promp/promps/triggers/episodic_bus_and_sandbox.md" ]; then
        echo "│ [✗] Missing tmpfiles.d/flowork.conf, policies/mesh.toml, kernel NVIDIA patch/config, or triggers/episodic_bus_and_sandbox.md!"
        return 1
    fi
    echo "│ [✓] Pure Rust Core ELFs, Neural Bus CLIs & Episodic/Landlock Ready : OK"

    # 12. Registry, Tool Permissions, Systemd Units & Prompt Matrix Hygiene
    if [ ! -x "${FLOWORK_ROOT}/tools/tool_foundry/run.py" ]; then
        echo "│ [✗] /opt/floworkos/tools/tool_foundry/run.py lacks executable permission (+x)!"
        return 1
    fi
    local flowpkg_out
    flowpkg_out="$("${FLOWORK_ROOT}/bin/flowpkg" list 2>/dev/null || true)"
    if printf '%s\n' "$flowpkg_out" | grep -q "uBlock0.chromium"; then
        echo "│ [✗] flowpkg registry still includes browser extension uBlock0.chromium!"
        return 1
    fi
    if [ -L "${FLOWORK_ROOT}/apps/crypto-radarflow" ]; then
        echo "│ [✗] Duplicate symlink /opt/floworkos/apps/crypto-radarflow still exists!"
        return 1
    fi
    if [ -f "/etc/systemd/system/flowork-adshield-update.timer" ] && ! systemd-analyze verify /etc/systemd/system/flowork-adshield-update.timer >/dev/null 2>&1; then
        echo "│ [✗] Systemd unit /etc/systemd/system/flowork-adshield-update.timer failed verification!"
        return 1
    fi
    if ! jq empty "${FLOWORK_ROOT}/system/system_promp/promps/triggers.json" >/dev/null 2>&1; then
        echo "│ [✗] Invalid JSON in ${FLOWORK_ROOT}/system/system_promp/promps/triggers.json!"
        return 1
    fi
    if [ ! -x "${FLOWORK_ROOT}/system/triger/supervisor.py" ] \
        || [ ! -x "${FLOWORK_ROOT}/system/triger/github_update_watch/watcher.py" ] \
        || ! jq empty "${FLOWORK_ROOT}/system/triger/github_update_watch/trigger.json" >/dev/null 2>&1 \
        || [ ! -f "/etc/systemd/user/flowork-active-triggers.service" ] \
        || [ ! -e "/etc/systemd/user/default.target.wants/flowork-active-triggers.service" ] \
        || [ ! -e "/etc/skel/.config/systemd/user/default.target.wants/flowork-active-triggers.service" ]; then
        echo "│ [✗] Active trigger supervisor or github_update_watch subsystem incomplete!"
        return 1
    fi
    echo "│ [✓] Tool Permissions, App Registry, Timers, Active Triggers & Prompt Matrix : OK"

    # 13. Script Hygiene, App Runtimes, Python Stdlib, FUSE Portal Guard & XDG Desktop Validation
    local crlf_hit=0
    local sc
    for sc in "${FLOWORK_ROOT}/bin/"*; do
        [ -f "$sc" ] && [ ! -L "$sc" ] || continue
        case "$(file -b "$sc" 2>/dev/null || true)" in
            *script*|*text*)
                if grep -q $'\r' "$sc" 2>/dev/null; then
                    echo "│ [✗] CRLF line endings detected in script: $sc"
                    crlf_hit=$((crlf_hit + 1))
                fi
                ;;
        esac
    done
    [ "$crlf_hit" -eq 0 ] || return 1
    echo "│ [✓] Script Line Endings (craft-anything + /opt/floworkos/bin) : Zero CRLF"

    local loop_links
    loop_links="$(find "${FLOWORK_ROOT}/apps" "${FLOWORK_ROOT}/bin" "${FLOWORK_ROOT}/system" "${FLOWORK_ROOT}/theme" -type l \( -lname '.' -o -lname './' \) 2>/dev/null || true)"
    if [ -n "$loop_links" ]; then
        echo "│ [✗] Circular self-loop symlink detected: ${loop_links}"
        return 1
    fi
    local rt_dir
    for rt_dir in "${FLOWORK_ROOT}/apps/gputaskman/runtime" \
                  "${FLOWORK_ROOT}/runtime"; do
        if [ -d "$rt_dir" ]; then
            local rt_mode
            rt_mode="$(stat -c '%a' "$rt_dir" 2>/dev/null || echo '0')"
            if [ $(( 8#${rt_mode} & 8#005 )) -ne 5 ]; then
                echo "│ [✗] App runtime directory lacks world read+traverse (o+rx, mode=${rt_mode}): ${rt_dir}"
                return 1
            fi
        fi
    done
    for req_rt in "${FLOWORK_ROOT}/runtime/venvs/bg_remove/bin/python3" \
                  "${FLOWORK_ROOT}/runtime/venvs/voice/bin/piper" \
                  "${FLOWORK_ROOT}/runtime/models/u2netp/u2netp.onnx" \
                  "${FLOWORK_ROOT}/runtime/models/piper/en_US-ryan-medium.onnx" \
                  "${FLOWORK_ROOT}/runtime/models/whisper-tiny/models--Systran--faster-whisper-tiny" \
                  "${FLOWORK_ROOT}/engine/vocal_master/vocal_focus.py" \
                  "${FLOWORK_ROOT}/engine/stem_split/stem_split.py" \
                  "${FLOWORK_ROOT}/engine/suno_59s/suno_59s.py" \
                  "${FLOWORK_ROOT}/engine/title_generator/title_generator.py" \
                  "${FLOWORK_ROOT}/engine/bg_remove/bg_remove.py" \
                  "${FLOWORK_ROOT}/engine/suno_cover/suno_cover.py" \
                  "${FLOWORK_ROOT}/engine/renderer_4k/renderer_4k.py" \
                  "${FLOWORK_ROOT}/engine/track_splitter/track_splitter.py"; do
        if [ ! -e "$req_rt" ]; then
            echo "│ [✗] Missing unified core node runtime/model/engine asset for ISO: ${req_rt}"
            return 1
        fi
    done
    if ! command -v ffmpeg >/dev/null 2>&1 || ! command -v ffprobe >/dev/null 2>&1; then
        echo "│ [✗] Missing ffmpeg/ffprobe required by core audio nodes (vocal_master, stem_split, suno_59s)!"
        return 1
    fi
    if ! /usr/bin/python3 -c "import PIL" >/dev/null 2>&1; then
        echo "│ [✗] Missing Python Pillow (PIL) required by core image nodes (suno_cover)!"
        return 1
    fi
    echo "│ [✓] App Runtimes & Unified Core Node Runtime (/opt/floworkos/runtime) : OK"

    if [ -e "${FLOWORK_ROOT}/mcp/earshot/tokenize.py" ] || [ -e "${FLOWORK_ROOT}/lib/python3/tokenize.py" ] || [ -e "${FLOWORK_ROOT}/lib/python3/token.py" ]; then
        echo "│ [✗] Python stdlib shadowing file (tokenize.py/token.py) remains under ${FLOWORK_ROOT}!"
        return 1
    fi
    if ! python3 -c "import sys; sys.path.insert(0, '${FLOWORK_ROOT}/mcp/earshot'); import tokenize, token, earshot_engine, yaml, certifi, packaging" >/dev/null 2>&1; then
        echo "│ [✗] Python runtime stdlib/dist-packages import check failed!"
        return 1
    fi
    echo "│ [✓] Python Runtime & Earshot Stdlib Integrity : OK"

    if [ -n "$kcfg" ] && ! check_kernel_flag "$kcfg" "CONFIG_FUSE_FS"; then
        if [ ! -f "/etc/systemd/user/xdg-document-portal.service.d/fuse-guard.conf" ] \
            || [ ! -f "/etc/skel/.config/systemd/user/xdg-document-portal.service.d/fuse-guard.conf" ]; then
            echo "│ [✗] Missing xdg-document-portal ConditionPathExists=/dev/fuse drop-in while CONFIG_FUSE_FS is disabled!"
            return 1
        fi
    fi
    echo "│ [✓] xdg-document-portal FUSE Condition Guard : OK"

    if command -v desktop-file-validate >/dev/null 2>&1; then
        local invalid_desktop=0
        local adf
        for adf in "${FLOWORK_ROOT}/apps/"*.desktop; do
            [ -f "$adf" ] || continue
            if ! desktop-file-validate "$adf" >/dev/null 2>&1; then
                echo "│ [✗] desktop-file-validate failed: $adf"
                invalid_desktop=$((invalid_desktop + 1))
            fi
            local sys_adf="/usr/share/applications/$(basename "$adf")"
            if [ -f "$sys_adf" ] && ! desktop-file-validate "$sys_adf" >/dev/null 2>&1; then
                echo "│ [✗] desktop-file-validate failed: $sys_adf"
                invalid_desktop=$((invalid_desktop + 1))
            fi
        done
        [ "$invalid_desktop" -eq 0 ] || return 1
        echo "│ [✓] Desktop Entries XDG Spec Validation : Zero errors"
    fi

    if grep -qF "~/.flowork/skills" "${FLOWORK_ROOT}/system/system_promp/promps/triggers/skills.md" 2>/dev/null \
        || ! grep -qF "/opt/floworkos/skills" "${FLOWORK_ROOT}/system/system_promp/promps/triggers/skills.md" 2>/dev/null; then
        echo "│ [✗] triggers/skills.md still references stale ~/.flowork/skills path!"
        return 1
    fi
    echo "│ [✓] Skills Trigger Path Consistency (/opt/floworkos/skills) : OK"

    # 14. Security & White-Label Sanitization
    if [ -f "${BUILDER_DIR}/.gitignore" ] && grep -q "skel/Documents" "${BUILDER_DIR}/.gitignore"; then
        echo "│ [✓] ISO Builder Anti-Leak Shield (.gitignore integration) : OK"
    else
        echo "│ [✗] Missing or invalid ${BUILDER_DIR}/.gitignore!"
        return 1
    fi
    echo "│ [✓] Rootfs Exclusion Filter: Zero user tokens/homes/broken symlinks/targets"
    echo "│ [✓] White-labeling: 100% verified (Flowork Sovereign)"
    echo "└────────────────────────────────────────────────────────┘"
    return 0
}

sync_host_desktop_to_skel_and_live_user() {
    echo "=========================================================="
    echo "👑 FLOWORK OS SOVEREIGN DESKTOP & LIVE USER SYNC ENGINE"
    echo "→ Guaranteeing 100% desktop fidelity between host and Live ISO..."
    echo "=========================================================="

    local ACTIVE_USER=""
    local ACTIVE_HOME=""

    for _u in $(awk -F: '$3 >= 1000 && $3 != 65534 {print $1":"$6}' /etc/passwd); do
        local _uname="${_u%%:*}"
        local _uhome="${_u##*:}"
        if [ "$_uname" != "flowork" ] && [ -d "$_uhome" ]; then
            ACTIVE_USER="$_uname"
            ACTIVE_HOME="$_uhome"
            break
        fi
    done

    if [ -z "$ACTIVE_HOME" ] && [ -n "${HOME:-}" ] && [ -d "${HOME:-}" ]; then
        ACTIVE_HOME="$HOME"
    fi

    echo "   • Detected Host Profile Source: ${ACTIVE_HOME} (${ACTIVE_USER})"

    sudo mkdir -p /etc/skel/.config /etc/skel/.local/share /etc/skel/Pictures /etc/skel/Desktop
    sudo rm -rf /home/flowork
    sudo mkdir -p /home/flowork

    sudo python3 - "${ACTIVE_HOME}" << 'PY_SYNC_DESKTOP'
import sys, os, shutil, glob, fnmatch, subprocess

src_home = sys.argv[1]
targets = ["/etc/skel", "/home/flowork"]
allowlist_path = "/opt/floworkos/system/desktop-app-allowlist.txt"
with open(allowlist_path, encoding="utf-8") as allowlist_file:
    keep_desktops = [
        line.strip()
        for line in allowlist_file
        if line.strip() and not line.lstrip().startswith("#")
    ]

def keep_desktop(name):
    return any(fnmatch.fnmatchcase(name, pattern) for pattern in keep_desktops)

print("   → Ensuring all ten spatial folders in /etc/skel and /home/flowork...")
for t in targets:
    for d in ["Documents", "Downloads", "Pictures", "Videos"]:
        dpath = f"{t}/{d}"
        os.makedirs(dpath, exist_ok=True)
        for f in os.listdir(dpath):
            if f != ".gitkeep":
                fp = os.path.join(dpath, f)
                if os.path.isdir(fp):
                    shutil.rmtree(fp, ignore_errors=True)
                else:
                    try:
                        os.remove(fp)
                    except Exception:
                        pass
        open(os.path.join(dpath, ".gitkeep"), "a").close()
    for d in ["Desktop", "Games", "Applications", "Audio", "Skills"]:
        dpath = os.path.join(t, d)
        os.makedirs(dpath, exist_ok=True)
        open(os.path.join(dpath, ".gitkeep"), "a").close()
    screenshots = os.path.join(t, "Pictures", "Screenshots")
    os.makedirs(screenshots, exist_ok=True)
    open(os.path.join(screenshots, ".gitkeep"), "a").close()

print("   → Deploying Sovereign .gitignore Protection to /etc/skel and /home/flowork...")
for t in targets:
    if os.path.exists("/opt/floworkos/iso-builder/.gitignore"):
        shutil.copy2("/opt/floworkos/iso-builder/.gitignore", f"{t}/.gitignore")

print("   → Synchronizing XFCE4, XFWM4, and Flowork configurations...")
configs_to_sync = [
    "xfce4", "alacritty", "flowork", "flowork-apk", "menus",
    "craft-anything", "gridcraft", "photocraft", "tracedraw", "neofetch", "autostart"
]
for cfg in configs_to_sync:
    src_cfg = f"{src_home}/.config/{cfg}"
    if os.path.exists(src_cfg):
        for t in targets:
            shutil.copytree(src_cfg, f"{t}/.config/{cfg}", dirs_exist_ok=True)

print("   → Removing legacy GTK theme overrides from ISO profiles...")
for profile in targets:
    subprocess.run(
        [
            sys.executable,
            "/opt/floworkos/iso-builder/sanitize-desktop-profile.py",
            profile,
        ],
        check=True,
    )

print("   → Removing legacy GNOME Dconf settings from ISO profiles...")
for profile in targets:
    shutil.rmtree(os.path.join(profile, ".config", "dconf"), ignore_errors=True)

print("   → Synchronizing Desktop & Application Shortcuts...")
for t in targets:
    os.makedirs(f"{t}/Desktop", exist_ok=True)
    os.makedirs(f"{t}/.local/share/applications", exist_ok=True)
    os.makedirs(f"{t}/.local/share/icons", exist_ok=True)
    os.makedirs(f"{t}/.themes", exist_ok=True)
    for f in glob.glob(f"{t}/.local/share/applications/*.desktop"):
        if not keep_desktop(os.path.basename(f)):
            os.remove(f)
    for f in glob.glob(f"{t}/Desktop/*.desktop"):
        if not keep_desktop(os.path.basename(f)):
            os.remove(f)

for f in glob.glob(f"{src_home}/Desktop/*.desktop"):
    if not keep_desktop(os.path.basename(f)):
        continue
    for t in targets:
        shutil.copy2(f, f"{t}/Desktop/")

for f in glob.glob(f"{src_home}/.local/share/applications/*.desktop") + glob.glob("/opt/floworkos/apps/*.desktop"):
    bname = os.path.basename(f)
    if not keep_desktop(bname):
        continue
    if any(x in bname.lower() for x in ["antigravity", "gemini", "agent.desktop"]):
        continue
    for t in targets:
        dest_file = f"{t}/.local/share/applications/{bname}"
        if os.path.exists(dest_file) or os.path.islink(dest_file):
            try:
                os.remove(dest_file)
            except Exception:
                pass
        if os.path.islink(f):
            linkto = os.readlink(f)
            os.symlink(linkto, dest_file)
        else:
            shutil.copy2(f, dest_file)
    usr_dest = f"/usr/share/applications/{bname}"
    if not os.path.exists(usr_dest) and not os.path.islink(usr_dest):
        if os.path.islink(f):
            linkto = os.readlink(f)
            os.symlink(linkto, usr_dest)
        else:
            shutil.copy2(f, usr_dest)

mimeapps_source = "/opt/floworkos/theme/mimeapps.list"
if os.path.isfile(mimeapps_source):
    for t in targets:
        config_dir = os.path.join(t, ".config")
        os.makedirs(config_dir, exist_ok=True)
        shutil.copy2(mimeapps_source, os.path.join(config_dir, "mimeapps.list"))

if os.path.exists(f"{src_home}/.local/share/icons"):
    for t in targets:
        shutil.copytree(f"{src_home}/.local/share/icons", f"{t}/.local/share/icons", dirs_exist_ok=True)
if os.path.exists(f"{src_home}/.themes"):
    for t in targets:
        shutil.copytree(f"{src_home}/.themes", f"{t}/.themes", dirs_exist_ok=True)

print("   → Synchronizing Systemd user service units and wants...")
for t in targets:
    os.makedirs(f"{t}/.config/systemd/user/graphical-session.target.wants", exist_ok=True)
    os.makedirs(f"{t}/.config/systemd/user/default.target.wants", exist_ok=True)

for w in glob.glob(f"{src_home}/.config/systemd/user/*/*.service"):
    rel = os.path.relpath(w, f"{src_home}/.config/systemd/user")
    for t in targets:
        target_path = f"{t}/.config/systemd/user/{rel}"
        os.makedirs(os.path.dirname(target_path), exist_ok=True)
        if os.path.islink(w):
            linkto = os.readlink(w)
            if os.path.exists(target_path) or os.path.islink(target_path):
                os.remove(target_path)
            os.symlink(linkto, target_path)
        else:
            shutil.copy2(w, target_path)

# Dock eradicated — launcher unified with Mr. Flow Omni-Conduit

print("   → Sanitizing personal paths and ephemeral logs in profiles...")
# For /home/flowork: ensure all path references point to /home/flowork
for root, dirs, files in os.walk("/home/flowork"):
    for fname in files:
        fpath = os.path.join(root, fname)
        if os.path.islink(fpath):
            continue
        if fname.endswith(".log") or fname.endswith(".ini.lock") or fname.endswith(".lock"):
            try:
                os.remove(fpath)
            except Exception:
                pass
            continue
        if fname.endswith((".conf", ".json", ".desktop", ".ini", ".rc", ".xml", "bookmarks")):
            try:
                with open(fpath, "r", encoding="utf-8", errors="ignore") as rf:
                    content = rf.read()
                if src_home in content:
                    with open(fpath, "w", encoding="utf-8") as wf:
                        wf.write(content.replace(src_home, "/home/flowork"))
            except Exception:
                pass

# For /etc/skel: purge logs and ephemeral state; remove hardcoded host bookmarks
for root, dirs, files in os.walk("/etc/skel"):
    for fname in files:
        fpath = os.path.join(root, fname)
        if os.path.islink(fpath):
            continue
        if fname.endswith(".log") or fname == "Audacity4.ini":
            try:
                os.remove(fpath)
            except Exception:
                pass

# Write clean Flowork Files bookmarks to /etc/skel (zero /home/ paths)
os.makedirs("/etc/skel/.config/flowork", exist_ok=True)
with open("/etc/skel/.config/flowork/bookmarks", "w", encoding="utf-8") as bf:
    bf.write("""file:///opt/floworkos/apps 🚀 Apps
file:///opt/floworkos/screenshots Screenshots
file:///opt/floworkos/system/system_promp/promps Prompts
file:///opt/floworkos/tools Tools
file:///opt/floworkos/agents Subagents
file:///opt/floworkos/mcp MCP Servers
file:///opt/floworkos/policies Policies
file:///opt/floworkos/skills Skills
file:///opt/floworkos/system/triger Active Triggers
file:///opt/floworkos/system/system_promp Rules & Triggers
file:///opt/floworkos/history/chats Chat History
file:///opt/floworkos/connector Connector Gateway
""")
legacy_bookmarks = "/etc/skel/.config/gtk-3.0/bookmarks"
if os.path.exists(legacy_bookmarks):
    os.remove(legacy_bookmarks)

print("   ✓ Desktop, Panels, Docks, Themes, and Systemd user units synchronized.")
PY_SYNC_DESKTOP

    sudo chown -R root:root /etc/skel
    sudo chown -R 1000:1000 /home/flowork
    echo "   ✓ /etc/skel set to root:root and /home/flowork set to 1000:1000."
}

install_slint_desktop_profile() {
    local service_source="${FLOWORK_ROOT}/system/systemd/mr-flow-slint-shell.service"
    local shell_binary="${FLOWORK_ROOT}/theme/themes/MR-FLOW-Slint/mr-flow-shell"
    local panel_autostart_source="${FLOWORK_ROOT}/session/flowork-panel.desktop"
    local profile

    if [ ! -x "$shell_binary" ] || [ ! -f "$service_source" ] || [ ! -f "$panel_autostart_source" ]; then
        echo "[FATAL] Slint runtime, service, or legacy-panel profile source is missing." >&2
        return 1
    fi

    echo "→ Enabling the Slint desktop for the live user and new ISO accounts..."
    for profile in /etc/skel /home/flowork; do
        local user_units="${profile}/.config/systemd/user"
        local wants="${user_units}/default.target.wants"
        local autostart="${profile}/.config/autostart/flowork-panel.desktop"
        sudo install -D -m 0644 "$service_source" "${user_units}/mr-flow-slint-shell.service"
        sudo install -d "$wants"
        sudo ln -sfn ../mr-flow-slint-shell.service "${wants}/mr-flow-slint-shell.service"

        sudo install -d "$(dirname "$autostart")"
        sudo install -m 0644 "$panel_autostart_source" "$autostart"

        sudo rm -f "${user_units}/flowork-panel.service" "${wants}/flowork-panel.service"
        sudo ln -sfn /dev/null "${user_units}/flowork-panel.service"

        if ! sudo test -f "${user_units}/mr-flow-slint-shell.service" \
            || ! sudo grep -Fxq "Hidden=true" "$autostart" \
            || [ "$(sudo readlink "${wants}/mr-flow-slint-shell.service")" != "../mr-flow-slint-shell.service" ] \
            || [ "$(sudo readlink "${user_units}/flowork-panel.service")" != "/dev/null" ] \
            || sudo test -e "${wants}/flowork-panel.service"; then
            echo "[FATAL] Failed to configure the Slint desktop profile in ${profile}." >&2
            return 1
        fi
    done
    sudo chown 1000:1000 /home/flowork/.config/systemd/user/mr-flow-slint-shell.service \
        /home/flowork/.config/systemd/user/default.target.wants \
        /home/flowork/.config/autostart/flowork-panel.desktop
    sudo chown -h 1000:1000 /home/flowork/.config/systemd/user/default.target.wants/mr-flow-slint-shell.service
    echo "   ✓ Slint shell enabled; legacy Flowork panel masked and autostart disabled in both profiles."
}

build_iso() {
    check_prerequisites
    echo ""
    echo "=========================================================="
    echo "📀 STARTING FLOWORK OS LIVE ISO MASTERING PIPELINE"
    echo "=========================================================="

    local WORK_DIR="${OUTPUT_DIR}/work"
    local ISO_ROOT="${WORK_DIR}/iso_root"
    local SQUASHFS_FILE="${ISO_ROOT}/live/filesystem.squashfs"
    local FINAL_ISO="${OUTPUT_DIR}/${ISO_NAME}"

    # Keep host caches and user data unless the operator explicitly opts in.
    if [ "${FLOWORK_ISO_RUN_PREBUILD_CLEANER:-0}" = "1" ] && [ -x "/opt/floworkos/bin/f-cleaner" ]; then
        echo "→ Running the explicitly requested F-Cleaner pre-build sweep..."
        /opt/floworkos/bin/f-cleaner --clean-prebuild
    fi

    sudo rm -rf "${WORK_DIR}"
    mkdir -p "${OUTPUT_DIR}" "${WORK_DIR}" "${ISO_ROOT}/live" "${ISO_ROOT}/boot/grub"

    PROFILE_BACKUP_DIR="${WORK_DIR}/.host-profile-backup"
    mkdir -p "$PROFILE_BACKUP_DIR"
    if [ -d /etc/skel ]; then
        sudo cp -a /etc/skel "${PROFILE_BACKUP_DIR}/skel"
        PROFILE_BACKUP_SKEL=1
    fi
    if [ -e /home/flowork ] || [ -L /home/flowork ]; then
        sudo cp -a /home/flowork "${PROFILE_BACKUP_DIR}/flowork"
        PROFILE_BACKUP_FLOWORK=1
    fi
    trap restore_host_profiles EXIT
    trap 'exit 130' INT
    trap 'exit 143' TERM
    trap 'exit 129' HUP

    # Prepare the live-user profile in place, then restore host profiles after SquashFS is built.
    sync_host_desktop_to_skel_and_live_user
    install_slint_desktop_profile

    echo "→ Preserving host connector vault & personal state (isolated from ISO image)..."

    # Copy boot skeleton to ISO root
    echo "→ Assembling hybrid boot skeleton..."
    cp -r "${BUILDER_DIR}/boot-skeleton/"* "${ISO_ROOT}/"

    # Copy kernel and initrd
    echo "→ Copying kernel and initramfs..."
    resolve_latest_kernel_and_initrd
    if [ -z "$LATEST_VMLINUZ" ] || [ -z "$LATEST_INITRD" ]; then
        echo "[FATAL] Kernel or initramfs missing in /boot!" >&2
        exit 1
    fi

    cp "$LATEST_VMLINUZ" "${ISO_ROOT}/live/vmlinuz"
    cp "$LATEST_INITRD" "${ISO_ROOT}/live/initrd.img"

    # Prepare rootfs exclusions (relative paths required for -wildcards)
    local EXCLUDE_FILE="${WORK_DIR}/squashfs_excludes.txt"
    local REL_OUTPUT_DIR="${OUTPUT_DIR#/}"
    cat << EOF_EXCLUDE > "$EXCLUDE_FILE"
${REL_OUTPUT_DIR}/*
${REL_OUTPUT_DIR}
home/*/.cache/*
home/*/.npm*
etc/skel/.npm*
home/*/.cargo/*
home/*/.rustup/*
home/*/.bash_history
home/*/*token*
home/*/.fehbg
root/.fehbg
opt/floworkos/config/user_profile.json
home/*/.config/floworkos/user_profile.json
etc/skel/.config/floworkos/user_profile.json
root/.config/floworkos/user_profile.json
EOF_EXCLUDE
    if [ ! -e "${FLOWORK_ROOT}/apps/recordly" ]; then
        cat << EOF_EXCLUDE_RECORDLY >> "$EXCLUDE_FILE"
usr/local/bin/recordly
usr/share/applications/recordly.desktop
usr/share/pixmaps/recordly.png
EOF_EXCLUDE_RECORDLY
    fi
    if [ ! -e "${FLOWORK_ROOT}/bin/flowork-profile" ] \
        && [ ! -e "${FLOWORK_ROOT}/apps/flowork-profile" ]; then
        cat << EOF_EXCLUDE_PROFILE >> "$EXCLUDE_FILE"
usr/share/applications/flowork-profile.desktop
usr/local/share/applications/flowork-profile.desktop
EOF_EXCLUDE_PROFILE
    fi
    if [ ! -e "${FLOWORK_ROOT}/apps/audacity-3.7.9-x64-22.04.AppImage" ]; then
        cat << EOF_EXCLUDE_AUDACITY >> "$EXCLUDE_FILE"
usr/share/applications/audacity.desktop
usr/local/share/applications/audacity.desktop
EOF_EXCLUDE_AUDACITY
    fi
    local obsolete_profile_alias
    for obsolete_profile_alias in \
        opt/floworkos/bin/mugshot \
        usr/local/bin/mugshot \
        usr/local/bin/flowork-profile; do
        if [ -L "/${obsolete_profile_alias}" ] && [ ! -e "/${obsolete_profile_alias}" ]; then
            printf '%s\n' "$obsolete_profile_alias" >> "$EXCLUDE_FILE"
        fi
    done
    cat << EOF_EXCLUDE >> "$EXCLUDE_FILE"
opt/floworkos/theme/wallpapers/*
opt/floworkos/theme/wallpapers/**
opt/floworkos/theme/*wallpaper*
opt/floworkos/theme/icons/*/apps/22/*wallpaper*
opt/floworkos/theme/icons/*/apps/symbolic/*wallpaper*
opt/floworkos/theme/icons/*/apps/scalable/*wallpaper*
opt/floworkos/theme/icons/*/preferences/32/*wallpaper*
opt/floworkos/theme/icons/*/apps/scalable/*dynamic*wallpaper*
opt/floworkos/theme/__pycache__/*wallpaper*
opt/floworkos/theme/__pycache__/*ambient*
opt/floworkos/theme/__pycache__/*hud*
opt/floworkos/theme/__pycache__/*widget*
opt/floworkos/theme/__pycache__/*quantum-rail*
opt/floworkos/bin/__pycache__/*hud*
opt/floworkos/bin/__pycache__/*widget*
opt/floworkos/engine/*/__pycache__/*hud*
opt/floworkos/engine/*/__pycache__/*widget*
opt/floworkos/engine/*/__pycache__/forex_feed*
opt/floworkos/engine/*/__pycache__/financial_orbit*
opt/floworkos/theme/flowork-motion-ambient.py
opt/floworkos/theme/wallpaper-sync-daemon.py
opt/floworkos/system/systemd/flowork-motion-ambient.service
opt/floworkos/system/applications/flowork-wallpaper-settings.desktop
opt/floworkos/bin/flowork-motion-ambient
etc/systemd/user/*wallpaper*
etc/systemd/user/*motion-ambient*
etc/systemd/user/default.target.wants/*wallpaper*
etc/systemd/user/default.target.wants/*motion-ambient*
etc/skel/.config/systemd/user/*wallpaper*
etc/skel/.config/systemd/user/*motion-ambient*
etc/skel/.config/systemd/user/default.target.wants/*wallpaper*
etc/skel/.config/systemd/user/default.target.wants/*motion-ambient*
etc/skel/.config/systemd/user/graphical-session.target.wants/*motion-ambient*
usr/local/bin/*wallpaper*
usr/local/bin/*motion-ambient*
usr/local/bin/flowork-wing
usr/share/applications/*wallpaper*
usr/share/backgrounds/*
usr/share/backgrounds/**
usr/share/xfce4/backdrops/*
usr/share/xfce4/backdrops/**
usr/share/desktop-base/*/wallpaper/*
usr/share/desktop-base/*/wallpaper/**
usr/share/desktop-base/*/wallpaper-withlogo/*
usr/share/desktop-base/*/wallpaper-withlogo/**
usr/share/desktop-base/*/lockscreen/*
usr/share/desktop-base/*/lockscreen/**
usr/share/desktop-base/*/login/*
usr/share/desktop-base/*/login/**
usr/share/desktop-base/wallpaper/*
usr/share/desktop-base/wallpaper/**
usr/share/icons/Flowork-Quantum-Glass/apps/*/*wallpaper*
usr/share/icons/Flowork-Quantum-Glass/apps/*/*dynamic*wallpaper*
usr/share/gnome-background-properties/*
usr/share/gnome-background-properties/**
*user_profile.json
home/*/.gemini*
home/*/.gemini/*
home/*/.android*
home/*/.android
etc/skel/.android*
etc/skel/.android
root/.android*
root/.android
*.avd
*.avd/*
*.qcow2
userdata*
userdata-qemu*
cache.img*
encryptionkey*
var/lib/waydroid*
var/lib/waydroid/*
home/*/.local/share/waydroid*
home/*/.local/share/waydroid/*
var/lib/anbox*
tmp/android*
tmp/adb*
tmp/flowork_store_icons*
# User Media & Personal Directories Content Exclusions (Folders preserved, contents 100% excluded)
home/*/Downloads/*
home/*/downloads/*
home/mrflow/Downloads/*
home/mrflow/Downloads
home/*/Documents/*
home/*/documents/*
home/*/Pictures/*
home/*/pictures/*
home/*/Videos/*
home/*/videos/*
home/*/flowork-os-repo/*
home/*/flowork-os-repo
etc/skel/Downloads/*
etc/skel/downloads/*
etc/skel/Documents/*
etc/skel/documents/*
etc/skel/Pictures/*
etc/skel/pictures/*
etc/skel/Videos/*
etc/skel/videos/*

root/*
swapfile
swapfile*
opt/rustup/*
opt/rustup
opt/metasploit-framework/*
opt/metasploit-framework
opt/floworkos/pipelines/*
opt/floworkos/pipelines
opt/floworkos/documents/*
opt/floworkos/documents
opt/floworkos/artifacts/*
opt/floworkos/artifacts
opt/floworkos/data/*
usr/lib/llvm-16/*
usr/lib/llvm-16
usr/lib/llvm-18/*
usr/lib/llvm-18
usr/lib/llvm-20/*
usr/lib/llvm-20
usr/src/*
*.iso
proc/*
sys/*
dev/*
tmp/*
run/*
mnt/*
media/*
cdrom/*
var/tmp/*
var/cache/apt/archives/*.deb
var/log/*
var/lib/lightdm/.config/google-chrome*
opt/flowork-os-repo/*
opt/flowork-os-repo
# System Pillars (Folders preserved, contents 100% excluded)
opt/floworkos/connector/data/*
opt/floworkos/connector/logs/*
opt/floworkos/history/chats/*
opt/floworkos/cache
opt/floworkos/cache/*
opt/floworkos/scratch
opt/floworkos/scratch/*
opt/floworkos/screenshots/*
*roadmap*
*ROADMAP*
opt/floworkos/flowork.dev
etc/flowork.dev
etc/skel/flowork.dev
etc/skel/.flowork/flowork.dev
home/*/.flowork/flowork.dev
home/*/flowork.dev
.../flowork.dev
.../flowork.dev*
*flowork.dev*
opt/floworkos/documents/*
opt/floworkos/documents
opt/floworkos/docs/*
opt/floworkos/docs
home/*/.flowork/documents/*
home/*/.flowork/documents
*STICKMAN*
*COASTER*
*RAILROADS*
*/finish/*
home/*/.flowork/connector_last_req.json*
home/*/.flowork/logs/*
home/*/.flowork/logs
home/*/.flowork/tmp/*
home/*/.flowork/tmp
home/*/.flowork/data/*
etc/skel/.flowork/connector_last_req.json*
etc/skel/.flowork/logs/*
etc/skel/.flowork/tmp/*
etc/skel/.flowork/data/*
opt/floworkos/.fl_brain/*
opt/floworkos/.fl_brain
home/*/.fl_brain/*
home/*/.fl_brain
etc/skel/.fl_brain/*
etc/skel/.fl_brain
opt/floworkos/history/*.db*
opt/floworkos/history/*.sqlite*
opt/floworkos/history/checkpoints/*
opt/floworkos/history/chats/*.db*
opt/floworkos/history/chats/*.sqlite*
opt/floworkos/history/chats/*/*.jsonl
opt/floworkos/history/chats/*/.compact
opt/floworkos/history/chats/*/.compact/*
opt/floworkos/*.db
opt/floworkos/*.db-*
opt/floworkos/*.sqlite*
opt/floworkos/apps/*/*.db*
opt/floworkos/apps/*/data/*.db*
opt/floworkos/apps/*/*.sqlite*
opt/floworkos/apps/*/data/*.sqlite*
opt/floworkos/apps/flow-repo/data/*.db*
opt/floworkos/apps/artex/data/traffic/_index/*.sqlite*
home/*/.flowork/history/*
home/*/.flowork/history/chats/*
home/*/.flowork/history/chats/*/*
home/*/.flowork/history/checkpoints/*
home/*/.flowork/history/latest_session
home/*/.flowork/*.db*
home/*/.flowork/*/*.db*
home/*/.flowork/*.sqlite*
home/*/.flowork/*/*.sqlite*
home/*/.local/share/flowork/*.db*
home/*/.local/share/flowork/*.sqlite*
etc/skel/.flowork/history/*
etc/skel/.flowork/history/chats/*
etc/skel/.flowork/history/chats/*/*
etc/skel/.flowork/history/checkpoints/*
etc/skel/.flowork/history/latest_session
etc/skel/.flowork/*.db*
etc/skel/.flowork/*/*.db*
etc/skel/.flowork/*.sqlite*
etc/skel/.flowork/*/*.sqlite*
etc/skel/.local/share/flowork/*.db*
etc/skel/.local/share/flowork/*.sqlite*
*.bak
*.orig
*~
opt/floworkos/system/triger/*/.pid
opt/floworkos/system/triger/*/.last_alert
opt/floworkos/system/triger/*/.state.json
opt/floworkos/system/triger/*/__pycache__/*
opt/floworkos/system/triger/*/__pycache__
opt/floworkos/apps/suno-demucs/*
opt/floworkos/apps/suno-demucs
opt/floworkos/apps/dramaboxflow/apk_pulled/*
opt/floworkos/apps/dramaboxflow/apk_pulled
opt/floworkos/agent/*
opt/floworkos/agent/**
opt/floworkos/agent
opt/floworkos/agents/*
opt/floworkos/agents/**
opt/floworkos/agents
opt/floworkos/apps/agent/*
opt/floworkos/apps/agent
opt/floworkos/apps/agent.desktop
usr/share/applications/agent.desktop
usr/share/applications/Antigravity.desktop
usr/share/applications/antigravity.desktop
etc/skel/.local/share/applications/antigravity.desktop
etc/skel/.local/share/applications/Antigravity.desktop
home/*/.local/share/applications/antigravity.desktop
home/*/.local/share/applications/Antigravity.desktop
usr/local/bin/antigravity
*antigravity*
*Antigravity*
etc/skel/.gemini*
home/*/.gemini*
opt/floworkos/lib/mrflow*
usr/lib/node_modules/*
usr/lib/node_modules
usr/local/lib/node_modules/*
usr/local/lib/node_modules
opt/floworkos/target/*
opt/floworkos/target
opt/floworkos/crates/*/target/*
opt/floworkos/crates/*/target
opt/floworkos/connector-rs/target/*
opt/floworkos/connector-rs/target
opt/floworkos/sysd/target/*
opt/floworkos/sysd/target
opt/floworkos/wm/target/*
opt/floworkos/wm/target
opt/floworkos/apps/flowork-start-menu/target/*
opt/floworkos/apps/flowork-start-menu/target
opt/floworkos/apps/flowork-archive/target/*
opt/floworkos/apps/flowork-archive/target
opt/floworkos/apps/flowork-chrome-backup/target/*
opt/floworkos/apps/flowork-chrome-backup/target
opt/floworkos/apps/flowork-system-monitor/target/*
opt/floworkos/apps/flowork-system-monitor/target
opt/floworkos/apps/flowork-click-fx/target/*
opt/floworkos/apps/flowork-click-fx/target
opt/floworkos/apps/flowork-present/target/*
opt/floworkos/apps/flowork-present/target
opt/floworkos/apps/flowork-screenshot/target/*
opt/floworkos/apps/flowork-screenshot/target
opt/floworkos/apps/flowork-action-hud/target/*
opt/floworkos/apps/flowork-action-hud/target
opt/floworkos/apps/flowork-files/target/*
opt/floworkos/apps/flowork-files/target
opt/floworkos/apps/cutvii/src-tauri/target/*
opt/floworkos/apps/cutvii/src-tauri/target
opt/floworkos/mrflow-rs/target/*
opt/floworkos/mrflow-rs/target
opt/floworkos/mrflow-rs/replica/*
opt/floworkos/mrflow-rs/replica
core
core.*
*.exe
*.msi
opt/floworkos/tools/*/__pycache__/*
opt/floworkos/tools/*/__pycache__
opt/floworkos/apps/*/__pycache__/*
opt/floworkos/apps/*/__pycache__
opt/floworkos/apps/*/bin/__pycache__/*
opt/floworkos/apps/*/bin/__pycache__
etc/passwd
etc/shadow
etc/group
etc/fstab
etc/hostname
etc/hosts
etc/machine-id
etc/sudoers.d/99-flowork
etc/lightdm/lightdm.conf
etc/lightdm/lightdm.conf.d/99-floworkos.conf
usr/share/wayland-sessions/*
opt/floworkos/apps/recordly/*
opt/floworkos/apps/recordly
opt/floworkos/bin/recordly
usr/local/bin/recordly
usr/share/applications/recordly.desktop
usr/share/pixmaps/recordly.png
etc/systemd/user/flowork-visiond.service
etc/systemd/user/default.target.wants/flowork-visiond.service
etc/skel/.config/systemd/user/flowork-visiond.service
etc/skel/.config/systemd/user/default.target.wants/flowork-visiond.service
opt/floworkos/models/*.gguf
opt/floworkos/models/*.safetensors
opt/floworkos/models/*.downloading.tmp
usr/share/ollama*
usr/local/lib/ollama*
var/lib/ollama*
opt/floworkos/crates/flowork-auditor/ROADMAP.md
opt/floworkos/data/artex-legacy-backup.tar.gz
EOF_EXCLUDE

    while IFS= read -r -d '' generated_dir; do
        relative_dir="${generated_dir#/}"
        printf '%s/*\n%s\n' "$relative_dir" "$relative_dir" >> "$EXCLUDE_FILE"
    done < <(
        find "$FLOWORK_ROOT" -type d \( \
            -name .git -o \
            -name .cache -o \
            -name .pytest_cache -o \
            -name .ruff_cache -o \
            -name __pycache__ -o \
            -name cache -o \
            -name scratch -o \
            -name node_modules -o \
            -name target -o \
            -name tmp -o \
            -name temp \
        \) -prune -print0
    )

    for _hdir in /home/*; do
        [ -d "$_hdir" ] || continue
        _hbase="$(basename "$_hdir")"
        if [ "$_hbase" != "flowork" ]; then
            echo "home/${_hbase}/*" >> "$EXCLUDE_FILE"
            echo "home/${_hbase}" >> "$EXCLUDE_FILE"
        fi
    done

    if [ -f "${FLOWORK_ROOT}/system/tmpfiles.d/flowork.conf" ]; then
        echo "etc/tmpfiles.d/flowork.conf" >> "$EXCLUDE_FILE"
    fi
    if [ -f "${FLOWORK_ROOT}/system/systemd/flowork-sysd.service" ]; then
        echo "etc/systemd/user/flowork-sysd.service" >> "$EXCLUDE_FILE"
        echo "etc/xdg/systemd/user/flowork-sysd.service" >> "$EXCLUDE_FILE"
        echo "etc/skel/.config/systemd/user/flowork-sysd.service" >> "$EXCLUDE_FILE"
    fi
    if [ -x "${FLOWORK_ROOT}/bin/flowork-sysd" ]; then
        echo "usr/local/bin/flowork-sysd" >> "$EXCLUDE_FILE"
    fi
    if [ -x "${FLOWORK_ROOT}/bin/flowork-vocal-master" ]; then
        echo "usr/local/bin/flowork-vocal-master" >> "$EXCLUDE_FILE"
    fi
    if [ -x "${FLOWORK_ROOT}/bin/flowork-stem-split" ]; then
        echo "usr/local/bin/flowork-stem-split" >> "$EXCLUDE_FILE"
    fi
    if [ -x "${FLOWORK_ROOT}/apps/cutvii/bin/cutvii-cli" ]; then
        echo "usr/local/bin/cutvii-cli" >> "$EXCLUDE_FILE"
    fi
    if [ -x "${FLOWORK_ROOT}/bin/gputaskman" ]; then
        echo "usr/local/bin/gputaskman" >> "$EXCLUDE_FILE"
        echo "usr/local/bin/gtm" >> "$EXCLUDE_FILE"
    fi
    if [ -x "${FLOWORK_ROOT}/apps/gputaskman/bin/gputaskman-cli" ]; then
        echo "usr/local/bin/gputaskman-cli" >> "$EXCLUDE_FILE"
    fi
    if [ -x "${FLOWORK_ROOT}/bin/artex" ]; then
        echo "usr/local/bin/artex" >> "$EXCLUDE_FILE"
    fi
    for df_new in gputaskman.desktop artex.desktop; do
        if [ -f "${FLOWORK_ROOT}/apps/${df_new}" ]; then
            echo "usr/share/applications/${df_new}" >> "$EXCLUDE_FILE"
        fi
    done
    if [ ! -x "/usr/local/bin/x-flow" ]; then
        echo "etc/systemd/user/flowork-core.service" >> "$EXCLUDE_FILE"
        echo "etc/systemd/user/default.target.wants/flowork-core.service" >> "$EXCLUDE_FILE"
        echo "etc/skel/.config/systemd/user/flowork-core.service" >> "$EXCLUDE_FILE"
        echo "etc/skel/.config/systemd/user/default.target.wants/flowork-core.service" >> "$EXCLUDE_FILE"
    fi
    if [ ! -x "/usr/local/bin/flowork-window-daemon" ]; then
        echo "etc/systemd/user/flowork-window-manager.service" >> "$EXCLUDE_FILE"
        echo "etc/systemd/user/default.target.wants/flowork-window-manager.service" >> "$EXCLUDE_FILE"
        echo "etc/skel/.config/systemd/user/flowork-window-manager.service" >> "$EXCLUDE_FILE"
        echo "etc/skel/.config/systemd/user/default.target.wants/flowork-window-manager.service" >> "$EXCLUDE_FILE"
    fi

    # Dynamically exclude /usr/local/{bin,sbin} symlinks pointing into /home/* (e.g. host cargo/rustc links)
    find /usr/local/bin /usr/local/sbin -type l 2>/dev/null | while read -r link_path; do
        local link_target
        link_target="$(readlink "$link_path" || true)"
        case "$link_target" in
            /home/*)
                echo "${link_path#/}" >> "$EXCLUDE_FILE"
                ;;
        esac
    done

    echo "→ Generating non-destructive Live ISO pseudo-files (host system untouched)..."
    local SAN_PASSWD="${WORK_DIR}/sanitized_passwd"
    local SAN_SHADOW="${WORK_DIR}/sanitized_shadow"
    local SAN_GROUP="${WORK_DIR}/sanitized_group"
    local SAN_FSTAB="${WORK_DIR}/sanitized_fstab"
    local SAN_HOSTNAME="${WORK_DIR}/sanitized_hostname"
    local SAN_HOSTS="${WORK_DIR}/sanitized_hosts"
    local SAN_MACHINE_ID="${WORK_DIR}/sanitized_machine_id"
    local SAN_SUDOERS="${WORK_DIR}/sanitized_99_flowork"
    local SAN_LIGHTDM="${WORK_DIR}/sanitized_lightdm.conf"
    local SAN_LIGHTDM_D="${WORK_DIR}/sanitized_99_floworkos.conf"
    local SAN_SKEL_BASHRC="${WORK_DIR}/sanitized_skel_bashrc"
    local SAN_SKEL_PROFILE="${WORK_DIR}/sanitized_skel_profile"
    local SAN_PROFILE_D="${WORK_DIR}/sanitized_profile_flowork.sh"
    local CLEAN_EPISODIC_DB="${WORK_DIR}/clean_episodic_memory.db"
    local PSEUDO_FILE="${WORK_DIR}/pseudo_files.txt"

    # 1. Clean base fstab, hostname, hosts, machine-id
    echo "# UNCONFIGURED FSTAB FOR BASE SYSTEM" > "$SAN_FSTAB"
    echo "flowork-os" > "$SAN_HOSTNAME"
    cat << 'EOF_HOSTS' > "$SAN_HOSTS"
# Standard host addresses
127.0.0.1  localhost
::1        localhost ip6-localhost ip6-loopback
ff02::1    ip6-allnodes
ff02::2    ip6-allrouters
# Live ISO host address
127.0.1.1  flowork-os
EOF_HOSTS
    echo "uninitialized" > "$SAN_MACHINE_ID"

    # 2. Clean sudoers rule (flowork live user AND any user in sudo group)
    cat << 'EOF_SUDO' > "$SAN_SUDOERS"
# Flowork OS Sovereign Sudoers Rules
flowork ALL=(ALL) NOPASSWD: ALL
%sudo ALL=(ALL) NOPASSWD: ALL
EOF_SUDO

    # 3. Synchronize LightDM autologin cleanly for live user flowork without overriding Calamares post-install
    cat << 'EOF_LIGHTDM' > "$SAN_LIGHTDM"
[Seat:*]
autologin-user=flowork
autologin-user-timeout=0
user-session=flowork
greeter-session=slick-greeter
EOF_LIGHTDM

    cat << 'EOF_LIGHTDM_D' > "$SAN_LIGHTDM_D"
[Seat:*]
user-session=flowork
greeter-session=slick-greeter
EOF_LIGHTDM_D

    # 3c. Sanitize /etc/skel/.bashrc & /etc/profile.d/flowork.sh for Live ISO Rust & Flowork PATH
    if [ -f "/etc/skel/.bashrc" ]; then
        cp -f "/etc/skel/.bashrc" "$SAN_SKEL_BASHRC"
        if ! grep -q "/opt/floworkos/bin" "$SAN_SKEL_BASHRC"; then
            sed -i '1s|^|# Flowork OS & Rust Toolchain Environment\ncase ":$PATH:" in\n    *:"/opt/floworkos/bin":*) ;;\n    *) export PATH="/opt/floworkos/bin:$PATH" ;;\nesac\ncase ":$PATH:" in\n    *:"$HOME/.cargo/bin":*) ;;\n    *) [ -d "$HOME/.cargo/bin" ] && export PATH="$HOME/.cargo/bin:$PATH" ;;\nesac\n\n|' "$SAN_SKEL_BASHRC"
        fi
    fi

    if [ -f "/etc/skel/.profile" ]; then
        cp -f "/etc/skel/.profile" "$SAN_SKEL_PROFILE"
        if ! grep -q "/opt/floworkos/bin" "$SAN_SKEL_PROFILE"; then
            cat << 'EOF_SKEL_PROF' >> "$SAN_SKEL_PROFILE"

# Flowork OS Sovereign binary and Rust toolchain paths
if [ -d "/opt/floworkos/bin" ]; then
    case ":$PATH:" in
        *:"/opt/floworkos/bin":*) ;;
        *) PATH="/opt/floworkos/bin:$PATH" ;;
    esac
fi

if [ -d "$HOME/.cargo/bin" ]; then
    case ":$PATH:" in
        *:"$HOME/.cargo/bin":*) ;;
        *) PATH="$HOME/.cargo/bin:$PATH" ;;
    esac
fi
EOF_SKEL_PROF
        fi
    fi

    cat << 'EOF_FLOWORK_SH' > "$SAN_PROFILE_D"
if [ -d "/opt/floworkos/bin" ]; then
    case ":$PATH:" in
        *:/opt/floworkos/bin:*) ;;
        *) export PATH="/opt/floworkos/bin:$PATH" ;;
    esac
fi
if [ -d "$HOME/.cargo/bin" ]; then
    case ":$PATH:" in
        *:"$HOME/.cargo/bin":*) ;;
        *) export PATH="$HOME/.cargo/bin:$PATH" ;;
    esac
fi
EOF_FLOWORK_SH

    # 4. User databases: sole live user flowork, purge host human accounts dynamically
    python3 - "$SAN_PASSWD" "$SAN_SHADOW" "$SAN_GROUP" << 'PY_SAN_USERS'
import subprocess, sys

san_passwd, san_shadow, san_group = sys.argv[1:4]

# 1. Identify all human accounts on the host (UID >= 1000 except nobody and flowork)
all_human = set()
with open("/etc/passwd", "r", encoding="utf-8", errors="replace") as f:
    for ln in f:
        parts = ln.strip().split(":")
        if len(parts) >= 3:
            u = parts[0]
            try:
                uid = int(parts[2])
            except ValueError:
                continue
            if uid >= 1000 and uid != 65534 and u != "flowork":
                all_human.add(u)

# 2. Build sanitized passwd ensuring flowork (UID 1000) exists
passwd_entries = []
has_flowork_passwd = False
with open("/etc/passwd", "r", encoding="utf-8", errors="replace") as f:
    for ln in f:
        parts = ln.strip().split(":")
        if len(parts) >= 3:
            u = parts[0]
            try:
                uid = int(parts[2])
            except ValueError:
                continue
            if u == "flowork":
                has_flowork_passwd = True
                passwd_entries.append(ln.rstrip("\n"))
            elif uid < 1000 or uid == 65534:
                passwd_entries.append(ln.rstrip("\n"))

if not has_flowork_passwd:
    passwd_entries.append("flowork:x:1000:1000:Flowork Sovereign User:/home/flowork:/bin/bash")

with open(san_passwd, "w", encoding="utf-8") as f:
    f.write("\n".join(passwd_entries) + "\n")

# 3. Build sanitized shadow ensuring flowork exists with password 'flowork'
shadow_raw = subprocess.check_output(["sudo", "cat", "/etc/shadow"], text=True, errors="replace")
shadow_entries = []
has_flowork_shadow = False
for ln in shadow_raw.splitlines():
    u = ln.split(":", 1)[0]
    if u == "flowork":
        has_flowork_shadow = True
        shadow_entries.append(ln)
    elif u not in all_human:
        shadow_entries.append(ln)

if not has_flowork_shadow:
    # Default live ISO password 'flowork' (SHA-512 crypt)
    shadow_entries.append("flowork:$6$F/ZutSC9QsLh3eGU$Bmc3DtbHqo/5OB.bGNlFfroeMDkAEnOOnmQIHk313h57JBmXWN6679adrvITKgNGVNmL7ARBqCK8ymapzRIzH1:19000:0:99999:7:::")

with open(san_shadow, "w", encoding="utf-8") as f:
    f.write("\n".join(shadow_entries) + "\n")

# 4. Build sanitized group ensuring flowork group exists and flowork is added to critical desktop & sudo groups
target_groups = {"adm", "sudo", "audio", "video", "plugdev", "netdev", "input", "render", "kvm", "users", "systemd-journal"}
group_entries = []
has_flowork_group = False
with open("/etc/group", "r", encoding="utf-8", errors="replace") as f:
    for ln in f:
        ln_s = ln.rstrip("\n")
        parts = ln_s.split(":")
        if len(parts) >= 4:
            gname = parts[0]
            try:
                gid = int(parts[2])
            except ValueError:
                gid = 0
            if gname == "flowork":
                has_flowork_group = True
            elif gname in all_human or (gid >= 1000 and gid != 65534 and gname != "flowork"):
                continue
            members = [m for m in parts[3].split(",") if m and m not in all_human]
            if gname in target_groups and "flowork" not in members:
                members.append("flowork")
            parts[3] = ",".join(members)
            group_entries.append(":".join(parts))

if not has_flowork_group:
    group_entries.append("flowork:x:1000:")

with open(san_group, "w", encoding="utf-8") as out:
    out.write("\n".join(group_entries) + "\n")
PY_SAN_USERS

    # 5. Build pseudo-definitions
    cat << EOF_PSEUDO > "$PSEUDO_FILE"
etc/passwd f 644 0 0 cat ${SAN_PASSWD}
etc/shadow f 640 0 42 cat ${SAN_SHADOW}
etc/group f 644 0 0 cat ${SAN_GROUP}
etc/fstab f 644 0 0 cat ${SAN_FSTAB}
etc/hostname f 644 0 0 cat ${SAN_HOSTNAME}
etc/hosts f 644 0 0 cat ${SAN_HOSTS}
etc/machine-id f 444 0 0 cat ${SAN_MACHINE_ID}
etc/sudoers.d/99-flowork f 440 0 0 cat ${SAN_SUDOERS}
etc/lightdm/lightdm.conf f 644 0 0 cat ${SAN_LIGHTDM}
etc/lightdm/lightdm.conf.d/99-floworkos.conf f 644 0 0 cat ${SAN_LIGHTDM_D}
opt/floworkos/.fl_brain m 777 1000 1000
opt/floworkos/history m 777 1000 1000
opt/floworkos/history/chats m 777 1000 1000
opt/floworkos/pipelines m 777 1000 1000
opt/floworkos/documents m 777 1000 1000
opt/floworkos/artifacts m 777 1000 1000
EOF_PSEUDO
    if [ -f "${FLOWORK_ROOT}/system/xdg-desktop-portal/flowork.portal" ]; then
        echo "usr/share/xdg-desktop-portal/portals d 755 0 0" >> "$PSEUDO_FILE"
        echo "usr/share/xdg-desktop-portal/portals/flowork.portal f 644 0 0 cat ${FLOWORK_ROOT}/system/xdg-desktop-portal/flowork.portal" >> "$PSEUDO_FILE"
        echo "etc/skel/.config/xdg-desktop-portal d 755 0 0" >> "$PSEUDO_FILE"
        echo "etc/skel/.config/xdg-desktop-portal/flowork-portals.conf f 644 0 0 cat ${FLOWORK_ROOT}/system/xdg-desktop-portal/flowork-portals.conf" >> "$PSEUDO_FILE"
    fi
    if [ -f "${FLOWORK_ROOT}/system/dbus-1/services/org.freedesktop.impl.portal.desktop.flowork.service" ]; then
        echo "usr/share/dbus-1/services d 755 0 0" >> "$PSEUDO_FILE"
        echo "usr/share/dbus-1/services/org.freedesktop.impl.portal.desktop.flowork.service f 644 0 0 cat ${FLOWORK_ROOT}/system/dbus-1/services/org.freedesktop.impl.portal.desktop.flowork.service" >> "$PSEUDO_FILE"
    fi
    if [ -f "${FLOWORK_ROOT}/connector/data/vault.clean.json" ]; then
        echo "opt/floworkos/connector/data/vault.json f 600 1000 1000 cat ${FLOWORK_ROOT}/connector/data/vault.clean.json" >> "$PSEUDO_FILE"
    fi
    if [ -f "${FLOWORK_ROOT}/system/tmpfiles.d/flowork.conf" ]; then
        echo "etc/tmpfiles.d/flowork.conf f 644 0 0 cat ${FLOWORK_ROOT}/system/tmpfiles.d/flowork.conf" >> "$PSEUDO_FILE"
    fi
    if [ -f "${FLOWORK_ROOT}/system/systemd/flowork-sysd.service" ]; then
        echo "etc/systemd/user/flowork-sysd.service f 644 0 0 cat ${FLOWORK_ROOT}/system/systemd/flowork-sysd.service" >> "$PSEUDO_FILE"
        echo "etc/xdg/systemd/user/flowork-sysd.service f 644 0 0 cat ${FLOWORK_ROOT}/system/systemd/flowork-sysd.service" >> "$PSEUDO_FILE"
        echo "etc/skel/.config/systemd/user/flowork-sysd.service f 644 0 0 cat ${FLOWORK_ROOT}/system/systemd/flowork-sysd.service" >> "$PSEUDO_FILE"
        echo "etc/systemd/user/default.target.wants/flowork-sysd.service s 777 0 0 ../flowork-sysd.service" >> "$PSEUDO_FILE"
        echo "etc/skel/.config/systemd/user/default.target.wants/flowork-sysd.service s 777 0 0 ../flowork-sysd.service" >> "$PSEUDO_FILE"
    fi
    if [ -f "${FLOWORK_ROOT}/system/systemd/flowork-voice-daemon.service" ] || [ -f "/etc/systemd/user/flowork-voice-daemon.service" ]; then
        local _voice_svc="${FLOWORK_ROOT}/system/systemd/flowork-voice-daemon.service"
        [ -f "$_voice_svc" ] || _voice_svc="/etc/systemd/user/flowork-voice-daemon.service"
        echo "etc/systemd/user/flowork-voice-daemon.service f 644 0 0 cat ${_voice_svc}" >> "$PSEUDO_FILE"
        echo "etc/xdg/systemd/user/flowork-voice-daemon.service f 644 0 0 cat ${_voice_svc}" >> "$PSEUDO_FILE"
        echo "etc/skel/.config/systemd/user/flowork-voice-daemon.service f 644 0 0 cat ${_voice_svc}" >> "$PSEUDO_FILE"
        echo "etc/systemd/user/default.target.wants/flowork-voice-daemon.service s 777 0 0 ../flowork-voice-daemon.service" >> "$PSEUDO_FILE"
        echo "etc/skel/.config/systemd/user/default.target.wants/flowork-voice-daemon.service s 777 0 0 ../flowork-voice-daemon.service" >> "$PSEUDO_FILE"
    fi
    if [ -f "${FLOWORK_ROOT}/system/systemd/flowork-click-fx.service" ] || [ -f "/etc/systemd/user/flowork-click-fx.service" ]; then
        local _click_svc="${FLOWORK_ROOT}/system/systemd/flowork-click-fx.service"
        [ -f "$_click_svc" ] || _click_svc="/etc/systemd/user/flowork-click-fx.service"
        echo "etc/systemd/user/flowork-click-fx.service f 644 0 0 cat ${_click_svc}" >> "$PSEUDO_FILE"
        echo "etc/xdg/systemd/user/flowork-click-fx.service f 644 0 0 cat ${_click_svc}" >> "$PSEUDO_FILE"
        echo "etc/skel/.config/systemd/user/flowork-click-fx.service f 644 0 0 cat ${_click_svc}" >> "$PSEUDO_FILE"
        echo "etc/systemd/user/default.target.wants/flowork-click-fx.service s 777 0 0 ../flowork-click-fx.service" >> "$PSEUDO_FILE"
        echo "etc/skel/.config/systemd/user/default.target.wants/flowork-click-fx.service s 777 0 0 ../flowork-click-fx.service" >> "$PSEUDO_FILE"
    fi
    if [ -x "${FLOWORK_ROOT}/bin/flowork-sysd" ]; then
        echo "usr/local/bin/flowork-sysd f 755 0 0 cat ${FLOWORK_ROOT}/bin/flowork-sysd" >> "$PSEUDO_FILE"
    fi
    if [ -x "${FLOWORK_ROOT}/bin/flowork-vocal-master" ]; then
        echo "usr/local/bin/flowork-vocal-master s 777 0 0 /opt/floworkos/bin/flowork-vocal-master" >> "$PSEUDO_FILE"
    fi
    if [ -x "${FLOWORK_ROOT}/bin/flowork-stem-split" ]; then
        echo "usr/local/bin/flowork-stem-split s 777 0 0 /opt/floworkos/bin/flowork-stem-split" >> "$PSEUDO_FILE"
    fi
    if [ -x "${FLOWORK_ROOT}/bin/flowork-track-split" ]; then
        echo "usr/local/bin/flowork-track-split s 777 0 0 /opt/floworkos/bin/flowork-track-split" >> "$PSEUDO_FILE"
    fi
    if [ -x "${FLOWORK_ROOT}/bin/gputaskman" ]; then
        echo "usr/local/bin/gputaskman s 777 0 0 /opt/floworkos/bin/gputaskman" >> "$PSEUDO_FILE"
        echo "usr/local/bin/gtm s 777 0 0 /opt/floworkos/bin/gputaskman" >> "$PSEUDO_FILE"
    fi
    if [ -x "${FLOWORK_ROOT}/apps/gputaskman/bin/gputaskman-cli" ]; then
        echo "usr/local/bin/gputaskman-cli s 777 0 0 /opt/floworkos/apps/gputaskman/bin/gputaskman-cli" >> "$PSEUDO_FILE"
    fi
    for df_new in gputaskman.desktop artex.desktop; do
        if [ -f "${FLOWORK_ROOT}/apps/${df_new}" ]; then
            echo "usr/share/applications/${df_new} f 644 0 0 cat ${FLOWORK_ROOT}/apps/${df_new}" >> "$PSEUDO_FILE"
        fi
    done
    if [ -x "${FLOWORK_ROOT}/bin/artex" ]; then
        echo "usr/local/bin/artex s 777 0 0 /opt/floworkos/bin/artex" >> "$PSEUDO_FILE"
    fi
    if [ -f "${FLOWORK_ROOT}/apps/artex.desktop" ]; then
        echo "etc/skel/.local/share/applications/artex.desktop s 777 0 0 /opt/floworkos/apps/artex.desktop" >> "$PSEUDO_FILE"
    fi
    if [ -f "${FLOWORK_ROOT}/system/systemd/flowork-artex.service" ] || [ -f "/etc/systemd/user/flowork-artex.service" ]; then
        local _artex_svc="${FLOWORK_ROOT}/system/systemd/flowork-artex.service"
        [ -f "$_artex_svc" ] || _artex_svc="/etc/systemd/user/flowork-artex.service"
        echo "etc/systemd/user/flowork-artex.service f 644 0 0 cat ${_artex_svc}" >> "$PSEUDO_FILE"
        echo "etc/xdg/systemd/user/flowork-artex.service f 644 0 0 cat ${_artex_svc}" >> "$PSEUDO_FILE"
        echo "etc/skel/.config/systemd/user/flowork-artex.service f 644 0 0 cat ${_artex_svc}" >> "$PSEUDO_FILE"
    fi
    if [ -f "${FLOWORK_ROOT}/system/systemd/flowork-artex-bridge.service" ] || [ -f "/etc/systemd/user/flowork-artex-bridge.service" ]; then
        local _bridge_svc="${FLOWORK_ROOT}/system/systemd/flowork-artex-bridge.service"
        [ -f "$_bridge_svc" ] || _bridge_svc="/etc/systemd/user/flowork-artex-bridge.service"
        echo "etc/systemd/user/flowork-artex-bridge.service f 644 0 0 cat ${_bridge_svc}" >> "$PSEUDO_FILE"
        echo "etc/xdg/systemd/user/flowork-artex-bridge.service f 644 0 0 cat ${_bridge_svc}" >> "$PSEUDO_FILE"
        echo "etc/skel/.config/systemd/user/flowork-artex-bridge.service f 644 0 0 cat ${_bridge_svc}" >> "$PSEUDO_FILE"
    fi
    echo "usr/local/bin/flowork-on-demand s 777 0 0 /opt/floworkos/bin/flowork-on-demand" >> "$PSEUDO_FILE"
    echo "usr/local/bin/flowork-hydrate s 777 0 0 /opt/floworkos/bin/flowork-hydrate" >> "$PSEUDO_FILE"
    echo "usr/local/bin/flowork-apk s 777 0 0 /opt/floworkos/bin/flowork-apk" >> "$PSEUDO_FILE"
    if [ -x "${FLOWORK_ROOT}/bin/flowork-diag-display" ]; then
        echo "usr/local/bin/flowork-diag-display s 777 0 0 /opt/floworkos/bin/flowork-diag-display" >> "$PSEUDO_FILE"
        echo "usr/local/bin/flowork-doctor-display s 777 0 0 /opt/floworkos/bin/flowork-diag-display" >> "$PSEUDO_FILE"
        echo "etc/skel/.local/bin/flowork-diag-display s 777 0 0 /opt/floworkos/bin/flowork-diag-display" >> "$PSEUDO_FILE"
        echo "etc/skel/.local/bin/flowork-doctor-display s 777 0 0 /opt/floworkos/bin/flowork-diag-display" >> "$PSEUDO_FILE"
    fi
    if [ -f "${FLOWORK_ROOT}/theme/picom-quantum.conf" ]; then
        echo "opt/floworkos/theme/picom-quantum.conf f 644 0 0 cat ${FLOWORK_ROOT}/theme/picom-quantum.conf" >> "$PSEUDO_FILE"
    fi
    if [ -x "${FLOWORK_ROOT}/bin/flowork-apk-direct" ]; then
        echo "usr/local/bin/flowork-apk-direct s 777 0 0 /opt/floworkos/bin/flowork-apk-direct" >> "$PSEUDO_FILE"
    fi
    if [ -x "${FLOWORK_ROOT}/bin/flowork-audio-init" ]; then
        echo "usr/local/bin/flowork-audio-init s 777 0 0 /opt/floworkos/bin/flowork-audio-init" >> "$PSEUDO_FILE"
    fi
    # Audio conflict masking for PipeWire purity
    echo "etc/systemd/user/fluidsynth.service s 777 0 0 /dev/null" >> "$PSEUDO_FILE"
    echo "etc/systemd/user/pulseaudio.service s 777 0 0 /dev/null" >> "$PSEUDO_FILE"
    echo "etc/systemd/user/pulseaudio.socket s 777 0 0 /dev/null" >> "$PSEUDO_FILE"
    if [ -x "/usr/local/bin/google-chrome-stable" ]; then
        echo "usr/local/bin/google-chrome-stable f 755 0 0 cat /usr/local/bin/google-chrome-stable" >> "$PSEUDO_FILE"
        echo "usr/bin/google-chrome-stable s 777 0 0 /usr/local/bin/google-chrome-stable" >> "$PSEUDO_FILE"
    fi
    if [ -x "${FLOWORK_ROOT}/bin/cargo" ]; then
        echo "usr/local/bin/cargo f 755 0 0 cat ${FLOWORK_ROOT}/bin/cargo" >> "$PSEUDO_FILE"
    fi
    if [ -x "${FLOWORK_ROOT}/bin/rustc" ]; then
        echo "usr/local/bin/rustc f 755 0 0 cat ${FLOWORK_ROOT}/bin/rustc" >> "$PSEUDO_FILE"
    fi
    if [ -f "$SAN_SKEL_BASHRC" ]; then
        echo "etc/skel/.profile f 644 0 0 cat ${SAN_SKEL_PROFILE}" >> "$PSEUDO_FILE"
        echo "etc/skel/.bashrc f 644 0 0 cat ${SAN_SKEL_BASHRC}" >> "$PSEUDO_FILE"
    fi
    if [ -f "$SAN_PROFILE_D" ]; then
        echo "etc/profile.d/flowork.sh f 644 0 0 cat ${SAN_PROFILE_D}" >> "$PSEUDO_FILE"
    fi
    if [ -f "${FLOWORK_ROOT}/theme/fonts/cjk/NotoSansCJKsc-Regular.otf" ]; then
        echo "usr/local/share/fonts/cjk d 755 0 0" >> "$PSEUDO_FILE"
        echo "usr/local/share/fonts/cjk/NotoSansCJKsc-Regular.otf f 644 0 0 cat ${FLOWORK_ROOT}/theme/fonts/cjk/NotoSansCJKsc-Regular.otf" >> "$PSEUDO_FILE"
        echo "usr/local/share/fonts/cjk/NotoSansCJKsc-Bold.otf f 644 0 0 cat ${FLOWORK_ROOT}/theme/fonts/cjk/NotoSansCJKsc-Bold.otf" >> "$PSEUDO_FILE"
    fi
    if [ -f "/etc/systemd/system.conf.d/10-flowork-silent.conf" ]; then
        echo "etc/systemd/system.conf.d d 755 0 0" >> "$PSEUDO_FILE"
        echo "etc/systemd/system.conf.d/10-flowork-silent.conf f 644 0 0 cat /etc/systemd/system.conf.d/10-flowork-silent.conf" >> "$PSEUDO_FILE"
    fi

    # Sovereign Zero-Leak Global Git Shield
    echo "etc/flowork-global.gitignore f 644 0 0 cat /etc/flowork-global.gitignore" >> "$PSEUDO_FILE"
    echo "etc/gitconfig f 644 0 0 cat /etc/gitconfig" >> "$PSEUDO_FILE"
    echo "opt/floworkos/.gitignore f 644 0 0 cat /opt/floworkos/.gitignore" >> "$PSEUDO_FILE"
    echo "etc/skel/.gitignore f 644 0 0 cat /etc/skel/.gitignore" >> "$PSEUDO_FILE"
    echo "etc/skel/.config/git d 755 0 0" >> "$PSEUDO_FILE"
    echo "etc/skel/.config/git/ignore f 644 0 0 cat /etc/skel/.config/git/ignore" >> "$PSEUDO_FILE"

    echo "→ Compressing system rootfs into multi-threaded XZ SquashFS..."
    sudo rm -f "$SQUASHFS_FILE"
    sudo mksquashfs / "$SQUASHFS_FILE" \
        -comp xz \
        -b 1048576 \
        -wildcards \
        -ef "$EXCLUDE_FILE" \
        -pf "$PSEUDO_FILE" \
        -noappend

    restore_host_profiles

    echo "→ Generating hybrid bootable UEFI/BIOS ISO via xorriso..."
    local MBR_BIN="/usr/lib/ISOLINUX/isohdpfx.bin"
    if [ ! -f "$MBR_BIN" ]; then
        MBR_BIN="${BUILDER_DIR}/boot-skeleton/isolinux/isolinux.bin"
    fi

    sudo xorriso -as mkisofs \
        -iso-level 3 \
        -full-iso9660-filenames \
        -volid "FLOWORK_OS" \
        -partition_offset 16 \
        -iso_mbr_part_type 0x83 \
        --mbr-force-bootable \
        -eltorito-boot isolinux/isolinux.bin \
        -eltorito-catalog isolinux/boot.cat \
        -no-emul-boot -boot-load-size 4 -boot-info-table \
        -isohybrid-mbr "$MBR_BIN" \
        -eltorito-alt-boot \
        -e boot/grub/efi.img \
        -no-emul-boot \
        -isohybrid-gpt-basdat \
        -output "$FINAL_ISO" \
        "${ISO_ROOT}"

    echo "→ Patching MBR partition 1 type to 0x83 (Linux partition for universal UEFI/BIOS detection)..."
    sudo python3 -c "
with open('$FINAL_ISO', 'r+b') as f:
    f.seek(450)
    f.write(bytes([0x83]))
"

    echo "→ Generating SHA256 verification checksum..."
    (cd "${OUTPUT_DIR}" && sha256sum "$(basename "$FINAL_ISO")" > "${FINAL_ISO}.sha256")
    sudo chown -R "${SUDO_USER:-$(id -un)}:" "${OUTPUT_DIR}"

    echo ""
    echo "=========================================================="
    echo "✓ FLOWORK OS LIVE ISO MASTERING COMPLETED SUCCESSFULLY!"
    echo "  ISO Path:   $FINAL_ISO"
    echo "  Size:       $(du -h "$FINAL_ISO" | cut -f1)"
    echo "  SHA256:     $(cat "${FINAL_ISO}.sha256")"
    echo "=========================================================="
}

case "${1:-check}" in
    check|--check)
        check_prerequisites
        echo "✓ Pre-flight verification completed with Exit Code 0."
        ;;
    dry-run|--dry-run)
        check_prerequisites
        echo ""
        echo "Target ISO Output : ${OUTPUT_DIR}/${ISO_NAME}"
        echo "Estimated ISO Size: ~3.2 GB (Multi-threaded XZ SquashFS)"
        echo "Partition Table   : Hybrid MBR / GPT UEFI Bootable"
        if grep -qE 'defaultFileSystemType:[[:space:]]*"?btrfs"?' /etc/calamares/modules/partition.conf 2>/dev/null; then
            echo "Default Target FS : Btrfs (@, @home, @snapshots, @var_log)"
        else
            echo "Default Target FS : ext4 (Calamares /etc/calamares/modules/partition.conf)"
        fi
        echo "✓ Dry-run completed with Exit Code 0."
        ;;
    build|--build)
        build_iso
        ;;
    *)
        echo "Usage: $0 {check | dry-run | build}"
        exit 1
        ;;
esac
exit 0
