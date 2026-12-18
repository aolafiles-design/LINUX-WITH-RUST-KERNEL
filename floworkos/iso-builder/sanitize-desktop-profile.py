#!/usr/bin/env python3
"""Remove legacy GTK theme overrides from an ISO profile without dropping icons."""

import re
import sys
import xml.etree.ElementTree as ET
from pathlib import Path


def remove_matching_lines(path: Path, patterns: tuple[re.Pattern[str], ...]) -> None:
    if not path.is_file():
        return
    lines = path.read_text(encoding="utf-8").splitlines(keepends=True)
    filtered = [line for line in lines if not any(pattern.search(line) for pattern in patterns)]
    if filtered:
        path.write_text("".join(filtered), encoding="utf-8")
    else:
        path.unlink()


def sanitize_profile(profile: Path) -> None:
    profile = profile.resolve(strict=True)
    gtk_theme_keys = (
        re.compile(r"^\s*gtk-theme-name\s*=", re.IGNORECASE),
        re.compile(r"^\s*gtk-application-prefer-dark-theme\s*=", re.IGNORECASE),
    )
    remove_matching_lines(profile / ".config/gtk-3.0/settings.ini", gtk_theme_keys)
    remove_matching_lines(
        profile / ".gtkrc-2.0",
        (re.compile(r"^\s*gtk-theme-name\s*=", re.IGNORECASE),),
    )
    remove_matching_lines(
        profile / ".config/xsettingsd/xsettingsd.conf",
        (re.compile(r"^\s*Net/ThemeName(?:\s|$)", re.IGNORECASE),),
    )

    xsettings_xml = profile / ".config/xfce4/xfconf/xfce-perchannel-xml/xsettings.xml"
    if xsettings_xml.is_file():
        tree = ET.parse(xsettings_xml)
        root = tree.getroot()
        for parent in root.iter("property"):
            for child in list(parent):
                if parent.get("name") == "Net" and child.get("name") == "ThemeName":
                    parent.remove(child)
        tree.write(xsettings_xml, encoding="UTF-8", xml_declaration=True)

    for css in (
        profile / ".config/gtk-3.0/gtk.css",
        profile / ".config/gtk-4.0/gtk.css",
    ):
        if css.is_file():
            css.unlink()


def main() -> int:
    if len(sys.argv) != 2:
        print(f"Usage: {Path(sys.argv[0]).name} PROFILE_DIRECTORY", file=sys.stderr)
        return 2
    profile = Path(sys.argv[1])
    if not profile.is_dir():
        print(f"Profile directory does not exist: {profile}", file=sys.stderr)
        return 2
    sanitize_profile(profile)
    print(f"Removed GTK theme overrides from {profile}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
