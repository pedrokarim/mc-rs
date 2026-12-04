"""Vérifie l'enregistrement du scénario de blocs (`bds-capture blocks`) joué contre mc-rs ou BDS.

Traduit chaque runtime ID reçu avec la palette de mc-rs (`bds_palette.load_palette`), affiche les blocs changés
et les sons par étape, puis contrôle les états attendus : porte posée vers l'est sur deux blocs, ouverte puis
fermée avec ses sons, bouton enfoncé puis relâché, blé semé qui pousse jusqu'à `growth` 7, sable qui tombe, note
jouée sur un bloc d'or, part de gâteau mangée, TNT allumée qui explose.

BDS envoie des hashs d'états au lieu d'indices (`blockNetworkIdsAreHashes`) : un enregistrement dont un runtime ID
dépasse la palette est lu par hash.

Usage : `python scripts/dev/check_block_scenario.py <blocks.jsonl>` ; code de sortie 1 si une vérification
échoue.
"""

import json
import sys
from collections import defaultdict

from bds_palette import load_palette


def values(state: dict) -> dict:
    """Propriétés d'un état, sans le type NBT que `bds_palette` garde avec chaque valeur."""
    return {k: v[1] if isinstance(v, tuple) else v for k, v in state["states"].items()}


def describe(state: dict) -> str:
    props = ",".join(f"{k}={v}" for k, v in sorted(values(state).items()))
    return f"{state['name']}[{props}]"


def main(path: str) -> int:
    states = load_palette()
    steps: dict[str, list[dict]] = defaultdict(list)
    order: list[str] = []
    with open(path, encoding="utf-8") as f:
        for line in f:
            ev = json.loads(line)
            if ev["step"] not in steps:
                order.append(ev["step"])
            steps[ev["step"]].append(ev)
    ids = [ev["runtime_id"] for evs in steps.values() for ev in evs if ev["kind"] == "block"]
    if any(i >= len(states) for i in ids):
        palette = {s["hash"] & 0xFFFFFFFF: s for s in states}
    else:
        palette = dict(enumerate(states))

    for step in order:
        print(f"== {step}")
        for ev in steps[step]:
            pos = (ev["x"], ev["y"], ev["z"])
            if ev["kind"] == "block":
                state = palette[ev["runtime_id"]]
                layer = ev.get("layer", 0)
                print(f"  bloc {pos} couche {layer} : {describe(state)}")
            elif ev["kind"] == "entity":
                print(f"  entité {pos} : {ev['entity']}")
            else:
                print(f"  son  {pos} : {ev['sound']} ({ev.get('data', 0)})")

    failures = []

    def blocks(step: str, name: str) -> list[dict]:
        found = []
        for ev in steps.get(step, []):
            if ev["kind"] == "block" and palette[ev["runtime_id"]]["name"] == name:
                found.append(values(palette[ev["runtime_id"]]))
        return found

    def sounds(step: str) -> set[str]:
        return {ev["sound"] for ev in steps.get(step, []) if ev["kind"] == "sound"}

    def sound_data(step: str, sound: str) -> list[int]:
        return [ev.get("data", 0) for ev in steps.get(step, []) if ev["kind"] == "sound" and ev["sound"] == sound]

    def entities(step: str) -> list[str]:
        return [ev["entity"] for ev in steps.get(step, []) if ev["kind"] == "entity"]

    def names(step: str) -> list[str]:
        return [palette[ev["runtime_id"]]["name"] for ev in steps.get(step, []) if ev["kind"] == "block"]

    def check(cond: bool, what: str) -> None:
        print(("ok    " if cond else "ÉCHEC ") + what)
        if not cond:
            failures.append(what)

    door = blocks("door_place", "minecraft:wooden_door")
    check(len(door) == 2, "porte posée sur deux blocs")
    check(
        bool(door) and all(s["minecraft:cardinal_direction"] == "south" for s in door),
        "porte tournée vers l'est (encodée « south »)",
    )
    check(
        sorted(s["upper_block_bit"] for s in door) == [0, 1],
        "moitiés basse et haute",
    )
    opened = blocks("door_open", "minecraft:wooden_door")
    check(len(opened) == 2 and all(s["open_bit"] == 1 for s in opened), "porte ouverte (deux moitiés)")
    check("door.open" in sounds("door_open"), "son door.open")
    closed = blocks("door_close", "minecraft:wooden_door")
    check(len(closed) == 2 and all(s["open_bit"] == 0 for s in closed), "porte refermée")
    check("door.close" in sounds("door_close"), "son door.close")

    button = blocks("button_place", "minecraft:stone_button")
    check(len(button) == 1 and button[0]["facing_direction"] == 4, "bouton posé face ouest")
    pressed = blocks("button_press", "minecraft:stone_button")
    check(
        [s["button_pressed_bit"] for s in pressed] == [1, 0],
        "bouton enfoncé puis relâché",
    )
    check({"power.on", "power.off"} <= sounds("button_press"), "sons power.on et power.off")

    planted = blocks("wheat_plant", "minecraft:wheat")
    check(len(planted) == 1 and planted[0]["growth"] == 0, "blé semé")
    grown = [s["growth"] for s in blocks("wheat_grow", "minecraft:wheat")]
    check(grown == sorted(grown) and grown[-1:] == [7], f"blé poussé jusqu'à 7 ({grown})")

    fall = names("sand_fall")
    check(
        "minecraft:falling_block" in entities("sand_fall")
        and fall.count("minecraft:sand") >= 1
        and "minecraft:air" in fall,
        f"sable tombé puis posé ({fall}, {entities('sand_fall')})",
    )
    note = sound_data("note_play", "note")
    check(note == [6 << 8 | 1], f"note 1 jouée à la cloche ({note})")
    cake = blocks("cake_eat", "minecraft:cake")
    check(len(cake) == 1 and cake[0]["bite_counter"] == 1, "une part de gâteau mangée")
    check("burp" in sounds("cake_eat"), "son burp")
    check("minecraft:tnt" in entities("tnt_light") and "minecraft:air" in names("tnt_light"), "TNT amorcée")
    check("explode" in sounds("tnt_explode") and names("tnt_explode").count("minecraft:air") > 20, "explosion")

    print(f"\n{len(failures)} échec(s)")
    return 1 if failures else 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1]))
