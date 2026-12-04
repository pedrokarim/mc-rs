"""Données des commandes tirées de bedrock-samples.

- `crates/mc-rs-server/data/entity_events.json` : événements de chaque entité vanilla
  (`behavior_pack/entities/*.json`), pour `/event` et `/summon … <événement>` ;
- `crates/mc-rs-server/data/fog_ids.json` : identifiants des brouillards vanilla
  (`resource_pack/fogs/*.json`), pour `/fog … push`.

Usage (depuis la racine du dépôt) :
    python scripts/extract_command_data.py [chemin de bedrock-samples]
"""

import json
import re
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
SAMPLES = Path(sys.argv[1]) if len(sys.argv) > 1 else ROOT / ".reference" / "bedrock-samples"
DATA = ROOT / "crates" / "mc-rs-server" / "data"

# Chaîne JSON (gardée telle quelle) ou commentaire `//` jusqu'à la fin de la ligne.
COMMENT = re.compile(r'("(?:\\.|[^"\\])*")|//[^\n]*')
TRAILING_COMMA = re.compile(r",(\s*[}\]])")


def load(path: Path) -> dict:
    # Les fichiers de Mojang tolèrent des commentaires `//` et des virgules finales.
    text = path.read_text(encoding="utf-8")
    text = COMMENT.sub(lambda m: m.group(1) or "", text)
    text = TRAILING_COMMA.sub(lambda m: m.group(1), text)
    return json.loads(text)


def main() -> None:
    events = {}
    for path in sorted((SAMPLES / "behavior_pack" / "entities").glob("*.json")):
        entity = load(path).get("minecraft:entity", {})
        identifier = entity.get("description", {}).get("identifier")
        if not identifier:
            continue
        events[identifier] = sorted((entity.get("events") or {}).keys())
    write("entity_events.json", events)
    fogs = set()
    for path in sorted((SAMPLES / "resource_pack" / "fogs").glob("*.json")):
        settings = load(path).get("minecraft:fog_settings", {})
        identifier = settings.get("description", {}).get("identifier")
        if identifier:
            fogs.add(identifier)
    write("fog_ids.json", sorted(fogs))


def write(name: str, value) -> None:
    out = DATA / name
    with open(out, "w", encoding="utf-8", newline="\n") as f:
        f.write(json.dumps(value, indent=1, sort_keys=True) + "\n")
    print(f"{len(value)} entrées -> {out.relative_to(ROOT)}")


if __name__ == "__main__":
    main()
