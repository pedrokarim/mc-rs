"""Palette de blocs de mc-rs vue par BDS : états typés, hash réseau, syntaxe des commandes.

Lit `crates/mc-rs-server/data/canonical_block_states.nbt` (NBT réseau : longueurs en VarUInt32, entiers en
VarInt32 zigzag, composés racine concaténés ; indice = runtime ID de mc-rs) et calcule pour chaque état le
« network block hash » que BDS utilise quand `block-network-ids-are-hashes=true` (FNV-1a 32 bits du NBT
little-endian `{name, states}` aux clés triées, d'après dragonfly `server/world/network_block_hash.go`).
`check()` compare ces hashes à ceux du dump de BDS d'Allay (`blockStateHash`).

Le dump d'Allay peut dater d'une version antérieure à la palette (1.26.60 pour une palette 1.26.70) :
`dump_entries()` rattache alors chaque état à l'entrée du dump de même hash, ou, à défaut, à celle de l'état
privé des propriétés de voisinage ajoutées depuis (`ADDED_NEIGHBOUR_PROPERTIES`). Un état que le dump d'Allay
ne connaît toujours pas prend l'entrée de même indice du relevé de BDS de CloudburstData (`blocks.json`, rangé
dans l'ordre de `block_palette.nbt`, donc de notre palette), convertie au format d'Allay ; `None` si aucun des
deux ne l'a. Allay reste la source première : sur les 23 908 états communs (1.26.60), les deux relevés ne
diffèrent que par les formes mesurées en contexte chez Cloudburst (portes, bambou, stalactites) et la lumière
filtrée de la glace (3 chez Allay, 1 chez Cloudburst). Le dossier des références se change avec la variable d'environnement
`MCRS_REFERENCE` (défaut : `.reference/` du dépôt).

Usage en module : `from bds_palette import load_palette`. En script : `python scripts/dev/bds_palette.py`
vérifie la palette contre le dump d'Allay.
"""

import json
import os
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
from nbt_codec import encode_little_endian, read_network_roots  # noqa: E402

ROOT = Path(__file__).resolve().parents[2]
PALETTE = ROOT / "crates" / "mc-rs-server" / "data" / "canonical_block_states.nbt"
REFERENCE = Path(os.environ.get("MCRS_REFERENCE", ROOT / ".reference"))
ALLAY_STATES = REFERENCE / "Allay" / "data" / "resources" / "block_states.json"
CLOUDBURST_STATES = REFERENCE / "CloudburstData" / "blocks.json"

# Propriétés de voisinage ajoutées en 1.26.60 sans schéma d'upgrade (developer_notes r26u5/us_1636001,
# r26u6/us_1614728) : connexions du feu et de la plante de chorus, branches de la poudre de redstone. Sans
# effet sur la dureté, les drops ni les liquides.
ADDED_NEIGHBOUR_PROPERTIES = {
    "minecraft:connection_north", "minecraft:connection_east", "minecraft:connection_south",
    "minecraft:connection_west", "minecraft:connection_up", "minecraft:connection_down",
    "redstone_north", "redstone_east", "redstone_south", "redstone_west",
}

def _hash_state(name: str, states: dict) -> int:
    """FNV-1a 32 bits du NBT little-endian {name, states}, clés triées (dragonfly `networkBlockHash`)."""
    if name == "minecraft:unknown":
        return 0xFFFFFFFE

    data = encode_little_endian(("compound", {
        "name": ("string", name),
        "states": ("compound", {key: states[key] for key in sorted(states)}),
    }))
    h = 0x811C9DC5
    for b in data:
        h = ((h ^ b) * 0x01000193) & 0xFFFFFFFF
    return h


def command_block(name: str, states: dict) -> str:
    """Bloc dans la syntaxe des commandes de BDS : `minecraft:wheat ["growth"=7]`. Les octets sont des
    booléens (`true`/`false`), les chaînes entre guillemets."""
    parts = []
    for key in sorted(states):
        kind, value = states[key]
        if kind == "string":
            parts.append(f'"{key}"="{value}"')
        elif kind == "byte":
            parts.append(f'"{key}"={"true" if value else "false"}')
        else:
            parts.append(f'"{key}"={value}')
    return f"{name} [{','.join(parts)}]" if parts else name


def load_palette() -> list[dict]:
    """États de la palette dans l'ordre des runtime IDs : `name`, `states` ({clé: (type, valeur)}),
    `hash` (network block hash de BDS), `command` (syntaxe de commande)."""
    palette = []
    for _, root in read_network_roots(PALETTE.read_bytes()):
        name = root["name"][1]
        states = root["states"][1]
        palette.append({
            "name": name,
            "states": states,
            "hash": _hash_state(name, states),
            "command": command_block(name, states),
        })
    return palette


def _cloudburst_entry(entry: dict) -> dict:
    """Entrée de `blocks.json` de CloudburstData au format du dump d'Allay (`collisionShape`, `shape`)."""
    entry = dict(entry)
    geometry = entry.pop("geometry")
    entry["collisionShape"] = geometry["collision"]["boxes"]
    entry["shape"] = geometry["outline"]["box"]
    entry["source"] = "cloudburst"
    return entry


def dump_entries(palette: list[dict]) -> list[dict | None]:
    """Entrée du relevé de BDS de chaque état de la palette (voir l'en-tête), `None` si absente."""
    allay = json.loads(ALLAY_STATES.read_text(encoding="utf-8"))
    by_hash = {a["blockStateHash"]: a for a in allay}
    cloudburst = json.loads(CLOUDBURST_STATES.read_text(encoding="utf-8")) if CLOUDBURST_STATES.exists() else []
    out = []
    for i, p in enumerate(palette):
        entry = by_hash.get(p["hash"])
        if entry is None:
            reduced = {k: v for k, v in p["states"].items() if k not in ADDED_NEIGHBOUR_PROPERTIES}
            if len(reduced) != len(p["states"]):
                entry = by_hash.get(_hash_state(p["name"], reduced))
        if entry is not None and entry["name"] != p["name"]:
            sys.exit(f"hash {p['hash']} : {p['command']} ≠ {entry['name']} dans le dump d'Allay")
        if entry is None and i < len(cloudburst):
            if cloudburst[i]["blockStateHash"] != p["hash"]:
                sys.exit(f"runtime ID {i} : {p['command']} absent de CloudburstData blocks.json à cet indice")
            entry = _cloudburst_entry(cloudburst[i])
        out.append(entry)
    return out


def check() -> None:
    palette = load_palette()
    entries = dump_entries(palette)
    cloudburst = sum(1 for a in entries if a is not None and a.get("source") == "cloudburst")
    exact = sum(1 for p, a in zip(palette, entries)
                if a is not None and a.get("source") != "cloudburst" and a["blockStateHash"] == p["hash"])
    reduced = len(palette) - exact - cloudburst - sum(1 for a in entries if a is None)
    missing = sorted({p["name"] for p, a in zip(palette, entries) if a is None})
    print(f"{len(palette)} états : {exact} au hash identique dans le dump d'Allay, {reduced} rattachés sans les "
          f"propriétés de voisinage récentes, {cloudburst} pris dans CloudburstData, absents : {missing or 'aucun'}")

if __name__ == "__main__":
    sys.stdout.reconfigure(encoding="utf-8")
    check()
