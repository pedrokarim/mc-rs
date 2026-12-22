"""Regroupe les règles d'apparition vanilla (bedrock-samples) dans un seul fichier lu par mc-rs.

Source : `.reference/bedrock-samples/behavior_pack/spawn_rules/*.json` (tag de la release dans le dépôt).
Sortie : `crates/mc-rs-server/data/spawn_rules.json`, une entrée par identifiant d'entité :
`population_control` et la liste `conditions` telle quelle (chaque condition est un jeu de filtres
indépendant, avec son poids, sa taille de groupe et sa limite de densité).

Seconde sortie : `crates/mc-rs-server/data/spawn_events.json`, ce que les définitions d'entités font de ces règles :
`baby_chance`, chance sur 10 000 que `minecraft:entity_spawned` donne un petit, et `looks`, l'apparence que pose un
événement cité par un groupe (`minecraft:make_white` du cheval, `minecraft:become_clownfish` du poisson tropical).

Le script refuse un champ qu'il ne recopierait pas (`description`, racine de la règle) : les champs des conditions
sont contrôlés par le test `every_rule_field_is_known` de `spawn_rules_vanilla.rs`.

usage : python scripts/dev/build_spawn_rules.py
"""
import json
import os
import subprocess
import sys

from build_mob_definitions import REF, ROOT, read_bedrock_json

SRC = os.path.join(REF, "behavior_pack", "spawn_rules")
OUT = os.path.join(ROOT, "crates", "mc-rs-server", "data", "spawn_rules.json")
OUT_EVENTS = os.path.join(ROOT, "crates", "mc-rs-server", "data", "spawn_events.json")

# Component of an entity definition -> name in `looks`.
LOOKS = {
    "minecraft:variant": "variant",
    "minecraft:mark_variant": "mark_variant",
    "minecraft:color": "color",
    "minecraft:color2": "color2",
}


def refuse_unknown(name, found, known):
    unknown = set(found) - set(known)
    if unknown:
        raise SystemExit(f"{name}: unknown fields {sorted(unknown)}, read them before importing the rule")


def trigger_name(node):
    trigger = node.get("trigger", "")
    return trigger if isinstance(trigger, str) else trigger.get("event", "")


def baby_chance(node, events):
    """Probability that an event node gives a young: a `baby` component group, or a `baby` event (the wolf's
    `minecraft:spawn_wild_baby_or_adult` draws between the two, so it is followed)."""
    trigger = trigger_name(node)
    groups = (node.get("add") or {}).get("component_groups", [])
    if ("baby" in trigger and "adult" not in trigger) or any("baby" in g for g in groups):
        return 1.0
    adult = 1 - baby_chance(events.get(trigger) or {}, events) if trigger else 1.0
    for step in node.get("sequence", []):
        adult *= 1 - baby_chance(step, events)
    options = node.get("randomize", [])
    if options:
        total = sum(o.get("weight", 1) for o in options)
        adult *= 1 - sum(o.get("weight", 1) * baby_chance(o, events) for o in options) / total
    return 1 - adult


def cited_events(conditions):
    """Events named by the `minecraft:herd` of the conditions, one object or a list of them."""
    for condition in conditions:
        herds = condition.get("minecraft:herd", [])
        for herd in herds if isinstance(herds, list) else [herds]:
            yield from (herd[k] for k in ("event", "initial_event") if k in herd)


def look(entity, event):
    """Appearance set by `event`: the values of the component groups it adds."""
    groups = (entity.get("events", {}).get(event, {}).get("add") or {}).get("component_groups", [])
    values = {}
    for group in groups:
        for component, data in entity.get("component_groups", {}).get(group, {}).items():
            if component in LOOKS:
                values[LOOKS[component]] = data["value"]
    return values


def spawn_events(rules):
    entities = {}
    folder = os.path.join(REF, "behavior_pack", "entities")
    for name in sorted(os.listdir(folder)):
        entity = read_bedrock_json(os.path.join(folder, name))["minecraft:entity"]
        entities[entity["description"]["identifier"]] = entity
    out = {}
    for identifier, rule in rules.items():
        entity = entities.get(identifier)
        if entity is None:
            continue
        events = entity.get("events") or {}
        entry = {}
        chance = round(10_000 * baby_chance(events.get("minecraft:entity_spawned") or {}, events))
        if chance:
            entry["baby_chance"] = chance
        looks = {e: look(entity, e) for e in cited_events(rule["conditions"])}
        looks = {e: values for e, values in looks.items() if values}
        if looks:
            entry["looks"] = looks
        if entry:
            out[identifier] = entry
    return out


def write(path, data):
    with open(path, "w", encoding="utf-8", newline="\n") as f:
        json.dump(data, f, ensure_ascii=False, sort_keys=True, indent=1)
        f.write("\n")


def main():
    tag = subprocess.run(["git", "-C", REF, "describe", "--tags", "--always"], capture_output=True, text=True).stdout.strip()
    out = {}
    for name in sorted(os.listdir(SRC)):
        if not name.endswith(".json"):
            continue
        rules = read_bedrock_json(os.path.join(SRC, name))["minecraft:spawn_rules"]
        desc = rules["description"]
        refuse_unknown(name, rules, ("description", "conditions"))
        refuse_unknown(name, desc, ("identifier", "population_control"))
        out[desc["identifier"]] = {
            "population_control": desc["population_control"],
            "conditions": rules.get("conditions", []),
        }
    write(OUT, out)
    write(OUT_EVENTS, spawn_events(out))
    print(f"{len(out)} règles ({tag}) -> {OUT}, {OUT_EVENTS}")


if __name__ == "__main__":
    sys.exit(main())
