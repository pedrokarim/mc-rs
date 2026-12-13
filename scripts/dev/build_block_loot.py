"""Tables de butin du pack vanilla de BDS pour les blocs que le relevé des drops ne couvre pas.

`setblock` refuse les doubles dalles data-driven (béton, laine, calcite, glace compactée, neige) : `bds-capture
drops` ne peut pas les poser et `data/block_drops_bds.json` n'a pas de table pour elles. Leur butin est écrit dans
le pack vanilla de BDS, `behavior_packs/vanilla_<version>/loot_tables/blocks/<nom>.json` (le pack de la version
la plus haute l'emporte). Ce script lit ces tables pour chaque nom de la palette sans table relevée et écrit
`crates/mc-rs-server/data/block_loot_tables.json` : {nom du bloc: [{item, count}]}.

Seule la forme simple est acceptée (un tirage, une entrée `item`, `set_count` constant, `explosion_decay`) ; toute
autre forme arrête le script, pour qu'une table nouvelle ne soit pas lue de travers.

Usage : `python scripts/dev/build_block_loot.py --bds <dossier de BDS>`.
"""

import argparse
import json
import re
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
from bds_palette import load_palette  # noqa: E402

ROOT = Path(__file__).resolve().parents[2]
DATA = ROOT / "crates" / "mc-rs-server" / "data"


def pack_version(path: Path) -> tuple[int, ...]:
    """Version d'un pack `vanilla_1.26.70` ; `vanilla` seul passe en premier."""
    match = re.fullmatch(r"vanilla_([\d.]+)", path.name)
    return tuple(int(p) for p in match.group(1).split(".")) if match else ()


def block_tables(bds: Path) -> dict[str, Path]:
    """Table de chaque bloc, prise dans le pack vanilla le plus récent qui l'a."""
    packs = sorted(
        (p for p in (bds / "behavior_packs").glob("vanilla*") if p.is_dir()),
        key=pack_version,
    )
    tables = {}
    for pack in packs:
        for table in (pack / "loot_tables" / "blocks").glob("*.json"):
            tables[table.stem] = table
    return tables


def read_table(path: Path) -> list[dict]:
    """Objets d'une table simple ; `ValueError` pour toute autre forme."""
    data = json.loads(path.read_text(encoding="utf-8"))
    items = []
    for pool in data["pools"]:
        if pool.get("rolls") != 1 or len(pool["entries"]) != 1 or set(pool) - {"rolls", "entries"}:
            raise ValueError(f"{path} : tirage non pris en charge")
        entry = pool["entries"][0]
        if entry.get("type") != "item" or set(entry) - {"type", "name", "functions"}:
            raise ValueError(f"{path} : entrée non prise en charge")
        count = 1
        for function in entry.get("functions", []):
            if function["function"] == "set_count" and isinstance(function["count"], int):
                count = function["count"]
            elif function["function"] != "explosion_decay":
                raise ValueError(f"{path} : fonction {function['function']} non prise en charge")
        items.append({"item": entry["name"], "count": count})
    return items


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("--bds", required=True, type=Path, help="dossier de BDS (bedrock_server.exe)")
    args = parser.parse_args()

    palette = load_palette()
    drops = json.loads((DATA / "block_drops_bds.json").read_text(encoding="utf-8"))
    unsurveyed = sorted({
        entry["name"] for entry, table in zip(palette, drops["states"]) if table < 0
    })
    tables = block_tables(args.bds)
    out = {}
    for name in unsurveyed:
        table = tables.get(name.removeprefix("minecraft:"))
        if table is not None:
            out[name] = read_table(table)
    path = DATA / "block_loot_tables.json"
    path.write_text(json.dumps(out, indent=1, sort_keys=True) + "\n", encoding="utf-8", newline="\n")
    print(f"{len(out)} tables pour {len(unsurveyed)} noms sans relevé : {path}")


if __name__ == "__main__":
    main()
