"""Données de jeu de mc-rs reprises de BDS et de CloudburstData, quand dragonfly n'a pas encore publié la version.

Sous-commandes (sortie par défaut dans `crates/mc-rs-server/data/`, `--out` pour écrire ailleurs) :

    palette     <block_palette.nbt de CloudburstData>       -> canonical_block_states.nbt
    data-driven <data_driven_blocks.nbt de CloudburstData>  -> data_driven_blocks.nbt
    items       <s2c.typed.jsonl d'une capture de BDS>      -> vanilla_items.nbt
    creative    <s2c.typed.jsonl d'une capture de BDS>      -> creative_items.nbt

Formats écrits : ceux de dragonfly, que lisent `item_registry.rs`, `creative_content.rs` et le registre de blocs.
La palette garde l'ordre de CloudburstData, qui est celui des runtime IDs. `creative` lit les états de blocs
dans la palette de mc-rs (`--palette` pour en donner une autre) : la palette doit donc être importée d'abord.

Contrôle avant usage : appliquées aux données de la version précédente (CloudburstData de 1.26.60, capture de
BDS 1.26.66.1), les conversions redonnent nos fichiers 1.26.60 de dragonfly octet pour octet, sauf deux écarts
connus. Le créatif garde l'état de bloc vide que BDS envoie pour la terre cuite cyan, et dragonfly l'omet. Les
définitions data-driven sont les mêmes, mais l'ordre des clés de certains composés diffère. Méthode :
`dev-docs/42-PROTOCOL-2259.md` § 3.
"""

import argparse
import gzip
import json
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import bds_palette  # noqa: E402
from nbt_codec import (  # noqa: E402
    TAGS,
    BigEndianReader,
    encode_little_endian,
    encode_network,
)

DATA = Path(__file__).resolve().parents[2] / "crates" / "mc-rs-server" / "data"


def read_cloudburst(path: Path) -> tuple:
    """Racine d'un fichier NBT de CloudburstData (big-endian, compressé en gzip)."""
    return BigEndianReader(gzip.decompress(path.read_bytes())).root()[1]


def import_palette(source: Path) -> bytes:
    """Un composé `{name, states, version}` par état, concaténés, en NBT réseau."""
    blocks = read_cloudburst(source)[1]["blocks"][1][1]
    out = bytearray()
    for _, block in blocks:
        out += encode_network(("compound", {key: block[key] for key in ("name", "states", "version")}))
    return bytes(out)


def import_data_driven(source: Path) -> bytes:
    """`{blocks: [{name, components}]}` en NBT little-endian, dans l'ordre de CloudburstData (dont la racine
    associe chaque nom de bloc à sa définition)."""
    definitions = read_cloudburst(source)[1]
    blocks = [("compound", {"name": ("string", name), "components": value}) for name, value in definitions.items()]
    return encode_little_endian(("compound", {"blocks": ("list", (TAGS["compound"], blocks))}))


def packets(capture: Path, *names: str) -> dict:
    """Premier paquet de chaque nom dans une capture typée de `bds-capture`."""
    found = {}
    with capture.open(encoding="utf-8") as f:
        for line in f:
            row = json.loads(line)
            if row.get("name") in names and row["name"] not in found:
                found[row["name"]] = row["packet"]
    missing = set(names) - set(found)
    if missing:
        sys.exit(f"{capture} : paquets absents {sorted(missing)}")
    return found


def typed(value: dict, sort_keys: bool) -> tuple:
    """Valeur NBT typée du JSON de `bds-capture` (`{"int": 3}`) en couple `(type, valeur)`."""
    ((kind, val),) = value.items()
    if kind == "compound":
        keys = sorted(val) if sort_keys else val
        return kind, {key: typed(val[key], sort_keys) for key in keys}
    if kind == "list":
        items = [typed(item, sort_keys) for item in val]
        kinds = {item[0] for item in items}
        if len(kinds) > 1:
            raise ValueError(f"liste NBT hétérogène : {sorted(kinds)}")
        return kind, (TAGS[kinds.pop()] if items else 0, items)
    if kind == "byte_array":
        return kind, bytes(val)
    return kind, val


def import_items(capture: Path) -> bytes:
    """ItemRegistry : un composé par item, nommé par l'item, rangés par nom (comme dragonfly)."""
    items = packets(capture, "ItemRegistry")["ItemRegistry"]["Items"]
    root = {}
    for item in sorted(items, key=lambda i: i["Name"]):
        root[item["Name"]] = ("compound", {
            "runtime_id": ("int", item["RuntimeID"]),
            "component_based": ("byte", 1 if item["ComponentBased"] else 0),
            "version": ("int", item["Version"]),
            "data": typed(item["Data"], sort_keys=True),
        })
    return encode_network(("compound", root))


def import_creative(capture: Path) -> bytes:
    """CreativeContent : groupes (`category`, `name`, `icon`) puis items, au format de dragonfly."""
    found = packets(capture, "ItemRegistry", "CreativeContent")
    names = {item["RuntimeID"]: item["Name"] for item in found["ItemRegistry"]["Items"]}
    # BDS désigne l'état de bloc d'un item par son hash réseau (`UseBlockNetworkIDHashes`).
    states = {state["hash"]: state["states"] for state in bds_palette.load_palette()}

    def entry(item: dict) -> dict:
        out = {"name": ("string", names[item["ItemType"]["NetworkID"]])}
        if item["ItemType"]["MetadataValue"]:
            out["meta"] = ("short", item["ItemType"]["MetadataValue"])
        nbt = typed(item["NBTData"], sort_keys=False)
        if nbt[1]:
            out["nbt"] = nbt
        if item["BlockRuntimeID"]:
            out["block_properties"] = ("compound", dict(sorted(states[item["BlockRuntimeID"] & 0xFFFFFFFF].items())))
        return out

    content = found["CreativeContent"]
    groups = []
    for group in content["Groups"]:
        icon = entry(group["Icon"]) if group["Icon"]["ItemType"]["NetworkID"] else {"name": ("string", "")}
        groups.append(("compound", {
            "category": ("int", group["Category"]),
            "name": ("string", group["Name"]),
            "icon": ("compound", icon),
        }))
    items = []
    for creative in content["Items"]:
        item = entry(creative["Item"])
        if creative["GroupIndex"]:
            item["group_index"] = ("int", creative["GroupIndex"])
        items.append(("compound", item))
    return encode_network(("compound", {
        "groups": ("list", (TAGS["compound"], groups)),
        "items": ("list", (TAGS["compound"], items)),
    }))


COMMANDS = {
    "palette": (import_palette, "canonical_block_states.nbt"),
    "data-driven": (import_data_driven, "data_driven_blocks.nbt"),
    "items": (import_items, "vanilla_items.nbt"),
    "creative": (import_creative, "creative_items.nbt"),
}


def main() -> None:
    sys.stdout.reconfigure(encoding="utf-8")
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("command", choices=COMMANDS)
    parser.add_argument("source", type=Path)
    parser.add_argument("--out", type=Path, help="fichier écrit (défaut : celui de crates/mc-rs-server/data/)")
    parser.add_argument("--palette", type=Path, help="palette lue par `creative` (défaut : celle de mc-rs)")
    args = parser.parse_args()

    if args.palette:
        bds_palette.PALETTE = args.palette
    convert, default_name = COMMANDS[args.command]
    out = args.out or DATA / default_name
    data = convert(args.source)
    out.write_bytes(data)
    print(f"écrit {out} ({len(data)} octets)")


if __name__ == "__main__":
    main()
