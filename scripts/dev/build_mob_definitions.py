"""Extrait des définitions d'entités vanilla (bedrock-samples) ce que l'IA des mobs de mc-rs lit.

Source : `.reference/bedrock-samples/behavior_pack/entities/*.json` (tag de la release dans le dépôt).
Sortie : `crates/mc-rs-server/data/mob_definitions.json`, une entrée par identifiant d'entité.

Pour chaque entité, les composants de base sont fusionnés avec les groupes que l'événement
`minecraft:entity_spawned` ajoute à un adulte (premier choix de `randomize` le plus lourd, toutes
les entrées de `sequence` sans filtre ou dont le groupe ne parle pas de bébé). Les valeurs d'un bébé
viennent du groupe dont le nom contient `baby`.

usage : python scripts/dev/build_mob_definitions.py
"""
import json
import os
import re
import subprocess
import sys

ROOT = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
REF = os.path.join(ROOT, "..", "..", "..", ".reference", "bedrock-samples")
if not os.path.isdir(REF):
    REF = os.path.join(ROOT, ".reference", "bedrock-samples")
SRC = os.path.join(REF, "behavior_pack", "entities")
OUT = os.path.join(ROOT, "crates", "mc-rs-server", "data", "mob_definitions.json")


def read_bedrock_json(path):
    """Fichier JSON de bedrock-samples, sans ses commentaires « // » (hors des chaînes : les URL
    n'apparaissent pas dans ces fichiers)."""
    text = open(path, encoding="utf-8").read()
    text = re.sub(r"(?<![:\"])//[^\n]*", "", text)
    return json.loads(text)


def load(path):
    return read_bedrock_json(path)["minecraft:entity"]


def spawned_groups(ent):
    """Groupes ajoutés à un adulte par `minecraft:entity_spawned`."""
    events = ent.get("events") or {}
    out = []

    def walk(node):
        if not isinstance(node, dict):
            return
        add = node.get("add", {}).get("component_groups", [])
        out.extend(g for g in add if "baby" not in g)
        if "randomize" in node:
            options = [o for o in node["randomize"] if not any("baby" in g for g in o.get("add", {}).get("component_groups", []))]
            if options:
                walk(max(options, key=lambda o: o.get("weight", 1)))
        for step in node.get("sequence", []):
            walk(step)
        if "trigger" in node and isinstance(node["trigger"], str):
            walk(events.get(node["trigger"]))

    walk(events.get("minecraft:entity_spawned"))
    return out


def merged(ent, groups):
    comps = dict(ent.get("components", {}))
    for g in groups:
        comps.update(ent.get("component_groups", {}).get(g, {}))
    return comps


def first_value(comp):
    if comp is None:
        return None
    v = comp.get("value") if isinstance(comp, dict) else comp
    if isinstance(v, dict):
        # Valeur tirée dans un intervalle (cheval) : milieu.
        if "range_min" in v:
            return (v["range_min"] + v["range_max"]) / 2
        return None
    return v


def damage(comp):
    if not comp:
        return None
    d = comp.get("damage")
    if isinstance(d, list):
        return d
    if isinstance(d, dict):
        return [d.get("range_min"), d.get("range_max")]
    return d


def main():
    tag = subprocess.run(["git", "-C", REF, "describe", "--tags", "--always"], capture_output=True, text=True).stdout.strip()
    out = {"source": f"bedrock-samples {tag}, scripts/dev/build_mob_definitions.py", "entities": {}}
    for name in sorted(os.listdir(SRC)):
        if not name.endswith(".json"):
            continue
        ent = load(os.path.join(SRC, name))
        ident = ent["description"]["identifier"]
        comps = merged(ent, spawned_groups(ent))
        if "minecraft:movement" not in comps and not any(k.startswith("minecraft:behavior.") for k in comps):
            continue
        baby_groups = [g for g in ent.get("component_groups", {}) if "baby" in g]
        baby = merged(ent, baby_groups) if baby_groups else None
        box = comps.get("minecraft:collision_box", {})
        behaviors = {}
        for k, v in comps.items():
            if k.startswith("minecraft:behavior."):
                behaviors[k[len("minecraft:behavior."):]] = v
        nav = {k[len("minecraft:navigation."):]: v for k, v in comps.items() if k.startswith("minecraft:navigation.")}
        movement_type = [k[len("minecraft:movement."):] for k in comps if k.startswith("minecraft:movement.")]
        entry = {
            "movement": first_value(comps.get("minecraft:movement")),
            "movement_type": movement_type[0] if movement_type else None,
            "underwater_movement": first_value(comps.get("minecraft:underwater_movement")),
            "lava_movement": first_value(comps.get("minecraft:lava_movement")),
            "flying_speed": first_value(comps.get("minecraft:flying_speed")),
            "navigation": nav,
            "jump_power": (comps.get("minecraft:jump.static") or {}).get("jump_power", 0.42) if "minecraft:jump.static" in comps else None,
            "width": box.get("width"),
            "height": box.get("height"),
            "health": first_value(comps.get("minecraft:health")),
            "attack": damage(comps.get("minecraft:attack")),
            "follow_range": first_value(comps.get("minecraft:follow_range")),
            "knockback_resistance": first_value(comps.get("minecraft:knockback_resistance")),
            "burns_in_daylight": "minecraft:burns_in_daylight" in comps,
            "despawn": "minecraft:despawn" in comps,
            "persistent": "minecraft:persistent" in comps,
            "physics": comps.get("minecraft:physics"),
            "ambient_sound_interval": comps.get("minecraft:ambient_sound_interval"),
            "behaviors": behaviors,
        }
        if baby:
            entry["baby"] = {
                "movement": first_value(baby.get("minecraft:movement")),
                "scale": first_value(baby.get("minecraft:scale")),
            }
        out["entities"][ident] = entry
    with open(OUT, "w", encoding="utf-8", newline="\n") as f:
        json.dump(out, f, ensure_ascii=False, sort_keys=True, separators=(",", ":"))
        f.write("\n")
    print(f"{len(out['entities'])} entités -> {OUT}")


if __name__ == "__main__":
    sys.exit(main())
