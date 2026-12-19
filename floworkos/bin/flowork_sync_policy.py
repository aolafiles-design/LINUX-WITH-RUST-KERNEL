#!/usr/bin/env python3
"""Shared privacy and destination policy for Flowork publishing and OTA."""

import os
import posixpath


EXCLUDED_DIR_NAMES = {
    ".cache",
    ".git",
    ".system_generated",
    ".fl_brain",
    ".gemini",
    ".pytest_cache",
    ".ruff_cache",
    "__pycache__",
    "cache",
    "chats",
    "node_modules",
    "runtime",
    "scratch",
    "temp",
    "tmp",
    "target",
    "user_data",
    "user_data_chrome",
    "venv",
    ".venv",
}

EXCLUDED_FILE_NAMES = {
    ".env",
    "auth.json",
    "credentials.json",
    "id_ed25519",
    "id_rsa",
    "jwt.key",
    "secrets.json",
    "token",
    "user_profile.json",
    "vault.json",
}

EXCLUDED_DIR_PATHS = {
    "core/connector/data",
    "core/iso-builder/output",
    "core/iso-builder/work",
    "core/screenshots",
    "iso-builder/output",
    "iso-builder/work",
}

EXCLUDED_FILE_PATHS = {
    "core/config/user_profile.json",
    "core/system/manifest.json",
    "system/lightdm/lightdm.conf",
}

EXCLUDED_SUFFIXES = (
    ".db",
    ".db-shm",
    ".db-wal",
    ".key",
    ".log",
    ".pem",
    ".pfx",
    ".pid",
    ".pyc",
    ".pyo",
    ".sock",
    ".sqlite",
    ".sqlite3",
    ".tmp",
)

SAFE_TARGET_PREFIXES = (
    "/opt/floworkos/",
    "/usr/local/bin/",
    "/etc/skel/",
    "/etc/systemd/system/",
    "/etc/systemd/user/",
    "/etc/xdg/autostart/",
    "/etc/sudoers.d/",
    "/etc/polkit-1/rules.d/",
    "/etc/opt/",
    "/etc/tmpfiles.d/",
    "/usr/share/applications/",
    "/etc/calamares/",
    "/etc/sysctl.d/",
    "/usr/share/desktop-directories/",
    "/usr/share/pixmaps/",
    "/usr/share/xsessions/",
    "/etc/lightdm/",
    "/etc/NetworkManager/",
    "/etc/pulse/",
    "/etc/X11/xorg.conf.d/",
)


def normalize_repo_path(path):
    """Return a normalized repository-relative POSIX path, or empty on escape."""
    normalized = posixpath.normpath(str(path).replace("\\", "/"))
    if normalized in ("", ".") or normalized.startswith("/") or normalized == ".." or normalized.startswith("../"):
        return ""
    return normalized


def is_excluded_repo_path(path):
    """Exclude private/runtime content regardless of Git ignore configuration."""
    rel_path = normalize_repo_path(path)
    if not rel_path:
        return True

    parts = rel_path.split("/")
    lower_parts = [part.lower() for part in parts]
    if any(part in EXCLUDED_DIR_NAMES for part in lower_parts[:-1]):
        return True

    lower_path = "/".join(lower_parts)
    if lower_path in EXCLUDED_FILE_PATHS or lower_path in EXCLUDED_DIR_PATHS:
        return True
    if any(lower_path.startswith(prefix + "/") for prefix in EXCLUDED_DIR_PATHS):
        return True

    basename = lower_parts[-1]
    if basename in EXCLUDED_FILE_NAMES or (basename.startswith(".env.") and basename != ".env.example"):
        return True
    if ".pre-" in basename or basename.endswith((".backup", ".bak", ".orig", ".old", "~")):
        return True
    if basename.endswith((".pub", ".key")) and basename.startswith(("id_rsa", "id_ed25519")):
        return True
    if basename.endswith(EXCLUDED_SUFFIXES):
        return True
    return False


def is_safe_target(target):
    """Allow OTA only to Flowork-managed system destinations, never user homes."""
    if not isinstance(target, str) or not target.startswith("/") or "\x00" in target:
        return False
    normalized = posixpath.normpath(target)
    if normalized != target.rstrip("/") and target != "/":
        return False
    if normalized == "/home" or normalized.startswith("/home/"):
        return False
    target_parts = [part.lower() for part in normalized.split("/") if part]
    if any(part in EXCLUDED_DIR_NAMES for part in target_parts[:-1]):
        return False
    target_basename = target_parts[-1] if target_parts else ""
    if (
        target_basename in EXCLUDED_FILE_NAMES
        or (target_basename.startswith(".env.") and target_basename != ".env.example")
        or target_basename.endswith(EXCLUDED_SUFFIXES)
    ):
        return False
    if not any(normalized.startswith(prefix) for prefix in SAFE_TARGET_PREFIXES):
        return False
    if normalized == "/etc/lightdm/lightdm.conf":
        return False

    if normalized.startswith("/opt/floworkos/"):
        rel_path = "core/" + normalized[len("/opt/floworkos/"):]
        return not is_excluded_repo_path(rel_path)
    return True


def is_safe_symlink_target(target, link_target):
    """Reject symlinks that escape managed roots or point into private locations."""
    if not isinstance(link_target, str) or not link_target or "\x00" in link_target:
        return False
    if os.path.isabs(link_target):
        return is_safe_target(link_target)
    resolved = posixpath.normpath(posixpath.join(posixpath.dirname(target), link_target))
    return is_safe_target(resolved)
