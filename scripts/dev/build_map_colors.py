"""Construit `crates/mc-rs-server/data/map_colors.json` : couleur de chaque état de la palette sur une carte, et
teintes des plantes et de l'eau par biome.

Sources : le champ `mapColor` (couleur RGBA) et `tintMethod` (teinte appliquée) du dump de BDS d'Allay, complété
par `.reference/CloudburstData/blocks.json` (`bds_palette.dump_entries`) ; les biomes (`temperature`, `downfall`,
`mapWaterColor`) de `.reference/CloudburstData/biome_definitions.json` ; les palettes d'herbe et de feuillage
d'Allay (`data/resources/colormap/*.png`). Les teintes suivent Allay `ItemFilledMapBaseComponentImpl::getPlantColor` :
couleurs fixes du bouleau, des conifères, des marais, de la forêt noire, des badlands, de la cerisaie et du jardin
pâle, sinon le pixel de la palette choisi par la température et l'humidité.

Format : `colors`, les couples distincts `[argb, teinte]` (le premier est transparent) ; `state_colors`,
intervalles `[premier, dernier, indice]` de runtime IDs (inclus), couleur transparente par défaut ; `biomes`,
`{nom: {grass, foliage, dry_foliage, water}}` en ARGB ; `birch_foliage` et `evergreen_foliage`.

Usage :
    python scripts/dev/build_map_colors.py
"""

import json
import sys
from pathlib import Path

from PIL import Image

sys.path.insert(0, str(Path(__file__).resolve().parent))
import bds_palette  # noqa: E402

ROOT = Path(__file__).resolve().parents[2]
REFERENCE = ROOT / ".reference"
BIOMES = REFERENCE / "CloudburstData" / "biome_definitions.json"
COLORMAPS = REFERENCE / "Allay" / "data" / "resources" / "colormap"
OUT = ROOT / "crates" / "mc-rs-server" / "data" / "map_colors.json"

# Allay `ItemFilledMapBaseComponentImpl`, couleurs fixes.
BIRCH_FOLIAGE = 0x80A755
EVERGREEN_FOLIAGE = 0x619961
DRY_FOLIAGE_SPECIAL_A = 0x7B5334
DRY_FOLIAGE_SPECIAL_B = 0xA0A69C
SWAMP_FOLIAGE = 0x6A7039
SWAMP_GRASS = 0x6A7039
MANGROVE_SWAMP_FOLIAGE = 0x8DB127
ROOFED_FOREST_GRASS = 0x507A32
MESA_GRASS = 0x90814D
MESA_FOLIAGE = 0x9E814D
CHERRY_GROVE_PLANT = 0xB6DB61
PALE_GARDEN_PLANT = 0x878D76

SWAMPS = {"minecraft:swampland", "minecraft:swampland_mutated", "minecraft:mangrove_swamp"}
ROOFED_FORESTS = {"minecraft:roofed_forest", "minecraft:roofed_forest_mutated"}
MESAS = {
    "minecraft:mesa",
    "minecraft:mesa_bryce",
    "minecraft:mesa_plateau",
    "minecraft:mesa_plateau_mutated",
    "minecraft:mesa_plateau_stone",
    "minecraft:mesa_plateau_stone_mutated",
}


def opaque(rgb: int) -> int:
    return 0xFF000000 | (rgb & 0xFFFFFF)


def rgba_to_argb(hex_rgba: str) -> int:
    """`#rrggbbaa` en entier ARGB."""
    value = int(hex_rgba.lstrip("#"), 16)
    return ((value & 0xFF) << 24) | (value >> 8)


def sample(colormap: Image.Image, temperature: float, downfall: float) -> int:
    """Allay : température et humidité bornées à [0, 1], humidité multipliée par la température, axes inversés."""
    t = min(max(temperature, 0.0), 1.0)
    d = min(max(downfall, 0.0), 1.0) * t
    r, g, b = colormap.getpixel((int((1 - t) * 255), int((1 - d) * 255)))[:3]
    return opaque((r << 16) | (g << 8) | b)


def biome_tints(name: str, biome: dict, maps: dict) -> dict:
    t, d = biome["temperature"], biome["downfall"]
    grass = sample(maps["grass"], t, d)
    foliage = sample(maps["foliage"], t, d)
    dry = sample(maps["dry_foliage"], t, d)
    if name in SWAMPS:
        grass, dry = opaque(SWAMP_GRASS), opaque(DRY_FOLIAGE_SPECIAL_A)
        foliage = opaque(MANGROVE_SWAMP_FOLIAGE if name == "minecraft:mangrove_swamp" else SWAMP_FOLIAGE)
    elif name in ROOFED_FORESTS:
        grass, dry = opaque(ROOFED_FOREST_GRASS), opaque(DRY_FOLIAGE_SPECIAL_A)
    elif name in MESAS:
        grass, foliage, dry = opaque(MESA_GRASS), opaque(MESA_FOLIAGE), opaque(MESA_FOLIAGE)
    elif name == "minecraft:cherry_grove":
        grass = foliage = dry = opaque(CHERRY_GROVE_PLANT)
    elif name == "minecraft:pale_garden":
        grass = foliage = opaque(PALE_GARDEN_PLANT)
        dry = opaque(DRY_FOLIAGE_SPECIAL_B)
    water = biome["mapWaterColor"]
    return {
        "grass": grass,
        "foliage": foliage,
        "dry_foliage": dry,
        "water": opaque((water["red"] << 16) | (water["green"] << 8) | water["blue"]),
    }


def main() -> None:
    sys.stdout.reconfigure(encoding="utf-8")
    palette = bds_palette.load_palette()
    entries = bds_palette.dump_entries(palette)
    missing = sorted({p["name"] for p, a in zip(palette, entries) if a is None})
    if missing:
        sys.exit(f"absents du dump d'Allay et de CloudburstData blocks.json : {missing}")

    colors: list[list] = [[0, "None"]]
    index: dict[tuple, int] = {(0, "None"): 0}
    state_colors: list[list[int]] = []
    for i, entry in enumerate(entries):
        key = (rgba_to_argb(entry["mapColor"]), entry["tintMethod"])
        if key[0] >> 24 == 0 and key[1] == "None":
            key = (0, "None")
        if key not in index:
            index[key] = len(colors)
            colors.append(list(key))
        color = index[key]
        if color == 0:
            continue
        if state_colors and state_colors[-1][1] == i - 1 and state_colors[-1][2] == color:
            state_colors[-1][1] = i
        else:
            state_colors.append([i, i, color])

    maps = {name: Image.open(COLORMAPS / f"{name}.png").convert("RGB") for name in ("grass", "foliage", "dry_foliage")}
    biomes = json.loads(BIOMES.read_text(encoding="utf-8"))
    data = {
        "source": "BDS, dump d'Allay complété par CloudburstData (blocks.json, biome_definitions.json), palettes "
        "d'Allay, scripts/dev/build_map_colors.py",
        "state_count": len(palette),
        "colors": colors,
        "state_colors": state_colors,
        "birch_foliage": opaque(BIRCH_FOLIAGE),
        "evergreen_foliage": opaque(EVERGREEN_FOLIAGE),
        "biomes": {name: biome_tints(name, b, maps) for name, b in sorted(biomes.items())},
    }
    OUT.write_text(json.dumps(data, separators=(",", ":")) + "\n", encoding="utf-8")
    print(f"{OUT.relative_to(ROOT)} : {len(colors)} couleurs, {len(state_colors)} intervalles, {len(biomes)} biomes")


if __name__ == "__main__":
    main()
