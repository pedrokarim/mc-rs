"""Écrit `crates/mc-rs-server/data/actor_types.json` : identifiant d'entité -> valeur de `ActorType`.

`ActorType` (schéma Mojang `ActorType.json`, `x-enum-binary-value`) porte dans son octet bas l'ancien identifiant
numérique de l'entité et au-dessus les drapeaux de famille (`Zombie` vaut 0x30b20 : 0x20 = 32, l'ancien identifiant
du zombie). L'ancien identifiant de chaque nom vient de `entity_id_map.json` de BedrockData. BDS met cette valeur
dans la statistique `PlayerDied` (instigateur de la mort).

    python scripts/dev/build_actor_types.py [tag des docs Mojang, défaut v1.26.66]

Les références sont lues dans `.reference/`, ou dans le dossier donné par `MCRS_REFERENCE` (copie de travail
sans `.reference/`).
"""

import json
import os
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
REFERENCE = Path(os.environ.get("MCRS_REFERENCE", ROOT / ".reference"))
DOCS = REFERENCE / "bedrock-protocol-docs"
ENTITY_IDS = REFERENCE / "PocketMine-MP" / "vendor" / "pocketmine" / "bedrock-data" / "entity_id_map.json"
OUT = ROOT / "crates" / "mc-rs-server" / "data" / "actor_types.json"


def main() -> None:
    tag = sys.argv[1] if len(sys.argv) > 1 else "v1.26.66"
    schema = json.loads(
        subprocess.run(
            ["git", "-C", str(DOCS), "show", f"{tag}:json/ActorType.json"],
            check=True,
            capture_output=True,
        ).stdout
    )
    by_low_byte = {}
    for name, value in zip(schema["enum"], schema["x-enum-binary-value"]):
        low = value & 0xFF
        # Les familles abstraites (Mob, Monster…) ont un octet bas nul : elles ne désignent aucune entité.
        if low:
            by_low_byte.setdefault(low, value)
    legacy = json.loads(ENTITY_IDS.read_text(encoding="utf-8"))
    # BedrockData donne 257 au joueur (identifiant propre à PMMP) ; son octet bas dans `ActorType` est 63
    # (`Player` vaut 0x13f).
    legacy["minecraft:player"] = 63
    table = {
        identifier: by_low_byte[legacy_id]
        for identifier, legacy_id in sorted(legacy.items())
        if legacy_id in by_low_byte
    }
    missing = sorted(i for i, legacy_id in legacy.items() if legacy_id not in by_low_byte)
    OUT.write_text(json.dumps(table, indent=1) + "\n", encoding="utf-8")
    print(f"{len(table)} types écrits dans {OUT.relative_to(ROOT)}, {len(missing)} sans valeur : {missing}")


if __name__ == "__main__":
    main()
