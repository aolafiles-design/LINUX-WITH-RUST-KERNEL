#!/usr/bin/env bash
set -euo pipefail

# Fetches separated 3D spatial layers from https://github.com/aolafiles-design/asset
# and UI layers from https://github.com/aolafiles-design/aiagnt,
# mapping every file cleanly into assets/ without overlapping duplicates.

SCENE_REPO="https://github.com/aolafiles-design/asset.git"
UI_REPO="https://github.com/aolafiles-design/aiagnt.git"
TMP_DIR="$(mktemp -d)"
ASSETS_DIR="$(cd "$(dirname "$0")/.." && pwd)/assets"

cleanup() {
  rm -rf "$TMP_DIR"
}
trap cleanup EXIT

echo "[1/3] Cloning separated spatial layers: $SCENE_REPO"
git clone --depth 1 "$SCENE_REPO" "$TMP_DIR/asset"

echo "[2/3] Cloning UI layers: $UI_REPO"
git clone --depth 1 "$UI_REPO" "$TMP_DIR/aiagnt"

mkdir -p "$ASSETS_DIR"

echo "[3/3] Mapping zero-overlap layers into $ASSETS_DIR/"
# Separated 3D spatial scene layers (aolafiles-design/asset); the wallpaper background is code-driven.
cp "$TMP_DIR/asset/Gemini_Generated_Image_8hrv9v8hrv9v8hrv (4).png"  "$ASSETS_DIR/scene-grid.png"
cp "$TMP_DIR/asset/Gemini_Generated_Image_8hrv9v8hrv9v8hrv (3).png"  "$ASSETS_DIR/scene-terrace.png"
cp "$TMP_DIR/asset/Gemini_Generated_Image_8hrv9v8hrv9v8hrv (2).png"  "$ASSETS_DIR/scene-hill-left.png"
cp "$TMP_DIR/asset/Gemini_Generated_Image_8hrv9v8hrv9v8hrv (1).png"  "$ASSETS_DIR/scene-hill-right.png"
cp "$TMP_DIR/asset/Gemini_Generated_Image_8hrv9v8hrv9v8hrv.png"      "$ASSETS_DIR/scene-mound.png"
cp "$TMP_DIR/asset/Gemini_Generated_Image_tq7t1atq7t1atq7t (1).png"  "$ASSETS_DIR/scene-cubes-left.png"
cp "$TMP_DIR/asset/Gemini_Generated_Image_tq7t1atq7t1atq7t.png"      "$ASSETS_DIR/scene-cubes-right.png"
cp "$TMP_DIR/asset/Gemini_Generated_Image_tq7t1atq7t1atq7t (3).png"  "$ASSETS_DIR/scene-pads-right.png"
cp "$TMP_DIR/asset/Gemini_Generated_Image_tq7t1atq7t1atq7t (2).png"  "$ASSETS_DIR/scene-trails.png"

# UI component layers (aolafiles-design/aiagnt)
cp "$TMP_DIR/aiagnt/Gemini_Generated_Image_mqm0dgmqm0dgmqm0 (8).png" "$ASSETS_DIR/menu-tree.png"
cp "$TMP_DIR/aiagnt/Gemini_Generated_Image_mqm0dgmqm0dgmqm0 (7).png" "$ASSETS_DIR/btn-1-vocal.png"
cp "$TMP_DIR/aiagnt/Gemini_Generated_Image_mqm0dgmqm0dgmqm0 (6).png" "$ASSETS_DIR/btn-2-steam-split.png"
cp "$TMP_DIR/aiagnt/Gemini_Generated_Image_mqm0dgmqm0dgmqm0 (5).png" "$ASSETS_DIR/btn-3-suno5s.png"
cp "$TMP_DIR/aiagnt/Gemini_Generated_Image_mqm0dgmqm0dgmqm0 (4).png" "$ASSETS_DIR/btn-4-title-gen.png"
cp "$TMP_DIR/aiagnt/Gemini_Generated_Image_mqm0dgmqm0dgmqm0 (3).png" "$ASSETS_DIR/btn-5-bg-remove.png"
cp "$TMP_DIR/aiagnt/Gemini_Generated_Image_mqm0dgmqm0dgmqm0 (2).png" "$ASSETS_DIR/btn-6-yt-cover.png"
cp "$TMP_DIR/aiagnt/Gemini_Generated_Image_mqm0dgmqm0dgmqm0 (1).png" "$ASSETS_DIR/btn-7-4k-render.png"
cp "$TMP_DIR/aiagnt/Gemini_Generated_Image_mqm0dgmqm0dgmqm0.png"     "$ASSETS_DIR/btn-8-track-split.png"
cp "$TMP_DIR/aiagnt/Gemini_Generated_Image_6y6wma6y6wma6y6w.png"     "$ASSETS_DIR/search-left.png"
cp "$TMP_DIR/aiagnt/Gemini_Generated_Image_6y6wma6y6wma6y6w (1).png" "$ASSETS_DIR/search-hotkey.png"
cp "$TMP_DIR/aiagnt/Gemini_Generated_Image_8r4xj18r4xj18r4x.png"     "$ASSETS_DIR/orb-fluid.png"
cp "$TMP_DIR/aiagnt/Gemini_Generated_Image_8r4xj18r4xj18r4x (1).png" "$ASSETS_DIR/agent-title.png"
cp "$TMP_DIR/aiagnt/Gemini_Generated_Image_8r4xj18r4xj18r4x (2).png" "$ASSETS_DIR/agent-input-frame.png"

echo "Cropping separated scene layers to their visible bounds..."
python3 "$(dirname "$0")/crop-scene-assets.py" "$ASSETS_DIR"

echo "Done! All 23 non-wallpaper theme layers are ready in $ASSETS_DIR."
echo "Run: cargo run --release"
