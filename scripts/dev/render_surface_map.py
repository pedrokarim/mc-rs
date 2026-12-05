"""Cartes vues du dessus de l'Overworld, pour comparer la génération de mc-rs à celle de BDS et illustrer la
documentation publique (docs/img/).

Surface d'un monde de BDS (LevelDB) : bloc le plus haut qui n'est pas de l'air ni de l'eau, sa hauteur, la
profondeur d'eau au-dessus et le biome, colonne par colonne. Même format que le test ignoré
`chunk_cache::tests::dump_surface_map` de mc-rs, qui écrit la surface générée par mc-rs. Lit la base avec
`amulet-leveldb` et `amulet-nbt` (lecture des sous-chunks : `dimension_blocks.py`). Travailler sur une COPIE de
la base : l'ouvrir pendant que BDS tourne peut l'abîmer.

Usage :
    python scripts/dev/render_surface_map.py bds -- <db> <cx1,cz1,cx2,cz2> <surface.json>
    (le « -- » laisse passer une première coordonnée négative)
    python scripts/dev/render_surface_map.py render <surface.json> <carte.png> [--scale 2]
    python scripts/dev/render_surface_map.py compare <bds.json> <mcrs.json>

Pour mc-rs :
    MCRS_DUMP_SEED=<graine> MCRS_DUMP_RECT="cx1,cz1,cx2,cz2" MCRS_DUMP_OUT=<surface.json> \\
        cargo test -p mc-rs-server dump_surface_map -- --ignored
Pour BDS, faire d'abord générer la zone : scripts/dev/bds_load_area.py.

Les couleurs sont celles des cartes du jeu, à peu près : un bloc, une couleur, l'herbe et les feuilles teintées
par le biome, l'eau plus sombre quand elle est profonde, et un relief ombré comme sur une carte en jeu (plus clair
quand le terrain monte vers le sud, plus sombre quand il descend).
"""

import argparse
import json
import struct
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import dimension_blocks  # noqa: E402

ROOT = Path(__file__).resolve().parents[2]
BIOMES = ROOT / "crates" / "mc-rs-server" / "data" / "biomes.json"

# Couleurs des blocs vus du dessus. Herbe et feuilles : couleur de base, teintée ensuite par le biome.
COLORS = {
    "grass_block": (127, 178, 56), "short_grass": (127, 178, 56), "tall_grass": (127, 178, 56), "fern": (110, 160, 60),
    "large_fern": (110, 160, 60), "dirt": (134, 96, 67), "coarse_dirt": (119, 85, 59), "rooted_dirt": (144, 108, 76),
    "podzol": (106, 68, 24), "mycelium": (111, 98, 101), "mud": (60, 57, 61), "moss_block": (89, 110, 45),
    "sand": (219, 211, 160), "sandstone": (216, 203, 155), "red_sand": (190, 102, 33), "red_sandstone": (186, 99, 29),
    "gravel": (136, 126, 126), "clay": (160, 166, 179), "stone": (125, 125, 125), "andesite": (136, 136, 137),
    "diorite": (188, 188, 188), "granite": (149, 103, 86), "tuff": (108, 109, 102), "calcite": (223, 224, 220),
    "deepslate": (80, 80, 82), "cobblestone": (122, 122, 122), "mossy_cobblestone": (110, 118, 94),
    "snow": (249, 254, 254), "snow_layer": (249, 254, 254), "powder_snow": (248, 253, 253), "ice": (145, 183, 253),
    "packed_ice": (141, 180, 250), "blue_ice": (116, 167, 253), "terracotta": (152, 94, 67),
    "orange_terracotta": (161, 83, 37), "yellow_terracotta": (186, 133, 35), "red_terracotta": (143, 61, 46),
    "white_terracotta": (209, 178, 161), "light_gray_terracotta": (135, 107, 98), "brown_terracotta": (77, 51, 35),
    "lava": (207, 92, 15), "magma": (142, 63, 31), "obsidian": (21, 18, 30), "bedrock": (85, 85, 85),
    "oak_log": (102, 81, 50), "spruce_log": (58, 37, 16), "birch_log": (216, 215, 210), "jungle_log": (85, 67, 25),
    "acacia_log": (103, 96, 86), "dark_oak_log": (60, 46, 26), "mangrove_log": (84, 66, 36), "cherry_log": (54, 33, 44),
    "pumpkin": (198, 118, 24), "melon_block": (111, 144, 30), "cactus": (85, 127, 43), "sugar_cane": (148, 192, 101),
    "seagrass": (40, 120, 60), "kelp": (56, 120, 40), "lily_pad": (32, 128, 48), "waterlily": (32, 128, 48),
    "pointed_dripstone": (134, 107, 92), "dripstone_block": (134, 107, 92), "mud_bricks": (137, 103, 79),
    "pale_moss_block": (106, 112, 104), "pale_oak_log": (90, 80, 75), "bamboo": (93, 144, 19),
    "vine": (60, 120, 30), "leaf_litter": (150, 110, 60), "bush": (90, 150, 50), "firefly_bush": (90, 140, 50),
    "glow_lichen": (112, 130, 120), "reeds": (148, 192, 101), "poppy": (190, 40, 40), "rose_bush": (180, 50, 50),
    "dandelion": (230, 210, 40), "cornflower": (70, 90, 200), "azure_bluet": (220, 220, 220),
    "oxeye_daisy": (225, 225, 210), "lilac": (190, 140, 200), "peony": (230, 170, 200), "sunflower": (240, 200, 40),
    "sulfur": (220, 210, 90), "sulfur_spike": (200, 190, 80), "cinnabar": (170, 60, 50),
    "brown_mushroom_block": (149, 111, 81), "red_mushroom_block": (200, 46, 45), "mushroom_stem": (203, 196, 185),
}
LEAVES = {
    "oak_leaves": (72, 181, 24), "jungle_leaves": (72, 181, 24), "acacia_leaves": (72, 181, 24),
    "dark_oak_leaves": (72, 181, 24), "mangrove_leaves": (72, 181, 24), "spruce_leaves": (97, 153, 97),
    "birch_leaves": (128, 167, 85), "cherry_leaves": (240, 180, 208), "azalea_leaves": (98, 128, 44),
    "azalea_leaves_flowered": (120, 130, 70), "pale_oak_leaves": (140, 150, 135),
}
WATER = (63, 118, 228)
UNKNOWN = (143, 143, 143)
MISSING = (24, 24, 27)


def load_biomes():
    """Identifiant de biome -> (température, humidité), pour teinter herbe et feuilles."""
    data = json.loads(BIOMES.read_text(encoding="utf-8"))
    return {b["id"]: (b.get("temperature", 0.8), b.get("downfall", 0.4)) for b in data.values() if "id" in b}


def grass_tint(temperature: float, downfall: float):
    """Teinte de l'herbe d'après la palette du jeu, approchée par un mélange sec / humide."""
    t = max(0.0, min(1.0, temperature))
    d = max(0.0, min(1.0, downfall)) * t
    dry, lush, cold = (191, 183, 85), (71, 205, 51), (128, 180, 151)
    mix = [dry[i] + (lush[i] - dry[i]) * d for i in range(3)]
    if temperature < 0.3:
        mix = [mix[i] + (cold[i] - mix[i]) * 0.6 for i in range(3)]
    return tuple(mix)


def block_color(name: str, biome: int, biomes) -> tuple:
    base = name.split("[")[0]
    if base in LEAVES:
        color = LEAVES[base]
        if base in ("oak_leaves", "jungle_leaves", "acacia_leaves", "dark_oak_leaves", "mangrove_leaves"):
            tint = grass_tint(*biomes.get(biome, (0.8, 0.4)))
            color = tuple(c * 0.55 + t * 0.45 * 0.8 for c, t in zip(color, tint))
        return color
    if base in ("grass_block", "short_grass", "tall_grass", "fern", "large_fern"):
        return grass_tint(*biomes.get(biome, (0.8, 0.4)))
    if base in COLORS:
        return COLORS[base]
    for suffix, color in (("_log", (102, 81, 50)), ("_planks", (162, 130, 78)), ("_wool", (220, 220, 220)),
                          ("_ore", (125, 125, 125)), ("_flower", (127, 178, 56)), ("_sapling", (127, 178, 56))):
        if base.endswith(suffix):
            return color
    return UNKNOWN


# ── Surface d'un monde de BDS ───────────────────────────────────────────────────────────────────────────────


def bds_surface(db_path: str, rect, out: str) -> None:
    from leveldb import LevelDB

    cx1, cz1, cx2, cz2 = rect
    width, height = (cx2 - cx1 + 1) * 16, (cz2 - cz1 + 1) * 16
    palette: list[str] = []
    index: dict[str, int] = {}
    top = [0] * (width * height)
    # None : colonne absente de la base (chunk que BDS n'a pas enregistré).
    ys = [None] * (width * height)
    water = [0] * (width * height)
    biome = [0] * (width * height)
    missing = 0
    db = LevelDB(db_path, create_if_missing=False)
    for cz in range(cz1, cz2 + 1):
        for cx in range(cx1, cx2 + 1):
            base = dimension_blocks.chunk_key(cx, cz, 0)
            sections = {}
            for section in range(-4, 20):
                try:
                    data = db.get(base + bytes([dimension_blocks.SUB_CHUNK_PREFIX, section & 0xFF]))
                except KeyError:
                    continue
                version, layers = data[0], data[1]
                pos = 3 if version == 9 else 2
                if layers:
                    sections[section] = dimension_blocks.read_storage(data, pos, False)[0]
            if not sections:
                missing += 1
                continue
            try:
                biome_sections = dimension_blocks.read_biomes(db.get(base + bytes([dimension_blocks.DATA_3D])), 24)
            except KeyError:
                biome_sections = []
            for x in range(16):
                for z in range(16):
                    depth = 0
                    found, found_y = "air", -64
                    for section in sorted(sections, reverse=True):
                        blocks = sections[section]
                        done = False
                        for ly in range(15, -1, -1):
                            name = blocks[(x << 8) | (z << 4) | ly]
                            # Verre et barrières posés en hauteur par les bancs de test (cage du bot) : ignorés.
                            if name == "air" or (section >= 16 and name in ("glass", "barrier")):
                                continue
                            if name in ("water", "flowing_water"):
                                depth += 1
                                continue
                            found, found_y, done = name, section * 16 + ly, True
                            break
                        if done:
                            break
                    i = ((cz - cz1) * 16 + z) * width + (cx - cx1) * 16 + x
                    if found not in index:
                        index[found] = len(palette)
                        palette.append(found)
                    top[i], ys[i], water[i] = index[found], found_y, depth
                    k = (found_y + depth + 64) >> 4
                    if 0 <= k < len(biome_sections):
                        biome[i] = biome_sections[k][(x << 8) | (z << 4) | 8]
    Path(out).write_text(json.dumps({"x0": cx1 * 16, "z0": cz1 * 16, "width": width, "height": height,
                                     "palette": palette, "top": top, "y": ys, "water": water, "biome": biome}),
                         encoding="utf-8")
    print(f"{width} x {height} colonnes écrites dans {out}" + (f" ; {missing} chunks absents de la base" if missing else ""))


# ── Rendu ────────────────────────────────────────────────────────────────────────────────────────────────────


def render(surface_path: str, out: str, scale: int) -> None:
    from PIL import Image

    s = json.loads(Path(surface_path).read_text(encoding="utf-8"))
    w, h = s["width"], s["height"]
    biomes = load_biomes()
    image = Image.new("RGB", (w, h))
    pixels = image.load()
    unknown = {}
    for z in range(h):
        for x in range(w):
            i = z * w + x
            name = s["palette"][s["top"][i]]
            depth = s["water"][i]
            if depth > 0:
                # Eau : plus sombre avec la profondeur, le fond transparaît dans les hauts-fonds.
                ground = block_color(name, s["biome"][i], biomes)
                k = min(depth, 12) / 12
                mix = 0.35 * (1 - k)
                color = tuple(WATER[c] * (1 - mix) * (1 - 0.35 * k) + ground[c] * mix for c in range(3))
            else:
                color = block_color(name, s["biome"][i], biomes)
                if color == UNKNOWN:
                    unknown[name] = unknown.get(name, 0) + 1
                north = s["y"][i - w] if z > 0 and s["y"][i - w] is not None else s["y"][i]
                dy = (s["y"][i] or 0) - (north or 0)
                factor = 1.0 if dy == 0 else (1.12 if dy > 0 else 0.84)
                color = tuple(c * factor for c in color)
            pixels[x, z] = tuple(max(0, min(255, int(c))) for c in color)
            if s["y"][i] is None:
                pixels[x, z] = MISSING
    if scale > 1:
        image = image.resize((w * scale, h * scale), Image.NEAREST)
    image.save(out, optimize=True)
    print(f"{out} : {w * scale} x {h * scale}")
    if unknown:
        print("Blocs sans couleur :", ", ".join(f"{k} ({v})" for k, v in sorted(unknown.items(), key=lambda kv: -kv[1])[:20]))


def compare(a_path: str, b_path: str) -> None:
    a = json.loads(Path(a_path).read_text(encoding="utf-8"))
    b = json.loads(Path(b_path).read_text(encoding="utf-8"))
    assert (a["x0"], a["z0"], a["width"], a["height"]) == (b["x0"], b["z0"], b["width"], b["height"]), "zones différentes"
    cols = [i for i in range(a["width"] * a["height"]) if a["y"][i] is not None and b["y"][i] is not None]
    n = len(cols)
    same_top = sum(a["palette"][a["top"][i]] == b["palette"][b["top"][i]] for i in cols)
    same_y = sum(a["y"][i] == b["y"][i] for i in cols)
    near_y = sum(abs(a["y"][i] - b["y"][i]) <= 1 for i in cols)
    same_biome = sum(a["biome"][i] == b["biome"][i] for i in cols)
    same_water = sum((a["water"][i] > 0) == (b["water"][i] > 0) for i in cols)
    pct = lambda v: f"{100 * v / n:.2f} %"
    print(f"{n} colonnes présentes des deux côtés sur {a['width'] * a['height']}")
    print(f"bloc de surface identique : {pct(same_top)}")
    print(f"hauteur identique : {pct(same_y)} ; à un bloc près : {pct(near_y)}")
    print(f"biome identique : {pct(same_biome)}")
    print(f"eau ou terre identique : {pct(same_water)}")
    # Le sol seul : arbres, plantes et neige posés par les features suivent un aléa propre à mc-rs.
    ground = [i for i in cols if is_ground(a["palette"][a["top"][i]]) and is_ground(b["palette"][b["top"][i]])]
    if ground:
        g = len(ground)
        same = sum(a["y"][i] == b["y"][i] for i in ground)
        near = sum(abs(a["y"][i] - b["y"][i]) <= 1 for i in ground)
        top = sum(a["palette"][a["top"][i]] == b["palette"][b["top"][i]] for i in ground)
        print(f"sol nu des deux côtés ({g} colonnes) : hauteur identique {100 * same / g:.2f} %, "
              f"à un bloc près {100 * near / g:.2f} %, bloc identique {100 * top / g:.2f} %")


def is_ground(name: str) -> bool:
    """Bloc de terrain, par opposition à ce que posent les features (arbres, plantes, neige)."""
    base = name.split("[")[0]
    plant = ("_leaves", "_log", "_flower", "_sapling", "_mushroom", "_tulip", "grass", "fern", "bush", "poppy",
             "dandelion", "cornflower", "bluet", "daisy", "orchid", "allium", "lily", "vine", "reeds", "cane",
             "kelp", "seagrass", "snow_layer", "cactus", "pumpkin", "melon", "bamboo", "lichen", "berry", "petals")
    return base == "grass_block" or not any(p in base for p in plant)


def main() -> None:
    parser = argparse.ArgumentParser()
    sub = parser.add_subparsers(dest="cmd", required=True)
    p = sub.add_parser("bds")
    p.add_argument("db")
    p.add_argument("rect")
    p.add_argument("out")
    p = sub.add_parser("render")
    p.add_argument("surface")
    p.add_argument("out")
    p.add_argument("--scale", type=int, default=2)
    p = sub.add_parser("compare")
    p.add_argument("a")
    p.add_argument("b")
    args = parser.parse_args()
    if args.cmd == "bds":
        bds_surface(args.db, [int(v) for v in args.rect.split(",")], args.out)
    elif args.cmd == "render":
        render(args.surface, args.out, args.scale)
    else:
        compare(args.a, args.b)


if __name__ == "__main__":
    main()
