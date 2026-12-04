"""Données d'items utiles aux postes de travail, tirées de `items.json` d'Allay (extrait de BDS) :
enchantabilité (`enchantValue`), durée de combustion au four en ticks (`furnaceBurnDuration`) et expérience
gagnée quand le four produit l'item (`furnaceXPMultiplier`).

Usage : python scripts/import_item_station_data.py [chemin de items.json]
Écrit crates/mc-rs-server/data/item_station.json : {"minecraft:nom": [enchant, combustion, xp], ...}, seulement les
items dont une valeur n'est pas nulle.
"""

import json
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
DEFAULT = ROOT / ".reference" / "Allay" / "data" / "resources" / "items.json"


def main() -> None:
    source = Path(sys.argv[1]) if len(sys.argv) > 1 else DEFAULT
    if not source.exists():
        # Worktree : les références sont dans le dépôt principal.
        source = ROOT.parents[2] / ".reference" / "Allay" / "data" / "resources" / "items.json"
    items = json.loads(source.read_text(encoding="utf-8"))
    out = {}
    for name in sorted(items):
        data = items[name]
        enchant = int(data.get("enchantValue", 0) or 0)
        fuel = int(data.get("furnaceBurnDuration", 0) or 0)
        xp = round(float(data.get("furnaceXPMultiplier", 0) or 0), 4)
        if enchant or fuel or xp:
            out[name] = [enchant, fuel, xp]
    target = ROOT / "crates" / "mc-rs-server" / "data" / "item_station.json"
    target.write_text(json.dumps(out, separators=(",", ":")) + "\n", encoding="utf-8")
    print(f"{len(out)} items écrits dans {target}")


if __name__ == "__main__":
    main()
