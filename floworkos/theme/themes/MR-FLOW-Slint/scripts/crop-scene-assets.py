#!/usr/bin/env python3
import sys
from pathlib import Path

from PIL import Image, ImageChops, ImageFilter

SOURCE_LAYERS = {
    "Gemini_Generated_Image (1).png": "object-desktop.png",
    "Gemini_Generated_Image (1).png": "object-desktop.png",
    "Gemini_Generated_Image (2).png": "object-applications.png",
    "Gemini_Generated_Image (3).png": "object-pictures.png",
    "Gemini_Generated_Image (4).png": "object-audio.png",
    "Gemini_Generated_Image (5).png": "object-videos.png",
    "Gemini_Generated_Image (6).png": "object-downloads.png",
    "Gemini_Generated_Image (8).png": "object-documents.png",
    "Gemini_Generated_Image (9).png": "object-skills.png",
    "Gemini_Generated_Image (10).png": "scene-landscape.png",
    "Gemini_Generated_Image (11).png": "scene-cyan-routes.png",
    "Gemini_Generated_Image (12).png": "scene-gold-routes.png",
    "Gemini_Generated_Image (13).png": "scene-wire-grid.png",
}

SOURCE_SIZE = (3034, 1280)
CANVAS_SIZE = (2560, 1080)
PADDING = 24
ALPHA_THRESHOLD = 8


def create_sticker_glow(image: Image.Image, output_path: Path) -> None:
    alpha = image.getchannel("A")
    silhouette = alpha.point(lambda value: 255 if value >= 24 else 0)
    expanded = silhouette.filter(ImageFilter.MaxFilter(7))

    def tinted_layer(mask: Image.Image, color: tuple[int, int, int], strength: int) -> Image.Image:
        layer_alpha = mask.point(lambda value: value * strength // 255)
        layer = Image.new("RGBA", image.size, (*color, 0))
        layer.putalpha(layer_alpha)
        return layer

    outline = ImageChops.subtract(expanded, silhouette)
    glow_mask = outline.filter(ImageFilter.GaussianBlur(12))
    shadow_mask = outline.filter(ImageFilter.GaussianBlur(7))
    shadow_offset = Image.new("L", image.size)
    shadow_offset.paste(shadow_mask, (0, 3))

    glow = tinted_layer(glow_mask, (103, 116, 194), 46)
    shadow = tinted_layer(shadow_offset, (18, 24, 56), 42)
    sticker_edge = tinted_layer(outline.filter(ImageFilter.GaussianBlur(2)), (159, 174, 225), 30)
    result = Image.new("RGBA", image.size)
    result.alpha_composite(shadow)
    result.alpha_composite(glow)
    result.alpha_composite(sticker_edge)

    output_path.parent.mkdir(parents=True, exist_ok=True)
    result.save(output_path, format="PNG", optimize=True)


def generate_sticker_glows(assets_dir: Path) -> None:
    object_layers = sorted(assets_dir.glob("object-*.png"))
    if not object_layers:
        raise FileNotFoundError(f"No object scene layers found in {assets_dir}")

    for layer_path in object_layers:
        image = Image.open(layer_path).convert("RGBA")
        output_path = assets_dir / "sticker-glows" / layer_path.name
        create_sticker_glow(image, output_path)
        print(f"{output_path.relative_to(assets_dir)}: {output_path.stat().st_size:,} bytes")


def crop_layers(source_dir: Path, output_dir: Path) -> None:
    missing = [name for name in SOURCE_LAYERS if not (source_dir / name).is_file()]
    if missing:
        raise FileNotFoundError(
            f"Missing {len(missing)} source layer(s) in {source_dir}: "
            + ", ".join(missing)
        )

    output_dir.mkdir(parents=True, exist_ok=True)
    scale_x = CANVAS_SIZE[0] / SOURCE_SIZE[0]
    scale_y = CANVAS_SIZE[1] / SOURCE_SIZE[1]

    for source_name, output_name in SOURCE_LAYERS.items():
        crop_layer(
            source_dir / source_name,
            output_dir / output_name,
            scale_x=scale_x,
            scale_y=scale_y,
        )


def crop_layer(
    source_path: Path,
    output_path: Path,
    *,
    scale_x: float = CANVAS_SIZE[0] / SOURCE_SIZE[0],
    scale_y: float = CANVAS_SIZE[1] / SOURCE_SIZE[1],
) -> tuple[float, float, int, int]:
    image = Image.open(source_path).convert("RGBA")
    if image.size != SOURCE_SIZE:
        raise ValueError(
            f"Expected {source_path} to be {SOURCE_SIZE[0]}x{SOURCE_SIZE[1]}, "
            f"got {image.width}x{image.height}"
        )

    visible = image.getchannel("A").point(
        lambda alpha: 255 if alpha >= ALPHA_THRESHOLD else 0
    )
    bounds = visible.getbbox()
    if bounds is None:
        raise ValueError(f"Layer is fully transparent: {source_path}")

    left = max(0, bounds[0] - PADDING)
    top = max(0, bounds[1] - PADDING)
    right = min(image.width, bounds[2] + PADDING)
    bottom = min(image.height, bounds[3] + PADDING)
    cropped = image.crop((left, top, right, bottom))
    output_size = (
        max(1, round(cropped.width * scale_x)),
        max(1, round(cropped.height * scale_y)),
    )
    resized = cropped.resize(output_size, Image.Resampling.LANCZOS)
    output_path.parent.mkdir(parents=True, exist_ok=True)
    resized.save(output_path, format="PNG", optimize=True)
    if output_path.name.startswith("object-"):
        create_sticker_glow(
            resized,
            output_path.parent / "sticker-glows" / output_path.name,
        )

    position = (round(left * scale_x, 2), round(top * scale_y, 2))
    dimensions = (output_size[0], output_size[1])
    print(
        f"{output_path.name}: x={position[0]} y={position[1]} "
        f"size={dimensions[0]}x{dimensions[1]} "
        f"({output_path.stat().st_size:,} bytes)"
    )
    return position[0], position[1], dimensions[0], dimensions[1]


if __name__ == "__main__":
    assets_dir = Path(__file__).resolve().parents[1] / "assets" / "scene-layers"
    if len(sys.argv) == 2 and sys.argv[1] == "--generate-sticker-glows":
        generate_sticker_glows(assets_dir)
    elif len(sys.argv) == 3 and sys.argv[1] in ("--games", "--screenshot"):
        layer = "object-games.png" if sys.argv[1] == "--games" else "object-screenshots.png"
        crop_layer(
            Path(sys.argv[2]).expanduser(),
            assets_dir / layer,
        )
    elif len(sys.argv) in (1, 3):
        source_dir = (
            Path(sys.argv[1]).expanduser()
            if len(sys.argv) == 3
            else Path.home() / "Downloads" / "asst"
        )
        output_dir = (
            Path(sys.argv[2]).expanduser()
            if len(sys.argv) == 3
            else assets_dir
        )
        crop_layers(source_dir, output_dir)
    else:
        raise SystemExit(
            "Usage: crop-scene-assets.py [source-directory output-directory] "
            "| --games source-image | --screenshot source-image "
            "| --generate-sticker-glows"
        )
