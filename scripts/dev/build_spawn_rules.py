"""Regroupe les règles d'apparition vanilla (bedrock-samples) dans un seul fichier lu par mc-rs.

Source : `.reference/bedrock-samples/behavior_pack/spawn_rules/*.json` (tag de la release dans le dépôt).
Sortie : `crates/mc-rs-server/data/spawn_rules.json`, une entrée par identifiant d'entité :
`population_control` et la liste `conditions` telle quelle (chaque condition est un jeu de filtres
indépendant, avec son poids, sa taille de groupe et sa limite de densité).

usage : python scripts/dev/build_spawn_rules.py
"""
import json
import os
import subprocess
import sys

from build_mob_definitions import REF, ROOT, read_bedrock_json

SRC = os.path.join(REF, "behavior_pack", "spawn_rules")
OUT = os.path.join(ROOT, "crates", "mc-rs-server", "data", "spawn_rules.json")


def main():
    tag = subprocess.run(["git", "-C", REF, "describe", "--tags", "--always"], capture_output=True, text=True).stdout.strip()
    out = {}
    for name in sorted(os.listdir(SRC)):
        if not name.endswith(".json"):
            continue
        rules = read_bedrock_json(os.path.join(SRC, name))["minecraft:spawn_rules"]
        desc = rules["description"]
        out[desc["identifier"]] = {
            "population_control": desc["population_control"],
            "conditions": rules.get("conditions", []),
        }
    with open(OUT, "w", encoding="utf-8", newline="\n") as f:
        json.dump(out, f, ensure_ascii=False, sort_keys=True, indent=1)
        f.write("\n")
    print(f"{len(out)} règles ({tag}) -> {OUT}")


if __name__ == "__main__":
    sys.exit(main())
