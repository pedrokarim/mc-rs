"""Suites de parité de l'apparition naturelle (`bds_capture/harnesses/87-apparition-*.json`).

    python scripts/dev/spawn_suite.py

Un harnais par site : le bot va au point où BDS trouve le biome (`dev-docs/inventaire/biomes-bds.json`), attend les
chunks, puis l'étape `spawns` (`parity_spawns.go`) relève les groupes qui apparaissent. La console retire les mobs
chaque seconde : les plafonds restent ouverts et chaque groupe est un tirage du spawner. Les suites « sans-retrait »
rejouent la plage et le Nether avec les plafonds, pour vérifier que le retrait ne change pas la composition.

Seuil : ALPHA par test. Les suites font environ 2 000 tests (33 harnais, une dizaine d'espèces, six mesures) : moins
d'un faux écart attendu sur vingt passages complets. Sous MIN_GROUPS groupes d'un côté, le harnais échoue avec la
mention « trop peu de groupes » : il ne dit rien des espèces. Avec 100 groupes de chaque côté, une espèce absente d'un
côté n'est signalée qu'à partir de 17 % des tirages de l'autre (3,4 % avec 500 groupes) ; le journal du banc donne
l'intervalle à 95 % de chaque part.
"""
import json
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
SUITES = ROOT / "scripts/dev/bds_capture/harnesses"
BIOMES = json.loads((ROOT / "dev-docs/inventaire/biomes-bds.json").read_text(encoding="utf-8"))

# Graine du relevé des biomes (91-biomes.json).
SEED = "4817747595384169343"
START_SEEDS = [SEED, "1", "2", "3"]
ALPHA = 2e-5
MIN_GROUPS = 40
SITE_SECONDS = 60
DAY, NIGHT = 6000, 18000

SITES = {
    "nuit": (NIGHT, ["plains", "desert", "swampland", "mangrove_swamp", "ice_plains", "frozen_ocean", "ocean", "river"]),
    "jour": (DAY, ["plains", "savanna_plateau", "mesa", "taiga", "cold_taiga", "jungle"]),
    "jour-2": (DAY, ["meadow", "mushroom_island", "warm_ocean"]),
    "grottes": (DAY, ["lush_caves", "dripstone_caves", "sulfur_caves", "ice_caves"]),
    "dimensions": (DAY, ["hell", "soulsand_valley", "crimson_forest", "warped_forest", "the_end"]),
}
# Le point relevé pour minecraft:hell est dans le toit de bedrock (y = 127) : un sol dégagé du même biome.
PLACES = {"hell": [-118, 92, -98]}
CLOSED = {"lush_caves", "dripstone_caves", "sulfur_caves", "ice_caves", "hell"}
NETHER = {"hell", "soulsand_valley", "crimson_forest", "warped_forest"}

QUIET = ["gamerule doDaylightCycle false", "gamerule doWeatherCycle false", "gamerule doMobSpawning false",
         "gamerule doMobLoot false", "gamerule mobGriefing false", "gamerule doFireTick false",
         "gamerule doInsomnia false", "gamerule randomTickSpeed 0", "weather clear"]


def console(line):
    return {"console": line}


def compare(min_groups):
    return [{"label": "apparitions", "spawns": {"alpha": ALPHA, "min_groups": min_groups}}]


def goto(biome):
    x, y, z = PLACES.get(biome) or BIOMES[f"minecraft:{biome}"]["at"]
    dimension = "nether" if biome in NETHER else "the_end" if biome == "the_end" else "overworld"
    return {"command": f"/execute in {dimension} run tp @s {x}.5 {y} {z}.5"}


def floor(biome):
    """Sous terre, le bot relevé tombait dans le premier trou : une barrière le tient, l'air dégage sa place."""
    if biome not in CLOSED:
        return []
    x, y, z = PLACES.get(biome) or BIOMES[f"minecraft:{biome}"]["at"]
    dimension = "nether" if biome in NETHER else "overworld"
    run = f"execute in {dimension} run "
    return [console(f"{run}fill {x} {y} {z} {x} {y + 1} {z} air"), console(f"{run}setblock {x} {y - 1} {z} barrier"),
            goto(biome)]


def site(biome, seconds=SITE_SECONDS, cull=True, min_groups=MIN_GROUPS):
    kind = "retirés chaque seconde" if cull else "laissés en vie, plafonds compris"
    return {
        "name": biome.replace("_", "-") + ("" if cull else "-sans-retrait"),
        "domain": "apparition",
        "description": f"Groupes apparus en {seconds} s autour du point de minecraft:{biome}, mobs {kind} : débit, part "
                       f"de chaque espèce, taille, petits, distance, hauteur et sol. Seuil {ALPHA:g} par test, "
                       f"{min_groups} groupes au moins de chaque côté. La lumière n'est pas comparée, aucun des deux "
                       "serveurs ne l'envoie au client.",
        "prepare": [goto(biome), {"stay": True}, {"wait_chunks": 3}, *floor(biome), {"wait": "3s"},
                    console("kill @e[type=!player]"),
                    {"wait": "2s"}],
        "steps": [console("gamerule doMobSpawning true"), {"spawns": {"seconds": seconds, "cull": cull}},
                  console("gamerule doMobSpawning false"), console("kill @e[type=!player]"), {"wait": "1s"}],
        "compare": compare(min_groups),
    }


def suite(name, description, time, harnesses):
    return {
        "suite": f"apparition-{name}",
        "description": description,
        "world": {"seed": SEED, "generator": "noise", "gamemode": "creative", "difficulty": "normal"},
        "setup": [console(line) for line in QUIET] + [console(f"time set {time}")],
        "harnesses": harnesses,
    }


def start_suite(index, seed):
    """Premières secondes d'une partie sur un monde neuf : tout ce qui est apparu depuis la connexion."""
    return {
        "suite": f"apparition-debut-{index}",
        "description": f"Premières secondes d'une partie sur un monde neuf, graine {seed} : règles et heure du jeu "
                       "laissées telles quelles.",
        "world": {"seed": seed, "generator": "noise", "gamemode": "creative", "difficulty": "normal"},
        "setup": [],
        "harnesses": [{
            "name": "premieres-secondes",
            "domain": "apparition",
            "description": "Groupes vus depuis la connexion, 25 s après l'entrée en jeu. Une partie en donne trop peu "
                           "pour un test par espèce : les parts se lisent dans le journal, les quatre graines ensemble.",
            "steps": [{"spawns": {"seconds": 25, "cull": False, "since_login": True}}],
            "compare": compare(5),
        }],
    }


def main():
    suites = [suite("plage", "Plage de nuit, 5 minutes : fréquence de la sorcière.", NIGHT, [site("beach", 300)])]
    suites.append(suite("plage-sans-retrait", "La plage de nuit avec ses plafonds.", NIGHT,
                        [site("beach", 300, cull=False, min_groups=20)]))
    suites.append(suite("nether-sans-retrait", "Le Nether avec ses plafonds.", DAY,
                        [site("hell", 300, cull=False, min_groups=20)]))
    suites += [suite(name, f"Apparition naturelle, {len(biomes)} sites ({name}).", time, [site(b) for b in biomes])
               for name, (time, biomes) in SITES.items()]
    suites += [start_suite(i + 1, seed) for i, seed in enumerate(START_SEEDS)]
    for data in suites:
        path = SUITES / f"87-{data['suite']}.json"
        path.write_text(json.dumps(data, ensure_ascii=False, indent=1) + "\n", encoding="utf-8", newline="\n")
        print(path.name, len(data["harnesses"]))


if __name__ == "__main__":
    main()
