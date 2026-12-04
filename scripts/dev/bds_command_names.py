"""Relève sur BDS les noms que les commandes affichent : nom anglais des items (`/give`), clé de
traduction des blocs (`/testforblock`), identifiant et clé des effets (`/effect`), identifiant, clé,
niveau maximal, items acceptés et incompatibilités des enchantements (`/enchant`).

Deux temps. D'abord écrire les suites du banc de parité (`bds-capture parity`), tirées des
énumérations du catalogue `data/bds_available_commands.json` :

    python scripts/dev/bds_command_names.py suites <dossier>

puis les jouer (`bds-capture parity -harnesses <dossier> -only names,names2,names3`, une heure en
tout, dont une demi-heure pour `names3`) et lire les réponses de BDS :

    python scripts/dev/bds_command_names.py extract <run/parity/results>

Sortie : `crates/mc-rs-server/data/command_names.json`, lu par `commands::names`. Chaque réponse
`CommandOutput` de BDS correspond, dans l'ordre, à une commande des suites : les suites sont
recalculées à l'extraction, le catalogue ne doit pas changer entre la capture et l'extraction.

BDS répond `commands.enchant.cantEnchant` aussi bien à un item qui n'accepte pas l'enchantement
qu'à un enchantement incompatible avec un autre déjà posé : les items acceptés se relèvent donc sur
un item neuf à chaque essai (`names3/fresh`), les incompatibilités sur un livre neuf par paire
(`names3/pairs`).
"""

import json
import sys
from pathlib import Path

DATA_DIR = Path(__file__).resolve().parents[2] / "crates/mc-rs-server/data"
CATALOG = DATA_DIR / "bds_available_commands.json"
OUT = DATA_DIR / "command_names.json"

# Items essayés par `/enchant`, avec leur catégorie dans `commands::names::enchant_category` (au
# moins un par catégorie ; `stick` n'en a pas et sert de témoin).
COMPAT_ITEMS = [
    ("diamond_sword", "sword"),
    ("diamond_axe", "axe"),
    ("diamond_pickaxe", "pickaxe"),
    ("diamond_shovel", "shovel"),
    ("diamond_hoe", "hoe"),
    ("bow", "bow"),
    ("crossbow", "crossbow"),
    ("trident", "trident"),
    ("fishing_rod", "fishing_rod"),
    ("diamond_helmet", "helmet"),
    ("diamond_chestplate", "chestplate"),
    ("diamond_leggings", "leggings"),
    ("diamond_boots", "boots"),
    ("turtle_helmet", "helmet"),
    ("shears", "shears"),
    ("flint_and_steel", "flint_and_steel"),
    ("shield", "shield"),
    ("elytra", "elytra"),
    ("carrot_on_a_stick", "carrot_on_a_stick"),
    ("warped_fungus_on_a_stick", "carrot_on_a_stick"),
    ("mace", "mace"),
    ("brush", "brush"),
    ("diamond_spear", "spear"),
    ("book", "book"),
    ("compass", "compass"),
    ("carved_pumpkin", "carved_pumpkin"),
    ("stick", None),
    ("wolf_armor", "wolf_armor"),
    ("diamond_horse_armor", "horse_armor"),
]

# Identifiants numériques essayés par `/enchant @s <id>`.
ENCHANT_IDS = range(0, 45)

MAINHAND = "/replaceitem entity @s slot.weapon.mainhand 0"

# Niveaux successifs du même enchantement : égal, supérieur, inférieur.
LEVEL_STEPS = [
    f"{MAINHAND} diamond_sword",
    "/enchant @s sharpness 2",
    "/enchant @s sharpness 2",
    "/enchant @s sharpness 3",
    "/enchant @s sharpness 1",
]


def enums():
    data = json.loads(CATALOG.read_text(encoding="utf-8"))
    values = data["enum_values"]
    return {e["name"]: [values[i] for i in e["values"]] for e in data["enums"]}


def harness(name, steps, packets):
    return {
        "name": name,
        "domain": "commandes",
        "steps": [{"command": c} for c in steps],
        "compare": [{"packets": packets}],
        "settle": "2s",
    }


def suite(name, description, harnesses):
    return {
        "suite": name,
        "description": description,
        "setup": [
            {"console": "gamerule doMobSpawning false"},
            {"console": "gamerule sendcommandfeedback true"},
            {"command": "/tp @s 0.5 200 0.5"},
        ],
        "harnesses": harnesses,
    }


def item_steps(e):
    items = [v for v in e["Item"] if v.startswith("minecraft:")]
    steps = ["/clear @s"]
    for i, item in enumerate(items):
        steps.append(f"/give @s {item}")
        # Vider l'inventaire avant qu'il soit plein.
        if i % 30 == 29:
            steps.append("/clear @s")
    steps.append("/clear @s")
    blocks = [v for v in e["Block"] if v.startswith("minecraft:")]
    steps += [f"/testforblock 0 250 0 {b}" for b in blocks]
    return steps, blocks


def effect_steps(e):
    steps = ["/clear @s"]
    steps += [f"/effect @s {name} 2 0" for name in e["Effect"]]
    steps.append("/effect @s clear")
    steps.append("/give @s diamond_sword")
    steps += [f"/enchant @s {name} 100" for name in e["Enchant"]]
    steps += [f"/enchant @s {i} 100" for i in ENCHANT_IDS]
    steps.append("/clear @s")
    steps.append("/give @s book")
    steps += [f"/enchant @s {name} 1" for name in e["Enchant"]]
    return steps


def fresh_steps(e):
    steps = []
    for item, _ in COMPAT_ITEMS:
        for name in e["Enchant"]:
            steps += [f"{MAINHAND} {item}", f"/enchant @s {name} 1"]
    return steps


def enchant_pairs(e):
    names = e["Enchant"]
    return [(a, b) for i, a in enumerate(names) for b in names[i + 1:]]


def pair_steps(e):
    steps = []
    for a, b in enchant_pairs(e):
        steps += [f"{MAINHAND} book", f"/enchant @s {a} 1", f"/enchant @s {b} 1"]
    return steps


def write_suites(folder):
    e = enums()
    folder.mkdir(parents=True, exist_ok=True)
    suites = {
        "names": suite("names", "noms anglais des items et clés des blocs", [
            harness("all", item_steps(e)[0], ["CommandOutput"]),
        ]),
        "names2": suite("names2", "effets et enchantements", [
            harness("all", effect_steps(e), ["CommandOutput", "MobEffect"]),
        ]),
        "names3": suite("names3", "items acceptés et incompatibilités des enchantements", [
            harness("fresh", fresh_steps(e), ["CommandOutput"]),
            harness("pairs", pair_steps(e), ["CommandOutput"]),
            harness("levels", LEVEL_STEPS, ["CommandOutput"]),
        ]),
    }
    for name, content in suites.items():
        path = folder / f"{name}.json"
        with open(path, "w", encoding="utf-8", newline="\n") as f:
            json.dump(content, f, indent=1, ensure_ascii=False)
        print(f"{path} : {sum(len(h['steps']) for h in content['harnesses'])} commandes")


def read_capture(path):
    """Événements utiles d'une capture : ('output', messages) et ('effect', paquet MobEffect)."""
    events = []
    with open(path, encoding="utf-8") as f:
        for line in f:
            entry = json.loads(line)
            if entry["name"] == "CommandOutput":
                events.append(("output", entry["packet"]["OutputMessages"]))
            elif entry["name"] == "MobEffect":
                events.append(("effect", entry["packet"]))
    return events


def answers(steps, path):
    """Pour chaque commande : ses lignes de réponse et les paquets MobEffect reçus avant elle."""
    result = []
    pending = []
    for kind, value in read_capture(path):
        if kind == "effect":
            pending.append(value)
        else:
            result.append((value, pending))
            pending = []
    if len(result) != len(steps):
        raise SystemExit(f"{path} : {len(result)} réponses pour {len(steps)} commandes")
    return list(zip(steps, result))


def strip(key):
    return key[1:] if key.startswith("%") else key


def extract_items_blocks(e, results, data):
    steps, blocks = item_steps(e)
    air_key = None
    for command, (messages, _) in answers(steps, results / "names" / "bds_all.jsonl"):
        message = messages[0]
        params = message["Parameters"]
        target = command.split()[-1]
        if message["Message"] == "commands.give.success":
            data["items"][target] = params[0]
        elif message["Message"] == "commands.testforblock.failed.tile":
            data["blocks"][target] = strip(params[4])
            air_key = strip(params[3])
    # `/testforblock … air` réussit sur l'air du test : sa clé vient des autres réponses.
    if air_key and "minecraft:air" in blocks:
        data["blocks"]["minecraft:air"] = air_key


def extract_effects_enchants(e, results, data):
    by_key = {}
    for command, (messages, effects) in answers(effect_steps(e), results / "names2" / "bds_all.jsonl"):
        words = command.split()
        message = messages[0]
        if words[0] == "/effect" and message["Message"] == "commands.effect.success":
            added = [p["EffectType"] for p in effects if p["Operation"] == 1]
            if not added:
                raise SystemExit(f"{command} : aucun MobEffect d'ajout")
            data["effects"][words[2]] = {"id": added[-1], "key": strip(message["Parameters"][0])}
        elif words[0] == "/enchant" and words[3] == "100":
            lines = {m["Message"]: m["Parameters"] for m in messages}
            if "commands.enchant.invalidLevel" not in lines:
                continue
            key = strip(lines["commands.enchant.invalidLevel"][0])
            if words[2].isdigit():
                by_key[key] = int(words[2])
            else:
                data["enchants"][words[2]] = {
                    "key": key,
                    "max": int(lines["commands.generic.num.tooBig"][1]),
                    "items": [],
                    "conflicts": [],
                }
    for name, info in data["enchants"].items():
        if info["key"] not in by_key:
            raise SystemExit(f"{name} : identifiant numérique non trouvé")
        info["id"] = by_key[info["key"]]


def extract_compat(e, results, data):
    fresh = answers(fresh_steps(e), results / "names3" / "bds_fresh.jsonl")
    categories = [category for _, category in COMPAT_ITEMS for _ in e["Enchant"]]
    for category, (command, (messages, _)) in zip(categories, fresh[1::2]):
        name = command.split()[2]
        accepted = messages[0]["Message"] == "commands.enchant.success"
        if category is None:
            if accepted:
                raise SystemExit(f"{name} accepté sur un item sans catégorie")
            continue
        items = data["enchants"][name]["items"]
        if accepted and category not in items:
            items.append(category)

    pairs = answers(pair_steps(e), results / "names3" / "bds_pairs.jsonl")
    for (a, b), index in zip(enchant_pairs(e), range(0, len(pairs), 3)):
        first = pairs[index + 1][1][0][0]["Message"]
        second = pairs[index + 2][1][0][0]["Message"]
        if first != "commands.enchant.success":
            raise SystemExit(f"{a} refusé sur un livre neuf")
        if second != "commands.enchant.success":
            data["enchants"][a]["conflicts"].append(b)
            data["enchants"][b]["conflicts"].append(a)
    for info in data["enchants"].values():
        info["items"].sort()
        info["conflicts"].sort()


def extract(results):
    e = enums()
    data = {"items": {}, "blocks": {}, "effects": {}, "enchants": {}}
    extract_items_blocks(e, results, data)
    extract_effects_enchants(e, results, data)
    extract_compat(e, results, data)
    return data


def main():
    sys.stdout.reconfigure(encoding="utf-8")
    if len(sys.argv) != 3 or sys.argv[1] not in ("suites", "extract"):
        raise SystemExit(__doc__)
    if sys.argv[1] == "suites":
        write_suites(Path(sys.argv[2]))
        return
    data = extract(Path(sys.argv[2]))
    with open(OUT, "w", encoding="utf-8", newline="\n") as f:
        json.dump(data, f, ensure_ascii=False, indent=0, sort_keys=True)
        f.write("\n")
    print(
        f"{len(data['items'])} items, {len(data['blocks'])} blocs, {len(data['effects'])} effets, "
        f"{len(data['enchants'])} enchantements, écrits dans {OUT}"
    )


if __name__ == "__main__":
    main()
