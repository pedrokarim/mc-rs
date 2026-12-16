"""Tables de butin de BDS (hors blocs), écrites dans `crates/mc-rs-server/data/loot_tables/<catégorie>.json`.

BDS lit ses tables dans les packs `behavior_packs/vanilla_<version>/loot_tables/` ; pour un même chemin, le pack de
la version la plus haute l'emporte. Le premier dossier du chemin est la catégorie (`chests`, `entities`,
`barrels`…), le reste donne la clé : `chests/village/village_armorer.json` devient `minecraft:village/village_armorer`
dans `chests.json`. Une table à la racine (`empty.json`) va dans `root.json`. Les tables de blocs restent à
`build_block_loot.py` et au relevé des drops.

Les tables sont recopiées telles quelles (commentaires `//` retirés) : c'est `loot_table.rs` qui les interprète.

Usage : `python scripts/dev/build_loot_tables.py --bds <dossier de BDS>`.
"""

import argparse
import json
import re
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
OUT = ROOT / "crates" / "mc-rs-server" / "data" / "loot_tables"


def pack_version(path: Path) -> tuple[int, ...]:
    """Version d'un pack `vanilla_1.26.70` ; `vanilla` seul passe en premier."""
    match = re.fullmatch(r"vanilla_([\d.]+)", path.name)
    return tuple(int(p) for p in match.group(1).split(".")) if match else ()


def effective_tables(bds: Path) -> dict[str, Path]:
    """Chemin relatif (sans `.json`) → fichier du pack le plus récent qui l'a."""
    packs = sorted(
        (p for p in (bds / "behavior_packs").glob("vanilla*") if p.is_dir() and (p.name == "vanilla" or pack_version(p))),
        key=pack_version,
    )
    tables = {}
    for pack in packs:
        base = pack / "loot_tables"
        for path in base.rglob("*.json"):
            tables[path.relative_to(base).as_posix().removesuffix(".json")] = path
    return tables


def read_table(path: Path):
    text = path.read_text(encoding="utf-8-sig")
    return json.loads(re.sub(r"^\s*//.*$", "", text, flags=re.M))


def main():
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("--bds", required=True, type=Path, help="dossier de BDS (celui de bedrock_server.exe)")
    args = parser.parse_args()
    categories: dict[str, dict[str, object]] = {}
    for rel, path in sorted(effective_tables(args.bds).items()):
        category, _, rest = rel.partition("/")
        if category == "blocks":
            continue
        if not rest:
            category, rest = "root", rel
        categories.setdefault(category, {})[f"minecraft:{rest}"] = read_table(path)
    for category, tables in sorted(categories.items()):
        path = OUT / f"{category}.json"
        # Ordre des clés du fichier existant gardé, tables nouvelles à la suite : le diff ne montre que les changements.
        old = json.loads(path.read_text(encoding="utf-8")) if path.exists() else {}
        ordered = {k: tables[k] for k in old if k in tables} | {k: v for k, v in tables.items() if k not in old}
        with open(path, "w", encoding="utf-8", newline="\n") as f:
            json.dump(ordered, f, ensure_ascii=False, separators=(",", ":"))
        gone = sorted(set(old) - set(tables))
        print(f"{category}.json : {len(tables)} tables, {len(set(tables) - set(old))} nouvelles" + (f", retirées : {gone}" if gone else ""))


if __name__ == "__main__":
    main()
