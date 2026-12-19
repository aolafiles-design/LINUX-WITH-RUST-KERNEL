#!/usr/bin/env bash
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "$0")" && pwd)"
THEME_DIR="$(cd "$SCRIPT_DIR/.." && pwd)"
ASSETS_DIR="$THEME_DIR/assets/scene-layers"

if (($# > 1)); then
  printf 'Usage: %s [source-asset-directory]\n' "$0" >&2
  exit 2
fi

if (($# == 1)); then
  python3 "$SCRIPT_DIR/crop-scene-assets.py" "$1" "$ASSETS_DIR"
fi

if [[ ! -d "$ASSETS_DIR" ]]; then
  printf 'Bundled scene layers are missing: %s\n' "$ASSETS_DIR" >&2
  printf 'Provide the original asset directory to regenerate them.\n' >&2
  exit 1
fi

scene_layers=(
  object-games.png \
  object-desktop.png \
  object-applications.png \
  object-pictures.png \
  object-audio.png \
  object-videos.png \
  object-downloads.png \
  object-screenshots.png \
  object-documents.png \
  object-skills.png \
  scene-landscape.png \
  scene-cyan-routes.png \
  scene-gold-routes.png \
  scene-wire-grid.png
)
for layer in "${scene_layers[@]}"; do
  if [[ ! -s "$ASSETS_DIR/$layer" ]]; then
    printf 'Required scene layer is missing or empty: %s\n' "$ASSETS_DIR/$layer" >&2
    exit 1
  fi
done

sticker_layers=(
  object-games.png \
  object-desktop.png \
  object-applications.png \
  object-pictures.png \
  object-audio.png \
  object-videos.png \
  object-downloads.png \
  object-screenshots.png \
  object-documents.png \
  object-skills.png
)
for layer in "${sticker_layers[@]}"; do
  if [[ ! -s "$ASSETS_DIR/sticker-glows/$layer" ]]; then
    printf 'Required sticker glow asset is missing or empty: %s\n' "$ASSETS_DIR/sticker-glows/$layer" >&2
    printf 'Regenerate scene layers with scripts/crop-scene-assets.py.\n' >&2
    exit 1
  fi
done

legacy_layers=(
  menu-tree.png
  btn-1-vocal.png
  btn-2-steam-split.png
  btn-3-suno5s.png
  btn-4-title-gen.png
  btn-5-bg-remove.png
  btn-6-yt-cover.png
  btn-7-4k-render.png
  btn-8-track-split.png
  search-left.png
  search-hotkey.png
  orb-fluid.png
  agent-title.png
  agent-input-frame.png
)
missing_legacy=()
for layer in "${legacy_layers[@]}"; do
  if [[ ! -s "$THEME_DIR/assets/$layer" ]]; then
    missing_legacy+=("$layer")
  fi
done

if ((${#missing_legacy[@]} > 0)); then
  TMP_DIR="$(mktemp -d)"
  trap 'rm -rf -- "$TMP_DIR"' EXIT

  git clone --depth 1 https://github.com/aolafiles-design/aiagnt.git "$TMP_DIR/aiagnt"
  mkdir -p "$THEME_DIR/assets"
  cp "$TMP_DIR/aiagnt/Gemini_Generated_Image_mqm0dgmqm0dgmqm0 (8).png" "$THEME_DIR/assets/menu-tree.png"
  cp "$TMP_DIR/aiagnt/Gemini_Generated_Image_mqm0dgmqm0dgmqm0 (7).png" "$THEME_DIR/assets/btn-1-vocal.png"
  cp "$TMP_DIR/aiagnt/Gemini_Generated_Image_mqm0dgmqm0dgmqm0 (6).png" "$THEME_DIR/assets/btn-2-steam-split.png"
  cp "$TMP_DIR/aiagnt/Gemini_Generated_Image_mqm0dgmqm0dgmqm0 (5).png" "$THEME_DIR/assets/btn-3-suno5s.png"
  cp "$TMP_DIR/aiagnt/Gemini_Generated_Image_mqm0dgmqm0dgmqm0 (4).png" "$THEME_DIR/assets/btn-4-title-gen.png"
  cp "$TMP_DIR/aiagnt/Gemini_Generated_Image_mqm0dgmqm0dgmqm0 (3).png" "$THEME_DIR/assets/btn-5-bg-remove.png"
  cp "$TMP_DIR/aiagnt/Gemini_Generated_Image_mqm0dgmqm0dgmqm0 (2).png" "$THEME_DIR/assets/btn-6-yt-cover.png"
  cp "$TMP_DIR/aiagnt/Gemini_Generated_Image_mqm0dgmqm0dgmqm0 (1).png" "$THEME_DIR/assets/btn-7-4k-render.png"
  cp "$TMP_DIR/aiagnt/Gemini_Generated_Image_mqm0dgmqm0dgmqm0.png" "$THEME_DIR/assets/btn-8-track-split.png"
  cp "$TMP_DIR/aiagnt/Gemini_Generated_Image_6y6wma6y6wma6y6w.png" "$THEME_DIR/assets/search-left.png"
  cp "$TMP_DIR/aiagnt/Gemini_Generated_Image_6y6wma6y6wma6y6w (1).png" "$THEME_DIR/assets/search-hotkey.png"
  cp "$TMP_DIR/aiagnt/Gemini_Generated_Image_8r4xj18r4xj18r4x.png" "$THEME_DIR/assets/orb-fluid.png"
  cp "$TMP_DIR/aiagnt/Gemini_Generated_Image_8r4xj18r4xj18r4x (1).png" "$THEME_DIR/assets/agent-title.png"
  cp "$TMP_DIR/aiagnt/Gemini_Generated_Image_8r4xj18r4xj18r4x (2).png" "$THEME_DIR/assets/agent-input-frame.png"
fi

printf 'All optimized Slint scene layers are ready in %s\n' "$ASSETS_DIR"
