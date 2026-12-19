# Flowork OS v0.3.0

## ISO verification

- ISO: `FloworkOS-0.3.0-x86_64-Sovereign-Rust.iso`
- Size: 4,991,164,416 bytes
- SHA-256: `3e2353b498fae3c42dd09f83c2e492298a31e1bb045177ead09828e742df37db`
- ISO builder preflight completed successfully.
- The image was mastered with the hybrid UEFI/BIOS layout. Physical boot testing was not performed.

## Transitional desktop dependencies

Cinnamon, GNOME, GTK, XFCE, LightDM, and related installed legacy desktop entries remain in the image as a temporary migration exception. Their presence is reported as a warning, not treated as migration completion. The image is not GTK-free.

## Download and verify

The ISO is split into parts for GitHub Releases. Download every part together with the published checksum and join scripts, reassemble the ISO using `join-iso.sh` or `join-iso.bat`, then verify its SHA-256 before writing it to a USB drive.
