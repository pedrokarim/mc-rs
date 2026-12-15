"""Entités et mobs : suite de banc `entites`, écrite dans scripts/dev/bds_capture/harnesses/76-entites.json.

    python scripts/dev/entities_suite.py

Monde plat, joueur en créatif en (0,5 ; -60 ; 0,5), nuit fixe (les morts-vivants ne brûlent pas). Chaque harnais
commence par tuer les autres entités et finit par tuer la sienne : un mob hostile ne reste jamais en jeu après son
harnais.

- `invocation-<mob>` : `/summon` du mob à quatre blocs du joueur ; réponse (dont le nom du mob dans celle du `/kill`
  final) et AddActor (type, position, attributs, métadonnées hors valeurs tirées au hasard, NO_AI masqué). Les premiers
  pas ne sont pas comparés : en 6 s, un mob seul bouge trop peu chez BDS pour une statistique de dispersion.
- `oeuf-<mob>` : œuf d'apparition donné, tenu et utilisé sur le sol au même endroit ; AddActor comparé de même.
- `refus-<entité>` : entités que BDS ne crée pas par `/summon` (`is_summonable` faux dans leur définition) : la
  réponse d'échec est comparée.
- `source-<entité>` : entités créées par leur source (canne à pêche, œil de l'Ender, potion persistante, tir d'un
  mob) ; AddActor du type comparé. Pour un tir de mob, le joueur passe en survie avec Résistance 255 le temps du
  harnais, puis revient en créatif.

`build_inventory.py` lit les résultats : une entité dont un harnais `invocation-`, `refus-` ou `source-` passe est
vérifiée, un œuf dont le harnais `oeuf-` passe aussi. Méthode et résultats : dev-docs/38-PARITE-BDS.md, « Entités et
mobs ».
"""

import json
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
HARNESS = ROOT / "scripts/dev/bds_capture/harnesses/76-entites.json"

# Mobs : nom de commande, identifiant réseau attendu (AddActor), œuf, métadonnées tirées au hasard à ignorer.
# Valeurs tirées au hasard, retirées de la comparaison : clés 2 variante, 3 couleur, 43 variante de marque, 68 et 102
# commerce (métier), 75 force du lama, 82 motif du poisson tropical, 104 apparence ; vie du lama de marchand (`Attributes.*.Value`, 15 à 30).
MOBS = [
    ("axolotl", "minecraft:axolotl", "axolotl_spawn_egg", [2]),
    ("camel_husk", "minecraft:camel_husk", "camel_husk_spawn_egg", []),
    ("copper_golem", "minecraft:copper_golem", "copper_golem_spawn_egg", []),
    ("frog", "minecraft:frog", "frog_spawn_egg", [2]),
    ("frostbite", "minecraft:frostbite", "frostbite_spawn_egg", []),
    ("happy_ghast", "minecraft:happy_ghast", "happy_ghast_spawn_egg", []),
    ("nautilus", "minecraft:nautilus", "nautilus_spawn_egg", []),
    ("npc", "minecraft:npc", None, [2, 104]),
    ("parched", "minecraft:parched", "parched_spawn_egg", []),
    ("skeleton_horse", "minecraft:skeleton_horse", "skeleton_horse_spawn_egg", [38, 53, 54, "Attributes.*.Value"]),
    ("sulfur_cube", "minecraft:sulfur_cube", "sulfur_cube_spawn_egg", ["Position"]),
    ("tadpole", "minecraft:tadpole", "tadpole_spawn_egg", []),
    ("trader_llama", "minecraft:trader_llama", "trader_llama_spawn_egg", [2, 3, 75, "Attributes.*.Value", "Attributes.*.Max"]),
    ("zombie_nautilus", "minecraft:zombie_nautilus", "zombie_nautilus_spawn_egg", []),
    ("villager", "minecraft:villager_v2", "villager_spawn_egg", [2, 43, 68, 102, 104]),
    ("zombie_villager", "minecraft:zombie_villager_v2", "zombie_villager_spawn_egg", [2, 43, 68, 102, 104]),
]

# Œufs dont le mob existait déjà, mais que l'inventaire ne reliait pas à lui (nom d'œuf différent du type).
EXTRA_EGGS = [
    ("evoker_spawn_egg", "minecraft:evocation_illager", []),
    ("tropical_fish_spawn_egg", "minecraft:tropicalfish", [2, 3, 43, 82]),
]

# Entités que `/summon` refuse chez BDS (`is_summonable` faux).
REFUSED = [
    "agent", "area_effect_cloud", "breeze_wind_charge_projectile", "dragon_fireball", "eye_of_ender_signal",
    "fireball", "fishing_hook", "lingering_potion", "llama_spit", "ominous_item_spawner", "player",
    "shulker_bullet", "small_fireball", "tripod_camera", "wither_skull", "wither_skull_dangerous",
]

# Entités non vivantes que `/summon` crée.
SUMMONED_OBJECTS = ["ice_ball", "cushion"]

PLAYER = [0.5, -60, 0.5]
AT = [4.5, -60, 0.5]
GROUND = [4, -61, 0]
TOP = 1

KILL_OTHERS = {"command": "/kill @e[type=!player]"}

# Drapeau NO_AI (bit 16) : mc-rs le pose sur tous ses mobs pour que le client ne fasse pas tourner sa propre IA,
# BDS non. Écart connu (dev-docs/18-MOB-AI.md), masqué ici pour comparer les autres drapeaux.
NO_AI = 1 << 16


# Bits tirés au hasard, masqués : DOOR_BREAKER (drapeau 79, mot 92, bit 15), une fois sur dix à l'apparition ;
# BABY (bit 11) du cheval squelette, petit une fois sur cinq (son échelle et sa boîte sont retirées avec lui).
DOOR_BREAKER = {"EntityMetadata.92": 1 << 15}
MASKS = {
    "minecraft:frostbite": DOOR_BREAKER,
    "minecraft:zombie_villager_v2": DOOR_BREAKER,
    "minecraft:skeleton_horse": {"EntityMetadata.0": 1 << 11},
}


def addactor(actor, ignore_meta, mask_no_ai=True):
    ignore = [k if isinstance(k, str) else f"EntityMetadata.{k}" for k in ignore_meta]
    obs = {
        "packets": ["AddActor"],
        "actor_type": actor,
        "fields": ["EntityType", "Position", "Attributes", "EntityMetadata"],
        "tolerance": 0.01,
    }
    if ignore:
        obs["ignore"] = ignore
    mask = dict(MASKS.get(actor, {}))
    if mask_no_ai:
        mask["EntityMetadata.0"] = NO_AI
    if mask:
        obs["mask"] = mask
    return obs


def kill(name):
    return {"command": f"/kill @e[type={name}]"}


def invocation(name, actor, ignore_meta):
    return {
        "name": f"invocation-{name}",
        "domain": "entites",
        "description": f"/summon {name} à quatre blocs du joueur : réponse et AddActor.",
        "steps": [
            KILL_OTHERS,
            {"command": f"/summon {name} {AT[0]} {AT[1]} {AT[2]}"},
            {"wait": "3s"},
            kill(name),
        ],
        "compare": [
            {"packets": ["CommandOutput"], "fields": ["OutputMessages", "SuccessCount"]},
            addactor(actor, ignore_meta),
        ],
    }


def egg_harness(egg, actor, ignore_meta):
    kill_name = actor.removeprefix("minecraft:")
    return {
        "name": f"oeuf-{egg.removesuffix('_spawn_egg')}",
        "domain": "entites",
        "description": f"Œuf {egg} utilisé sur le sol devant le joueur : AddActor du mob.",
        "steps": [
            KILL_OTHERS,
            {"command": "/clear @s"},
            {"command": f"/give @s {egg} 1"},
            {"hotbar": 0},
            {"use": GROUND, "face": TOP},
            {"wait": "2s"},
            kill(kill_name),
        ],
        "compare": [addactor(actor, ignore_meta)],
    }


def refused(name):
    return {
        "name": f"refus-{name}",
        "domain": "entites",
        "description": f"/summon {name} : BDS refuse (entité qui n'est pas invocable).",
        "steps": [KILL_OTHERS, {"command": f"/summon {name} {AT[0]} {AT[1]} {AT[2]}"}],
        "compare": [{"packets": ["CommandOutput"], "fields": ["OutputMessages", "SuccessCount"]}],
    }


def summoned_object(name):
    actor = f"minecraft:{name}"
    return {
        "name": f"invocation-{name}",
        "domain": "entites",
        "description": f"/summon {name} en l'air : réponse et AddActor.",
        "steps": [
            KILL_OTHERS,
            {"command": f"/summon {name} {AT[0]} -55 {AT[2]}"},
            {"wait": "3s"},
            # BDS ne trouve pas le coussin par `@e[type=cushion]` (« noTargetMatch »), seulement par `type=!player`.
            KILL_OTHERS,
        ],
        "compare": [
            {"packets": ["CommandOutput"], "fields": ["OutputMessages", "SuccessCount"]},
            {"packets": ["AddActor"], "actor_type": actor, "fields": ["EntityType", "Position", "EntityMetadata.0"]},
        ],
    }


def thrown(name, item, look):
    """Objet lancé par le joueur (clic dans le vide) : AddActor de l'entité créée."""
    actor = f"minecraft:{name}"
    return {
        "name": f"source-{name}",
        "domain": "entites",
        "description": f"{item} utilisé dans le vide : AddActor de {name}.",
        "steps": [
            KILL_OTHERS,
            {"command": "/clear @s"},
            {"command": f"/give @s {item} 1"},
            {"hotbar": 0},
            {"look": look},
            {"use_air": True},
            {"wait": "3s"},
            {"look": [0, 0]},
        ],
        "compare": [{"packets": ["AddActor"], "actor_type": actor, "fields": ["EntityType", "EntityMetadata.0"]}],
    }


def shot(name, shooter, summon_at, extra=None, wait="8s"):
    """Projectile tiré par un mob sur le joueur (survie, Résistance 255) ou sur un autre mob."""
    actor = f"minecraft:{name}"
    steps = [
        KILL_OTHERS,
        # Le souffle d'un tir précédent (boule de feu du ghast) peut avoir déplacé le joueur hors de portée.
        {"command": f"/tp @s {PLAYER[0]} {PLAYER[1]} {PLAYER[2]}"},
        {"command": "/gamemode survival @s"},
        {"command": "/effect @s resistance 30 255 true"},
        {"command": f"/summon {shooter} {summon_at[0]} {summon_at[1]} {summon_at[2]}"},
    ]
    steps += extra or []
    steps += [{"wait": wait}, {"command": "/kill @e[type=!player]"}, {"command": "/gamemode creative @s"},
              {"command": "/effect @s clear"}]
    return {
        "name": f"source-{name}",
        "domain": "entites",
        "description": f"{shooter} qui tire : AddActor de {name}.",
        "steps": steps,
        "compare": [{"packets": ["AddActor"], "actor_type": actor, "fields": ["EntityType", "EntityMetadata.0"],
                     "order": "first"}],
    }


def main():
    harnesses = []
    for name, actor, egg, ignore_meta in MOBS:
        harnesses.append(invocation(name, actor, ignore_meta))
        if egg:
            harnesses.append(egg_harness(egg, actor, ignore_meta))
    for egg, actor, ignore_meta in EXTRA_EGGS:
        harnesses.append(egg_harness(egg, actor, ignore_meta))
    for name in SUMMONED_OBJECTS:
        harnesses.append(summoned_object(name))
    for name in REFUSED:
        harnesses.append(refused(name))
    harnesses += [
        thrown("fishing_hook", "fishing_rod", [0, 0]),
        thrown("lingering_potion", "lingering_potion", [-30, 0]),
        shot("small_fireball", "blaze", [8.5, -60, 0.5]),
        shot("fireball", "ghast", [14.5, -56, 0.5], wait="12s"),
        shot("shulker_bullet", "shulker", [6.5, -60, 0.5]),
        shot("breeze_wind_charge_projectile", "breeze", [8.5, -60, 0.5]),
        shot("wither_skull", "wither", [12.5, -58, 0.5], extra=[{"command": "/summon cow 8.5 -60 4.5"}], wait="14s"),
    ]
    suite = {
        "suite": "entites",
        "description": "Entités et mobs ajoutés ou reliés par le chantier « Entités et mobs manquants » : /summon, œufs "
        "d'apparition, refus de /summon, entités créées par leur source. Produite par scripts/dev/entities_suite.py.",
        "world": {"generator": "flat", "gamemode": "creative"},
        "setup": [
            {"console": "gamerule doDaylightCycle false"},
            {"console": "gamerule doWeatherCycle false"},
            {"console": "gamerule doMobSpawning false"},
            {"console": "gamerule randomTickSpeed 0"},
            # `/kill` ne laisse ni butin ni objet : la réponse du `/kill` d'ouverture du harnais suivant reste vide.
            {"console": "gamerule doMobLoot false"},
            {"console": "gamerule doEntityDrops false"},
            {"console": "time set 18000"},
            {"wait_chunks": 2},
            {"command": f"/tp @s {PLAYER[0]} {PLAYER[1]} {PLAYER[2]}"},
            {"command": "/kill @e[type=!player]"},
            {"wait": "1s"},
        ],
        "harnesses": harnesses,
    }
    HARNESS.write_text(json.dumps(suite, ensure_ascii=False, indent=1) + "\n", encoding="utf-8")
    print(f"{len(harnesses)} harnais -> {HARNESS.relative_to(ROOT)}")


if __name__ == "__main__":
    main()
