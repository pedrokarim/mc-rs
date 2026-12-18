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


def added_groups(node, events=None, seen=None):
    """Groupes qu'ajoute un nœud d'événement, ses `sequence` et ses `randomize` compris, et les événements qu'il
    déclenche (`trigger`) quand `events` est donné."""
    if not isinstance(node, dict):
        return []
    seen = seen if seen is not None else set()
    out = list((node.get("add") or {}).get("component_groups", []))
    trigger = node.get("trigger")
    if isinstance(trigger, dict):
        trigger = trigger.get("event")
    if events and isinstance(trigger, str) and trigger not in seen:
        seen.add(trigger)
        out += added_groups(events.get(trigger), events, seen)
    for key in ("sequence", "randomize"):
        for child in node.get(key) or []:
            out += added_groups(child, events, seen)
    return out


def baby_has_loot(ent):
    """Le petit a une table de butin (`minecraft:loot`) : dans les composants de base, ou dans un groupe que lui
    donnent `minecraft:entity_born` ou la branche bébé de `minecraft:entity_spawned`. Sans groupe de petit trouvé,
    vrai. BDS 1.26.70.3 : un poussin tué ne lâche rien, le groupe adulte porte le butin du poulet."""
    events = ent.get("events") or {}
    groups = set(added_groups(events.get("minecraft:entity_born") or {}, events))

    def walk(node):
        if not isinstance(node, dict):
            return
        for key in ("sequence", "randomize"):
            for child in node.get(key) or []:
                if any("baby" in g for g in (child.get("add") or {}).get("component_groups", [])):
                    groups.update(added_groups(child, events))
                walk(child)

    walk(events.get("minecraft:entity_spawned") or {})
    if not groups or "minecraft:loot" in (ent.get("components") or {}):
        return True
    return any("minecraft:loot" in (ent.get("component_groups") or {}).get(g, {}) for g in groups)


def merged(ent, groups):
    comps = dict(ent.get("components", {}))
    for g in groups:
        comps.update(ent.get("component_groups", {}).get(g, {}))
    return comps


def target_groups(ent, comps):
    """Groupes ajoutés quand le mob prend une cible (`minecraft:on_target_acquired`) : `spider_angry`."""
    event = (comps.get("minecraft:on_target_acquired") or {}).get("event")
    node = (ent.get("events") or {}).get(event) or {}
    steps = [node] + [step for step in node.get("sequence", []) if "filters" not in step]
    return [g for step in steps for g in step.get("add", {}).get("component_groups", [])]


def brightness_limit(comps):
    """Seuil de `is_brightness` sous lequel le mob devient hostile (`environment_sensor` de l'araignée)."""
    triggers = (comps.get("minecraft:environment_sensor") or {}).get("triggers")
    for trigger in triggers if isinstance(triggers, list) else [triggers] if triggers else []:
        f = trigger.get("filters") or {}
        if f.get("test") == "is_brightness" and f.get("operator") == "<":
            return f.get("value")
    return None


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
        # `range_min`/`range_max` jusqu'à 1.26.60, `min`/`max` depuis 1.26.70 (zoglin).
        return [d.get("range_min", d.get("min")), d.get("range_max", d.get("max"))]
    return d


def attack_effect(ent, comps):
    """Effet porté par le coup (`minecraft:attack` : `effect_name`, `effect_duration` en secondes), par
    difficulté : celui des composants, remplacé par les groupes qu'un évènement ajoute sous un filtre
    `is_difficulty` (araignée des cavernes, abeille)."""
    base = comps.get("minecraft:attack") or {}
    by_level = {}
    if base.get("effect_name"):
        by_level = {lvl: [base["effect_name"], base.get("effect_duration", 0)] for lvl in ("easy", "normal", "hard")}
    groups = ent.get("component_groups", {})

    def walk(node):
        if isinstance(node, dict):
            f = node.get("filters") or {}
            if f.get("test") == "is_difficulty":
                for g in node.get("add", {}).get("component_groups", []):
                    a = groups.get(g, {}).get("minecraft:attack") or {}
                    if a.get("effect_name"):
                        by_level[f.get("value")] = [a["effect_name"], a.get("effect_duration", 0)]
            for v in node.values():
                walk(v)
        elif isinstance(node, list):
            for v in node:
                walk(v)

    walk(ent.get("events", {}))
    return by_level or None


def sizes(ent):
    """Tailles des slimes et cubes de magma : groupes qui portent `minecraft:variant` et leur propre boîte
    de collision, avec dégâts, vie, vitesse et table de butin de la taille."""
    out = {}
    for group in (ent.get("component_groups") or {}).values():
        variant = (group.get("minecraft:variant") or {}).get("value")
        box = group.get("minecraft:collision_box")
        if variant is None or not box:
            continue
        out[str(variant)] = {
            "attack": damage(group.get("minecraft:attack")),
            "width": box.get("width"),
            "height": box.get("height"),
            "health": first_value(group.get("minecraft:health")),
            "movement": first_value(group.get("minecraft:movement")),
            "loot": table_key((group.get("minecraft:loot") or {}).get("table")),
        }
    return out or None


def table_key(path):
    """Clé d'une table de butin dans `data/loot_tables/entities.json`."""
    if not path:
        return None
    return "minecraft:" + os.path.splitext(os.path.basename(path))[0]


def client_properties(ent):
    """Propriétés d'entité envoyées au client (`client_sync`), triées par nom : c'est l'ordre de
    SyncActorProperty sur BDS 1.26.66.1, et l'indice des valeurs d'AddActor. Une valeur par défaut
    écrite en Molang (abeille : `query.had_component_group(...)`) vaut faux, le minimum ou la
    première valeur : BDS envoie 0 pour l'abeille qui apparaît."""
    props = ent["description"].get("properties") or {}
    out = []
    for name in sorted(props):
        p = props[name]
        if not p.get("client_sync"):
            continue
        kind = p["type"]
        entry = {"name": name, "type": kind}
        default = p.get("default")
        if kind == "enum":
            entry["values"] = p["values"]
            entry["default"] = p["values"].index(default) if default in p["values"] else 0
        elif kind == "bool":
            entry["default"] = 1 if default is True else 0
        elif kind == "int":
            entry["range"] = p["range"]
            entry["default"] = default if isinstance(default, int) else p["range"][0]
        else:
            raise SystemExit(f"{ent['description']['identifier']} : propriété {name} de type {kind} non lue")
        out.append(entry)
    return out


def biome_filter(filters):
    """Filtre de biome d'un `first_valid` : liste de (tag, attendu). Seuls `has_biome_tag`, seul ou
    dans `all_of`, avec `==`, `!=` ou `not`, sont lus ; None pour tout autre filtre."""
    tests = filters.get("all_of") if isinstance(filters, dict) and "all_of" in filters else [filters]
    out = []
    for t in tests:
        if not isinstance(t, dict) or t.get("test") != "has_biome_tag":
            return None
        op = t.get("operator", "==")
        if op not in ("==", "equals", "!=", "not"):
            return None
        out.append([t["value"], op in ("==", "equals")])
    return out


def door_breaker_chance(ent):
    """Chance que `minecraft:entity_spawned` ajoute le groupe qui porte `minecraft:annotation.break_door` (drapeau
    DOOR_BREAKER de l'AddActor) : poids de son entrée dans le `randomize` qui la contient."""
    groups = {
        name
        for name, group in ent.get("component_groups", {}).items()
        if "minecraft:annotation.break_door" in group
    }
    found = []

    def walk(node):
        if isinstance(node, dict):
            choices = node.get("randomize")
            if isinstance(choices, list):
                total = sum(c.get("weight", 1) for c in choices)
                for c in choices:
                    added = (c.get("add") or {}).get("component_groups", [])
                    if groups & set(added) and total:
                        found.append(c.get("weight", 1) / total)
            for v in node.values():
                walk(v)
        elif isinstance(node, list):
            for v in node:
                walk(v)

    walk((ent.get("events") or {}).get("minecraft:entity_spawned"))
    return found[0] if found else None


def property_steps(ent, names, baby, event="minecraft:entity_spawned"):
    """Valeurs que `minecraft:entity_spawned` donne aux propriétés `names`, dans l'ordre des
    événements : `set` (valeur fixe), `first_valid` (première branche dont les tags de biome
    passent), `random` (tirage au poids). Le premier `randomize` qui ajoute des groupes ou déclenche
    un événement est l'âge : la branche bébé si `baby`, sinon la plus lourde des autres."""
    events = ent.get("events") or {}
    steps = []

    def is_baby(option):
        groups = option.get("add", {}).get("component_groups", [])
        trigger = option.get("trigger")
        trigger = trigger if isinstance(trigger, str) else (trigger or {}).get("event", "")
        return any("baby" in g for g in groups) or "baby" in trigger

    def sets(node):
        return {k: v for k, v in (node.get("set_property") or {}).items() if k in names}

    def walk(node):
        if not isinstance(node, dict):
            return
        fixed = sets(node)
        if fixed and "filters" not in node:
            steps.append({"set": fixed})
        if "randomize" in node:
            options = node["randomize"]
            if all(set(o) <= {"weight", "set_property"} for o in options):
                choices = [{"weight": o.get("weight", 1), "set": sets(o)} for o in options]
                if any(c["set"] for c in choices):
                    steps.append({"random": choices})
            else:
                pick = [o for o in options if is_baby(o) == baby]
                if pick:
                    walk(max(pick, key=lambda o: o.get("weight", 1)))
        if "first_valid" in node:
            branches = []
            for o in node["first_valid"]:
                values = sets(o)
                if not values:
                    continue
                tags = biome_filter(o.get("filters", {}))
                if tags is None:
                    raise SystemExit(f"{ent['description']['identifier']} : filtre non lu {o.get('filters')}")
                branches.append({"biome_tags": tags, "set": values})
            if branches:
                steps.append({"first_valid": branches})
        for step in node.get("sequence", []):
            walk(step)
        trigger = node.get("trigger")
        if isinstance(trigger, dict):
            trigger = trigger.get("event")
        if isinstance(trigger, str):
            walk(events.get(trigger))

    walk(events.get(event))
    return steps


def inherited_properties(ent):
    """Propriétés qu'un petit né de la reproduction prend à ses parents
    (`property_inheritance` de `minecraft:offspring` ou de `minecraft:breedable`, composants de base
    ou d'un groupe)."""
    holders = [ent.get("components", {})] + list((ent.get("component_groups") or {}).values())
    names = set()
    for comps in holders:
        for key in ("minecraft:offspring", "minecraft:breedable"):
            names.update((comps.get(key) or {}).get("property_inheritance", {}))
    return sorted(names)


def main():
    tag = subprocess.run(["git", "-C", REF, "describe", "--tags", "--always"], capture_output=True, text=True).stdout.strip()
    out = {"source": f"bedrock-samples {tag}, scripts/dev/build_mob_definitions.py", "entities": {}, "properties": {}}
    for name in sorted(os.listdir(SRC)):
        if not name.endswith(".json"):
            continue
        ent = load(os.path.join(SRC, name))
        ident = ent["description"]["identifier"]
        props = client_properties(ent)
        if props:
            names = {p["name"] for p in props}
            out["properties"][ident] = {
                "list": props,
                "adult": property_steps(ent, names, False),
                "baby": property_steps(ent, names, True),
                "born": property_steps(ent, names, True, "minecraft:entity_born"),
                "inherited": [n for n in inherited_properties(ent) if n in names],
            }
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
        target_comps = merged({"components": {}, "component_groups": ent.get("component_groups", {})}, target_groups(ent, comps))
        target_behaviors = {k[len("minecraft:behavior."):]: v for k, v in target_comps.items() if k.startswith("minecraft:behavior.")}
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
            # Effet du coup par difficulté : `{"normal": ["poison", 7]}` (nom, secondes).
            "attack_effect": attack_effect(ent, comps),
            # Tailles (slime, cube de magma) : `{"4": {"attack": 4, "width": 2.08, …}}`.
            "sizes": sizes(ent),
            "follow_range": first_value(comps.get("minecraft:follow_range")),
            "knockback_resistance": first_value(comps.get("minecraft:knockback_resistance")),
            "burns_in_daylight": "minecraft:burns_in_daylight" in comps,
            # Chance du drapeau DOOR_BREAKER à l'apparition (zombies, frostbite : 0,1).
            "door_breaker_chance": door_breaker_chance(ent),
            "despawn": "minecraft:despawn" in comps,
            "persistent": "minecraft:persistent" in comps,
            "physics": comps.get("minecraft:physics"),
            "ambient_sound_interval": comps.get("minecraft:ambient_sound_interval"),
            # Équipement tiré à l'apparition : `loot_tables/entities/skeleton_gear.json` → `minecraft:skeleton_gear`.
            "equipment": table_key((comps.get("minecraft:equipment") or {}).get("table")),
            # Chance de lâcher l'objet d'un emplacement à la mort (`slot_drop_chance`).
            "equipment_drops": [
                [d["slot"], d.get("drop_chance", 0)]
                for d in (comps.get("minecraft:equipment") or {}).get("slot_drop_chance", [])
            ],
            "behaviors": behaviors,
            # Comportements ajoutés à la prise de cible (araignée : `melee_box_attack`, `leap_at_target`).
            "target_behaviors": target_behaviors,
            "hostile_below_brightness": brightness_limit(comps),
            # Respiration (`minecraft:breathable`) : réserve d'air en secondes, respire dans l'eau ou non.
            "breathable": comps.get("minecraft:breathable"),
            # Familles (`minecraft:type_family`) : `undead` rend insensible au poison et à la régénération.
            "families": (comps.get("minecraft:type_family") or {}).get("family", []),
        }
        if baby:
            entry["baby"] = {
                "movement": first_value(baby.get("minecraft:movement")),
                "scale": first_value(baby.get("minecraft:scale")),
                "loot": baby_has_loot(ent),
                # `minecraft:entity_born` gives a young (event of breeding, and of `/summon … minecraft:entity_born`).
                "born": any(
                    "baby" in g
                    for g in added_groups((ent.get("events") or {}).get("minecraft:entity_born"), ent.get("events") or {})
                ),
            }
            # Boîte propre au petit, seulement quand un groupe du petit la déclare (cheval squelette : 1,96 × 2,24).
            for g in baby_groups:
                own = ent["component_groups"][g].get("minecraft:collision_box")
                if own:
                    entry["baby"]["width"] = own.get("width")
                    entry["baby"]["height"] = own.get("height")
        out["entities"][ident] = entry
    with open(OUT, "w", encoding="utf-8", newline="\n") as f:
        json.dump(out, f, ensure_ascii=False, sort_keys=True, separators=(",", ":"))
        f.write("\n")
    print(f"{len(out['entities'])} entités, {len(out['properties'])} avec des propriétés -> {OUT}")


if __name__ == "__main__":
    sys.exit(main())
