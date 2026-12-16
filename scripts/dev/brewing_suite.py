"""Alambic : suite de banc `alambic`, écrite dans scripts/dev/bds_capture/harnesses/77-alambic.json.

    python scripts/dev/brewing_suite.py

Chaque mélange relevé sur BDS (`crates/mc-rs-server/data/recipes/bds.json`, `potion_mixes` et `container_mixes`) est
brassé dans un alambic. Seize alambics par harnais, en anneau autour du joueur (créatif, en (0,5 ; 200 ; 0,5)), sont
remplis par `/replaceitem` : le réactif en case 0, trois fioles de l'entrée en cases 1 à 3, une poudre de blaze en
case 4. Après 22 s (une infusion dure 400 ticks), le joueur ouvre chaque alambic, l'un après l'autre.

Comparé à BDS : le contenu de chaque alambic à l'ouverture (`InventoryContent` : fioles brassées, réactif consommé,
poudre de blaze brûlée), les valeurs de sa fenêtre (`ContainerSetData` : temps d'infusion, charges restantes) et les
sons joués pendant le harnais.

`build_inventory.py` lit les résultats : un mélange dont le harnais passe est vérifié. Méthode et résultats :
dev-docs/38-PARITE-BDS.md, « Alambic ».
"""

import json
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
RECIPES = ROOT / "crates/mc-rs-server/data/recipes/bds.json"
HARNESS = ROOT / "scripts/dev/bds_capture/harnesses/77-alambic.json"

# Anneau des alambics : les seize blocs à deux cases du joueur, assez près pour les ouvrir sans bouger.
RING = [(x, z) for x in range(-2, 3) for z in range(-2, 3) if max(abs(x), abs(z)) == 2]
Y = 200
# Méta de l'entrée des changements de contenant : vision nocturne, pour qu'une fiole d'eau ne suffise pas.
CONTAINER_INPUT_META = 5
BREW_WAIT = "22s"


def mixes():
    """Mélanges de BDS : (nom du harnais, entrée, méta, réactif, méta du réactif)."""
    data = json.loads(RECIPES.read_text(encoding="utf-8"))
    out = []
    for m in data["potion_mixes"]:
        out.append((m["input"]["item"], m["input"]["meta"], m["reagent"]["item"], m["reagent"]["meta"]))
    for m in data["container_mixes"]:
        out.append((m["input"], CONTAINER_INPUT_META, m["reagent"], 0))
    return out


def short(ident):
    return ident.removeprefix("minecraft:")


def fill(pos, mix):
    item, meta, reagent, reagent_meta = mix
    x, z = pos
    at = f"{x} {Y} {z}"
    steps = [{"command": f"/setblock {at} brewing_stand"}]
    steps.append({"command": f"/replaceitem block {at} slot.container 0 {short(reagent)} 1 {reagent_meta}"})
    for slot in (1, 2, 3):
        steps.append({"command": f"/replaceitem block {at} slot.container {slot} {short(item)} 1 {meta}"})
    steps.append({"command": f"/replaceitem block {at} slot.container 4 blaze_powder 1"})
    return steps


def harness(index, group):
    steps = [
        {"command": "/fill -2 200 -2 2 200 2 air"},
        {"command": "/kill @e[type=item]"},
    ]
    for pos, mix in zip(RING, group):
        steps += fill(pos, mix)
    steps.append({"wait": BREW_WAIT})
    for pos, _ in zip(RING, group):
        steps.append({"use": [pos[0], Y, pos[1]], "face": 1})
        steps.append({"wait": "500ms"})
        steps.append({"close": True})
    listed = ", ".join(f"{short(i)}:{m} + {short(r)}" for i, m, r, _ in group)
    return {
        "name": f"melanges-{index:02d}",
        "domain": "alambic",
        "description": f"Seize alambics remplis par /replaceitem, ouverts après l'infusion : {listed}.",
        "steps": steps,
        "compare": [
            {
                # Seuls les alambics garnis (flacon en case 1) : à l'ouverture, BDS renvoie aussi les inventaires
                # du joueur et le contenu deux fois, mc-rs une case vide d'abord (astuce de PMMP). Écart commun à
                # tous les conteneurs, hors du brassage mesuré ici.
                "label": "contenu des alambics",
                "packets": ["InventoryContent"],
                "where": {"Content.1.Stack.Count": 1},
                "ignore": ["WindowID", "Container"],
                "order": "set",
            },
            {
                "label": "fenêtre des alambics",
                "packets": ["ContainerSetData"],
                "ignore": ["WindowID"],
                "order": "any",
            },
            {
                "label": "sons",
                "packets": ["LevelSoundEvent"],
                "fields": ["SoundType"],
                "order": "any",
            },
        ],
        "settle": "1s",
    }


def groups():
    """Mélanges de chaque harnais, dans l'ordre : `melanges-01` reçoit le premier groupe. `build_inventory.py` s'en sert
    pour savoir quel harnais couvre quel mélange."""
    all_mixes = mixes()
    return [all_mixes[i : i + len(RING)] for i in range(0, len(all_mixes), len(RING))]


def main():
    all_groups = groups()
    suite = {
        "suite": "alambic",
        "description": "Mélanges de l'alambic relevés sur BDS, brassés seize par seize : contenu final, combustible, "
        "sons. Produite par scripts/dev/brewing_suite.py.",
        "setup": [
            {"console": "gamerule doDaylightCycle false"},
            {"console": "gamerule doWeatherCycle false"},
            {"console": "gamerule doMobSpawning false"},
            {"wait_chunks": 2},
            {"command": "/fill -6 199 -6 6 199 6 stone"},
            {"command": "/fill -6 200 -6 6 203 6 air"},
            {"command": "/tp @s 0.5 200 0.5"},
            {"wait_chunks": 2},
            {"command": "/gamemode creative"},
            {"command": "/kill @e[type=!player]"},
            {"command": "/clear @s"},
            {"wait": "2s"},
        ],
        "harnesses": [harness(i + 1, g) for i, g in enumerate(all_groups)],
    }
    HARNESS.write_text(json.dumps(suite, ensure_ascii=False, indent=2) + "\n", encoding="utf-8")
    count = sum(len(g) for g in all_groups)
    print(f"{count} mélanges, {len(all_groups)} harnais -> {HARNESS.relative_to(ROOT)}")


if __name__ == "__main__":
    main()
