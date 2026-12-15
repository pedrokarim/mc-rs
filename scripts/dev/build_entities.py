"""Liste des entités vanilla (bedrock-samples) lue par `entities_vanilla.rs` : invocable, apparition naturelle,
familles, vie, dégâts, échelle.

Source : `.reference/bedrock-samples/behavior_pack/entities/*.json` (tag de la release dans le dépôt).
Sortie : `crates/mc-rs-server/data/entities.json`, une entrée par identifiant.

Chaque valeur vient des composants de base de l'entité, pas de ses groupes (un groupe peut être celui du bébé :
échelle 0,5, familles `baby_*`) ; une valeur absente de la base reste nulle.

usage : python scripts/dev/build_entities.py
"""
import json
import os
import subprocess

from build_mob_definitions import REF, ROOT, read_bedrock_json

SRC = os.path.join(REF, "behavior_pack", "entities")
OUT = os.path.join(ROOT, "crates", "mc-rs-server", "data", "entities.json")


def component(entity, name):
    """Composant `name` des composants de base."""
    return entity.get("components", {}).get(name)


def health(entity):
    h = component(entity, "minecraft:health")
    if not h:
        return None
    value = h.get("value", h.get("max"))
    if isinstance(value, dict):
        return {"range_min": value.get("range_min", value.get("min")), "range_max": value.get("range_max", value.get("max"))}
    return value


def attack(entity):
    a = component(entity, "minecraft:attack")
    if not a:
        return None
    d = a.get("damage")
    if isinstance(d, dict):
        return {"range_min": d.get("range_min", d.get("min")), "range_max": d.get("range_max", d.get("max"))}
    return d


def main():
    tag = subprocess.run(["git", "-C", REF, "describe", "--tags", "--always"], capture_output=True, text=True).stdout.strip()
    out = {}
    for name in sorted(os.listdir(SRC)):
        if not name.endswith(".json"):
            continue
        entity = read_bedrock_json(os.path.join(SRC, name))["minecraft:entity"]
        desc = entity["description"]
        ident = desc["identifier"]
        family = component(entity, "minecraft:type_family")
        scale = component(entity, "minecraft:scale")
        out[ident] = {
            "runtime_identifier": desc.get("runtime_identifier", ident),
            "is_spawnable": desc.get("is_spawnable", False),
            "is_summonable": desc.get("is_summonable", False),
            "is_experimental": desc.get("is_experimental", False),
            "family": family.get("family", []) if family else [],
            "health": health(entity),
            "attack": attack(entity),
            "scale": scale.get("value") if scale else None,
        }
    with open(OUT, "w", encoding="utf-8", newline="\n") as f:
        json.dump(out, f, ensure_ascii=False)
    print(f"{len(out)} entités ({tag}) -> {OUT}")


if __name__ == "__main__":
    main()
