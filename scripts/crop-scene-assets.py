#!/usr/bin/env python3
import sys
from pathlib import Path

from PIL import Image


def crop_scene_layers(assets_dir: Path) -> None:
    output_dir = assets_dir / "scene-cropped"
    output_dir.mkdir(parents=True, exist_ok=True)

    sources = sorted(assets_dir.glob("scene-*.png"))
    if not sources:
        raise FileNotFoundError(f"No separated scene PNGs found in {assets_dir}")

    for source in sources:
        image = Image.open(source).convert("RGBA")
        alpha = image.getchannel("A")
        visible = alpha.point(lambda value: 255 if value >= 16 else 0)
        bounds = visible.getbbox()
        if bounds is None:
            raise ValueError(f"Scene layer is fully transparent: {source}")

        padding = 24
        left = max(0, bounds[0] - padding)
        top = max(0, bounds[1] - padding)
        right = min(image.width, bounds[2] + padding)
        bottom = min(image.height, bounds[3] + padding)
        image.crop((left, top, right, bottom)).save(output_dir / source.name, optimize=True)


if __name__ == "__main__":
    assets = Path(sys.argv[1]) if len(sys.argv) > 1 else Path(__file__).resolve().parents[1] / "assets"
    crop_scene_layers(assets)
