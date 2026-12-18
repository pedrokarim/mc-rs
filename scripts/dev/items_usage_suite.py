"""Usage des objets : suite de banc `objets` tirée du classement de `dev-docs/inventaire/objets.toml`.

    python scripts/dev/items_usage_suite.py
        vérifie le classement contre les composants de l'ItemRegistry de BDS, puis écrit
        scripts/dev/bds_capture/harnesses/75-objets.json

Chaque objet passe par un harnais `pile-NN` (/give d'une pile de plus que sa taille maximale attendue, inventaire
et réponse comparés), puis par le geste de sa catégorie :

- ingrédients et objets affichés par le client : `ramassage-NN`, neuf objets jetés d'un coup puis ramassés ;
- les autres : un harnais par objet, nommé `<catégorie>-<objet>` (les pièces d'armure d'un même matériau
  partagent `armure-<matériau>`), où l'objet est utilisé comme le ferait un joueur en survie.

Le joueur reste en (0,5 ; 200 ; 0,5), sur un sol de pierre en y = 198 et 199. Le bloc visé est T = (2, 199, 0),
ou A = (2, 200, 0) juste au-dessus ; un harnais qui touche aux blocs remet d'abord la zone x 1 à 3, z -1 à 1 en
état. `build_inventory.py` lit les résultats : un objet couvert par un harnais d'usage de sa catégorie (nom qui
commence par l'identifiant de la catégorie) et par son harnais de pile est vérifié. Méthode et résultats :
dev-docs/38-PARITE-BDS.md, « Usage des objets ».
"""

import json
import math
import tomllib
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
CLASSES = ROOT / "dev-docs/inventaire/objets.toml"
HARNESS = ROOT / "scripts/dev/bds_capture/harnesses/75-objets.json"
REGISTRY = ROOT / "crates/mc-rs-server/data/vanilla_items.nbt"

# Composants de l'ItemRegistry qui fixent la catégorie : un objet qui en a un doit y être classé.
COMPONENT_CLASSES = [
    ("minecraft:food", "nourriture"),
    ("minecraft:bundle_interaction", "sac"),
    ("minecraft:kinetic_weapon", "lance"),
    ("minecraft:throwable", "projectile"),
]

# Catégories dont les objets ne s'empilent pas : la pile d'essai fait 2 objets, sinon 17 (assez pour distinguer
# des piles de 1, 16 et 64 sans dépasser deux cases).
UNSTACKABLE = {"armure", "outil", "arme", "lance", "sac", "disque", "equipement-de-monture"}
UNSTACKABLE_ITEMS = {
    "water_bucket", "lava_bucket", "milk_bucket", "powder_snow_bucket", "axolotl_bucket", "cod_bucket",
    "pufferfish_bucket", "salmon_bucket", "tadpole_bucket", "tropical_fish_bucket", "sulfur_cube_bucket",
    "potion", "splash_potion", "lingering_potion", "mushroom_stew", "beetroot_soup", "rabbit_stew",
    "suspicious_stew", "minecart", "chest_minecart", "hopper_minecart", "tnt_minecart", "command_block_minecart",
    "fishing_rod", "carrot_on_a_stick", "warped_fungus_on_a_stick", "spyglass", "goat_horn", "totem_of_undying",
    "writable_book", "enchanted_book", "cake", "flint_and_steel", "shears", "brush", "elytra", "saddle",
}

T = [2, 199, 0]
A = [2, 200, 0]
REGION = {"from": [1, 198, -1], "to": [3, 202, 1]}
WEST = 4  # face ouest : celle que le joueur, en x = 0,5, voit d'un bloc en x = 2.
TOP = 1
EAST = 5


# ── Lecture du NBT réseau de l'ItemRegistry (composants des objets) ──────────────────────────────────────────


def read_network_nbt(data):
    def uvar(i):
        r = s = 0
        while True:
            b = data[i]
            i += 1
            r |= (b & 0x7F) << s
            s += 7
            if not b & 0x80:
                return r, i

    def svar(i):
        r, i = uvar(i)
        return (r >> 1) ^ -(r & 1), i

    def string(i):
        n, i = uvar(i)
        return data[i : i + n].decode("utf-8", "replace"), i + n

    def payload(t, i):
        if t == 1:
            return data[i], i + 1
        if t == 2:
            return None, i + 2
        if t in (3, 4):
            return svar(i)
        if t == 5:
            return None, i + 4
        if t == 6:
            return None, i + 8
        if t == 7:
            n, i = svar(i)
            return None, i + n
        if t == 8:
            return string(i)
        if t == 9:
            et = data[i]
            n, i = svar(i + 1)
            out = []
            for _ in range(n):
                v, i = payload(et, i)
                out.append(v)
            return out, i
        if t == 10:
            out = {}
            while True:
                tt = data[i]
                i += 1
                if tt == 0:
                    return out, i
                k, i = string(i)
                out[k], i = payload(tt, i)
        if t == 11:
            n, i = svar(i)
            for _ in range(n):
                _, i = svar(i)
            return None, i
        raise ValueError(f"type NBT {t}")

    _, i = string(1)
    root, _ = payload(data[0], i)
    return root


def components():
    root = read_network_nbt(REGISTRY.read_bytes())
    return {name: (entry.get("data") or {}).get("components") or {} for name, entry in root.items()}


def check_classes(categories):
    """Le classement respecte les composants de BDS ; chaque objet n'est classé qu'une fois."""
    seen = {}
    for cat in categories:
        for item in cat["items"]:
            assert item not in seen, f"{item} classé deux fois ({seen[item]}, {cat['id']})"
            seen[item] = cat["id"]
    comps = components()
    for item, cat in seen.items():
        c = comps.get("minecraft:" + item, {})
        for component, expected in COMPONENT_CLASSES:
            if component in c:
                assert cat == expected, f"{item} a {component} : catégorie {expected} attendue, pas {cat}"
                break
        else:
            if "minecraft:seed" in c:
                assert cat == "graine", f"{item} a minecraft:seed : catégorie graine attendue, pas {cat}"
    return seen


# ── Étapes ──────────────────────────────────────────────────────────────────────────────────────────────────


def cmd(text):
    return {"command": text}


def wait(d):
    return {"wait": d}


def give(item, count=1):
    return cmd(f"/give @s {item} {count}")


def reset_area():
    return [cmd("/fill 1 198 -1 3 199 1 stone"), cmd("/fill 1 200 -1 3 202 1 air")]


def prelude(blocks=False):
    # Deuxième `/kill` après 200 ms : l'objet qu'une entité tuée lâche au tick suivant (wagonnet chez mc-rs) serait
    # sinon ramassé après le `/clear` et prendrait la case de l'objet donné.
    steps = [cmd("/kill @e[type=!player]"), wait("200ms"), cmd("/kill @e[type=!player]"), cmd("/clear @s")]
    return steps + (reset_area() if blocks else [])


def setblock(pos, block):
    return cmd(f"/setblock {pos[0]} {pos[1]} {pos[2]} {block}")


def use(pos, face):
    return {"use": pos, "face": face}


INVENTORY = {"inventory": True}
BLOCKS = {"blocks": REGION}
# Sons autour du joueur : ceux d'entités lointaines (mobs nés avec le terrain) n'entrent pas.
NEAR = {"from": [-10, 190, -10], "to": [10, 215, 10]}


def added(actor, extra_fields=()):
    """AddActor du type `actor` : type et métadonnées choisies, puis position à 0,3 près."""
    return [
        {"packets": ["AddActor"], "actor_type": actor, "fields": ["EntityType", *extra_fields]},
        {"label": f"AddActor {actor}, position", "packets": ["AddActor"], "actor_type": actor,
         "fields": ["Position"], "tolerance": 0.3},
    ]


SOUNDS = {"packets": ["LevelSoundEvent"], "fields": ["SoundType"], "order": "any", "within": NEAR}


# Étapes qui font le geste mesuré : tout ce qui les précède est mise en place, jouée avant la fenêtre.
GESTURES = {"use", "use_air", "eat", "attack", "interact", "break", "stack", "release", "sneak", "place"}


HOME = "0.5 200 0.5"


def harness(name, description, steps, compare, settle=None, prepare=None, domain="objets"):
    """Harnais ; sans `prepare` explicite, les étapes avant le premier geste deviennent la mise en place."""
    if prepare is None:
        first = next(i for i, st in enumerate(steps) if GESTURES & st.keys())
        prepare, steps = steps[:first], steps[first:]
    # Joueur ramené sur la plateforme : un harnais précédent a pu le déplacer (fruit de chorus, perle, recul).
    prepare = [{"command": f"/tp @s {HOME}"}, *prepare]
    h = {"name": name, "domain": domain, "description": description, "prepare": prepare, "steps": steps,
         "compare": compare}
    if settle:
        h["settle"] = settle
    return h


# ── Gestes par catégorie ────────────────────────────────────────────────────────────────────────────────────


def pile_harnesses(items, cat_of):
    out = []
    for n in range(0, len(items), 12):
        batch = items[n : n + 12]
        steps = []
        for item in batch:
            unstackable = item.endswith(("_boat", "_raft", "_banner_pattern")) or item in UNSTACKABLE_ITEMS
            count = 2 if cat_of[item] in UNSTACKABLE or unstackable else 17
            steps.append(give(item, count))
        out.append(harness(
            f"pile-{n // 12 + 1:02d}",
            "Pile reçue par /give, deux objets pour ceux qui ne s'empilent pas, 17 pour les autres : "
            + ", ".join(batch) + ".",
            steps,
            [{"packets": ["CommandOutput"], "fields": ["OutputMessages", "SuccessCount"]}, SOUNDS, INVENTORY],
            prepare=[cmd("/clear @s")],
        ))
    return out


def pickup_harnesses(items):
    out = []
    for n in range(0, len(items), 9):
        batch = items[n : n + 9]
        steps = [*prelude(), cmd("/tp @s 0.5 200 0.5")]
        steps += [give(item) for item in batch]
        steps += [
            {"look": [0, 0]},
            {"stack": [{"type": "drop", "count": 1, "src": [28, i]} for i in range(len(batch))]},
            # Un objet jeté ne se ramasse qu'au bout de 2 s : 2,5 s d'attente, puis une seconde sur chacune des deux
            # cases où retombent les objets (la vitesse du jet est tirée au hasard, un objet passait parfois la
            # première).
            wait("2500ms"),
            cmd("/tp @s 0.5 200 2"),
            wait("1s"),
            cmd("/tp @s 0.5 200 4"),
            wait("1s"),
            cmd("/tp @s 0.5 200 0.5"),
        ]
        out.append(harness(
            f"ramassage-{n // 9 + 1:02d}",
            "Objets jetés devant le joueur d'une seule demande de pile, puis ramassés : " + ", ".join(batch) + ".",
            steps,
            [
                {"label": "objets au sol", "packets": ["AddItemActor"], "fields": ["Item.Stack"], "order": "any"},
                {"label": "ramassages", "packets": ["TakeItemActor"], "order": "count"},
                INVENTORY,
            ],
        ))
    return out


# Effets tirés au hasard (PMMP, BDS) ou téléportation : seuls la faim, la saturation et l'inventaire comptent.
RANDOM_FOOD = {"chicken", "rotten_flesh", "poisonous_potato", "chorus_fruit"}


def food_harness(item, cat="nourriture"):
    compare = [
        {"attributes": ["minecraft:player.hunger", "minecraft:player.saturation"], "tolerance": 0.6},
        INVENTORY,
    ]
    if item not in RANDOM_FOOD:
        compare.insert(1, {"packets": ["MobEffect"], "where": {"EntityRuntimeID": "$self"},
                           "fields": ["Operation", "EffectType", "Amplifier", "Duration"], "order": "any"})
    return harness(
        f"{cat}-{item}",
        f"{item} mangé ou bu après 8 s de faim au niveau 256, qui vident la jauge et la saturation (1,28 "
        "d'épuisement par tick, 160 au plus à dépenser) : faim, saturation, effets reçus, objet rendu.",
        # Une faim partielle dépendait du tick où tombent les commandes (jusqu'à 11 points d'écart d'un lancement
        # à l'autre) ; vidée jusqu'à 0, elle part du même point sur les deux serveurs.
        [*prelude(), give(item), {"hotbar": 0}, cmd("/effect @s hunger 8 255"), wait("8500ms"),
         cmd("/effect @s clear"), {"eat": True}],
        compare,
    )


PLANT_ON = {
    "wheat_seeds": "farmland", "beetroot_seeds": "farmland", "melon_seeds": "farmland", "pumpkin_seeds": "farmland",
    "torchflower_seeds": "farmland", "pitcher_pod": "farmland", "carrot": "farmland", "potato": "farmland",
    "sweet_berries": "grass_block",
}


def plant_harness(item, cat):
    if item == "glow_berries":
        ceiling = [2, 202, 0]
        steps = [*prelude(True), setblock(ceiling, "stone"), give(item), {"hotbar": 0}, use(ceiling, 0)]
        where = "sous la pierre en (2, 202, 0)"
    else:
        steps = [*prelude(True), setblock(T, PLANT_ON[item]), give(item), {"hotbar": 0}, use(T, TOP)]
        where = f"sur {PLANT_ON[item]}"
    name = f"{cat}-plante-{item}" if cat != "graine" else f"graine-{item}"
    # La liane des cavernes prend un âge au hasard (`growing_plant_age`) : seul le nom du bloc se compare.
    blocks = {"blocks": {**REGION, "names_only": True}} if item == "glow_berries" else BLOCKS
    return harness(name, f"{item} planté {where} : bloc posé, objet retiré.", steps, [blocks, SOUNDS, INVENTORY])


ARMOR_GROUPS = ["leather", "chainmail", "iron", "golden", "diamond", "netherite", "copper"]


def armor_harnesses(items):
    out = []
    groups = {m: [i for i in items if i.startswith(m + "_")] for m in ARMOR_GROUPS}
    groups["autres"] = [i for i in items if not any(i in g for g in groups.values())]
    for material, pieces in groups.items():
        steps = [*prelude()]
        steps += [give(p) for p in pieces]
        for slot in range(len(pieces)):
            steps += [{"hotbar": slot}, {"use_air": True}, wait("300ms")]
        out.append(harness(
            f"armure-{material}",
            "Pièces portées d'un clic dans le vide, une à une : " + ", ".join(pieces) + ".",
            steps,
            [SOUNDS, INVENTORY],
        ))
    return out


THROWN = {
    "snowball": "minecraft:snowball", "egg": "minecraft:egg", "blue_egg": "minecraft:egg",
    "brown_egg": "minecraft:egg", "ender_pearl": "minecraft:ender_pearl",
    "experience_bottle": "minecraft:xp_bottle", "splash_potion": "minecraft:splash_potion",
    "lingering_potion": "minecraft:lingering_potion", "wind_charge": "minecraft:wind_charge_projectile",
    "ender_eye": "minecraft:eye_of_ender_signal", "ice_ball": None,
}


# Lancers de fioles à d'autres regards que -10° : BDS relève la potion de 20° × cos(regard), rien tout droit vers le
# bas (nom du harnais, regard, ce qu'on attend).
FLASK_PITCHES = {
    "splash_potion": [("vers-le-bas", 60, "regard 60° sous l'horizon : la potion part 50° sous l'horizon "
                                          "(relèvement de 20° × cos 60°)")],
    "lingering_potion": [("a-la-verticale", 90, "regard tout droit vers le bas : la potion part tout droit, sans "
                                                "relèvement")],
}


def throw_harness(item, suffix=None, pitch=-10, aim=None):
    actor = THROWN[item]
    compare = [{"label": "entités créées", "packets": ["AddActor"], "fields": ["EntityType"], "order": "set"}]
    if actor:
        compare = added(actor) + [
            {"label": f"AddActor {actor}, vitesse", "packets": ["AddActor"], "actor_type": actor,
             "fields": ["Velocity"], "tolerance": 0.05 if suffix is None else 0.01},
        ]
    return harness(
        f"projectile-{item}" + (f"-{suffix}" if suffix else ""),
        f"{item} lancé d'un clic dans le vide, "
        + (aim or "regard 10° au-dessus de l'horizon : entité créée, son, objet retiré") + ".",
        [*prelude(), give(item), {"hotbar": 0}, {"look": [pitch, 0]}, wait("200ms"), {"use_air": True}],
        compare + [SOUNDS, INVENTORY],
        settle="1500ms",
    )


TOOL_TARGETS = {
    "axe": ("oak_log", A, WEST, "écorce retirée d'une bûche de chêne"),
    "shovel": ("grass_block", T, TOP, "chemin tracé dans l'herbe"),
    "hoe": ("dirt", T, TOP, "terre labourée"),
}


# Vitesse de minage des pioches (rang de l'outil) : la pierre (dureté 1,5) casse en 1,5 × 1,5 / vitesse secondes.
PICKAXE_SPEED = {"wooden": 2, "stone": 4, "copper": 5, "iron": 6, "diamond": 8, "netherite": 9, "golden": 12}


def break_ticks(item):
    """CrackBreak à envoyer avant la prédiction pour qu'elle tombe au pas où la progression atteint 1 (BDS compte
    un pas par PlayerAuthInput, StartBreak compris : dev-docs/36, « Durée du cassage »). Plus de pas laisserait
    BDS casser lui-même la pierre et garder le cassage en cours : il détruirait ensuite tout bloc posé au même
    endroit, dans les harnais suivants."""
    duration = 1.5 * 1.5 * 20 / PICKAXE_SPEED[item.removesuffix("_pickaxe")]
    return math.ceil(duration - 1e-9) - 2


def tool_harness(item):
    kind = item.rsplit("_", 1)[-1]
    if kind in TOOL_TARGETS:
        block, pos, face, what = TOOL_TARGETS[kind]
        steps = [*prelude(True), setblock(pos, block), give(item), {"hotbar": 0}, use(pos, face)]
        description = f"{item} utilisé sur {block} : {what}, usure."
    elif kind == "pickaxe":
        # Une pierre par pioche, à l'ouest du joueur : quand BDS finit le cassage avant la prédiction du bot, il
        # garde le cassage en cours et détruit tout bloc posé ensuite au même endroit.
        target = [-2, 200, list(PICKAXE_SPEED).index(item.removesuffix("_pickaxe")) - 3]
        steps = [*prelude(True), setblock(target, "stone"), give(item), {"hotbar": 0},
                 {"break": target, "face": EAST, "ticks": break_ticks(item)}]
        description = f"Pierre cassée avec {item}, prédiction au pas où le cassage finit : bloc, usure."
        return harness(f"outil-{item}", description, steps,
                       [{"blocks": {"from": [target[0], 199, target[2]], "to": [target[0], 201, target[2]]}},
                        SOUNDS, INVENTORY])
    elif item == "shears":
        steps = [*prelude(True), setblock(A, "pumpkin"), give(item), {"hotbar": 0}, use(A, WEST)]
        description = "Citrouille taillée aux cisailles : citrouille sculptée, graines, usure."
    elif item == "flint_and_steel":
        steps = [*prelude(True), give(item), {"hotbar": 0}, use(T, TOP)]
        description = "Feu allumé au briquet sur la pierre : feu, son, usure."
    elif item == "brush":
        steps = [*prelude(True), setblock(A, "suspicious_sand"), give(item), {"hotbar": 0}, use(A, WEST)]
        description = "Pinceau passé une fois sur du sable suspect."
    else:
        raise ValueError(item)
    compare = [BLOCKS, SOUNDS, INVENTORY]
    if item == "shears":
        compare.insert(1, {"label": "objets lâchés", "packets": ["AddItemActor"], "fields": ["Item.Stack"],
                           "order": "any"})
    return harness(f"outil-{item}", description, steps, compare, settle="1500ms")


def melee_harness(item, cat):
    return harness(
        f"{cat}-{item}",
        f"Un cochon frappé avec {item} : coup reçu, usure.",
        [*prelude(), give(item), {"hotbar": 0}, cmd("/summon pig 2.5 200 0.5"), wait("200ms"),
         {"attack": "minecraft:pig"}],
        [{"packets": ["ActorEvent"], "actor_type": "minecraft:pig", "fields": ["EventType"], "order": "set"},
         SOUNDS, INVENTORY],
        settle="1500ms",
    )


def weapon_harness(item):
    if item == "bow":
        steps = [*prelude(), give(item), give("arrow", 4), {"hotbar": 0}, {"look": [-10, 0]},
                 {"use_air": True}, wait("1s"), {"release": True}]
        return harness("arme-bow", "Arc bandé 1 s puis relâché : flèche, son, usure.", steps,
                       added("minecraft:arrow") + [SOUNDS, INVENTORY], settle="1500ms")
    if item == "crossbow":
        steps = [*prelude(), give(item), give("arrow", 4), {"hotbar": 0}, {"look": [-10, 0]},
                 {"use_air": True}, wait("1600ms"), {"release": True}, wait("300ms"), {"use_air": True}]
        return harness("arme-crossbow", "Arbalète chargée 1,6 s, puis tir d'un second clic : flèche, sons, usure.",
                       steps, added("minecraft:arrow") + [SOUNDS, INVENTORY], settle="1500ms")
    if item == "trident":
        steps = [*prelude(), give(item), {"hotbar": 0}, {"look": [-10, 0]}, {"use_air": True}, wait("1s"),
                 {"release": True}]
        return harness("arme-trident", "Trident tenu 1 s puis lancé : trident lancé, son, objet retiré.", steps,
                       added("minecraft:thrown_trident") + [SOUNDS, INVENTORY], settle="1500ms")
    if item == "shield":
        steps = [*prelude(), give(item), {"hotbar": 0}, {"sneak": True}, wait("500ms"), {"sneak": False}]
        return harness("arme-shield", "Bouclier levé en s'accroupissant : drapeaux du joueur.", steps,
                       [{"label": "bouclier levé (drapeau Blocking)", "packets": ["SetActorData"],
                         "where": {"EntityRuntimeID": "$self"}, "fields": ["EntityMetadata.92"], "present": True,
                         "bits": {"EntityMetadata.92": [8]}, "order": "set"},
                        INVENTORY])
    return melee_harness(item, "arme")


FISH = {
    "cod_bucket": "minecraft:cod", "salmon_bucket": "minecraft:salmon", "pufferfish_bucket": "minecraft:pufferfish",
    "tropical_fish_bucket": "minecraft:tropicalfish", "axolotl_bucket": "minecraft:axolotl",
    "tadpole_bucket": "minecraft:tadpole", "sulfur_cube_bucket": "minecraft:sulfur_cube",
}


def bucket_harness(item):
    hole = [2, 198, 0]
    if item == "milk_bucket":
        return food_harness(item, "seau")
    if item == "bucket":
        steps = [*prelude(True), setblock(T, "water"), give(item), {"hotbar": 0}, use(T, TOP)]
        return harness("seau-bucket", "Eau puisée au seau dans un trou d'un bloc : bloc vidé, seau d'eau.", steps,
                       [BLOCKS, SOUNDS, INVENTORY])
    steps = [*prelude(True), setblock(T, "air"), give(item), {"hotbar": 0}, use(hole, TOP)]
    compare = [BLOCKS, SOUNDS, INVENTORY]
    if item in FISH:
        compare = added(FISH[item]) + compare
    return harness(f"seau-{item}", f"{item} vidé dans un trou d'un bloc en {T} : bloc posé, entité, seau rendu.",
                   steps, compare, settle="1500ms")


ENTITY_OF = {"armor_stand": "minecraft:armor_stand", "end_crystal": "minecraft:ender_crystal"}


def placed_entity_harness(item):
    if item.endswith(("_chest_boat", "_chest_raft")):
        actor, extra = "minecraft:chest_boat", ["EntityMetadata.2"]
    elif item.endswith(("_boat", "_raft")):
        actor, extra = "minecraft:boat", ["EntityMetadata.2"]
    elif item.endswith("minecart"):
        actor, extra = "minecraft:" + item, []
    elif item.endswith("_cushion"):
        actor, extra = "minecraft:cushion", []
    else:
        actor, extra = ENTITY_OF.get(item), []
    if item.endswith("minecart"):
        # Clic au ras du rail (hauteur 0,125) : BDS refuse un clic hors de la forme du bloc.
        steps = [*prelude(True), setblock(A, "rail"), give(item), {"hotbar": 0}, {**use(A, TOP), "at": [0.5, 0.125, 0.5]}]
        where = "sur un rail"
    elif item == "end_crystal":
        steps = [*prelude(True), setblock(T, "obsidian"), give(item), {"hotbar": 0}, use(T, TOP)]
        where = "sur l'obsidienne"
    elif item == "painting":
        wall = [3, 200, 0]
        steps = [*prelude(True), setblock(wall, "stone"), give(item), {"hotbar": 0}, use(wall, WEST)]
        return harness("pose-d-entite-painting",
                       "Peinture accrochée au mur en (3, 200, 0) : face et nombre de peintures (le motif est tiré au "
                       "hasard).",
                       steps,
                       [{"packets": ["AddPainting"], "fields": ["Direction"]}, SOUNDS, INVENTORY])
    else:
        steps = [*prelude(True), give(item), {"hotbar": 0}, use(T, TOP)]
        where = "sur la pierre"
    return harness(f"pose-d-entite-{item}", f"{item} posé {where} : entité créée, objet retiré.", steps,
                   added(actor, extra) + [SOUNDS, INVENTORY])


def placed_block_harness(item):
    if item == "sugar_cane":
        steps = [*prelude(True), setblock(T, "sand"), setblock([3, 199, 0], "water"), give(item), {"hotbar": 0},
                 use(T, TOP)]
        where = "sur le sable, à côté de l'eau"
    elif item == "cocoa_beans":
        steps = [*prelude(True), setblock(A, "jungle_log"), give(item), {"hotbar": 0}, use(A, 2)]
        where = "contre la face nord d'une bûche d'acajou"
    else:
        steps = [*prelude(True), give(item), {"hotbar": 0}, use(T, TOP)]
        where = "sur la pierre"
    return harness(f"pose-de-bloc-{item}", f"{item} posé {where} : bloc posé, son, objet retiré.", steps,
                   [BLOCKS, SOUNDS, INVENTORY])


def disc_harness(item):
    steps = [*prelude(True), setblock(A, "jukebox"), give(item), {"hotbar": 0}, use(A, WEST)]
    return harness(f"disque-{item}", f"{item} posé dans un juke-box : son du disque, objet retiré.", steps,
                   [{"packets": ["LevelSoundEvent"], "fields": ["SoundType", "Position"], "order": "any"},
                    {"label": "tuile du juke-box", "packets": ["BlockActorData"], "fields": ["NBTData.RecordItem.Name"]},
                    INVENTORY])


def dye_harness(item):
    # La laine d'un mouton invoqué est tirée au hasard (blanc, gris, noir, brun…) : il est d'abord teint en rouge
    # (en bleu pour la teinture rouge), pour partir de la même couleur sur les deux serveurs.
    base = "blue_dye" if item == "red_dye" else "red_dye"
    prepare = [*prelude(), give(base), give(item), {"hotbar": 0}, cmd("/summon sheep 2.5 200 0.5"), wait("200ms"),
               {"interact": "minecraft:sheep"}, wait("300ms"), {"hotbar": 1}]
    steps = [{"interact": "minecraft:sheep"}]
    return harness(f"teinture-{item}", f"Mouton teint en {base.removesuffix('_dye')} puis avec {item} : couleur du "
                   "mouton, teinture retirée.",
                   steps,
                   [{"label": "couleur du mouton", "packets": ["SetActorData"], "actor_type": "minecraft:sheep",
                     "fields": ["EntityMetadata.3"], "present": True, "order": "set"},
                    INVENTORY], prepare=prepare)


# Ce que l'objet change sur le cochon : drapeau sellé (8), drapeau tenu en laisse (30), nom (clé 4).
ENTITY_FIELDS = {
    "saddle": ("drapeau sellé", "EntityMetadata.0", [8]),
    "lead": ("drapeau tenu en laisse", "EntityMetadata.0", [30]),
    "name_tag": ("nom", "EntityMetadata.4", None),
}


def entity_use_harness(item, cat):
    mob = {"warped_fungus_on_a_stick": "strider"}.get(item, "pig")
    steps = [*prelude(), give(item), {"hotbar": 0}, cmd(f"/summon {mob} 2.5 200 0.5"), wait("200ms")]
    if item in ("carrot_on_a_stick", "warped_fungus_on_a_stick"):
        # Zone remise à neuf pour le cochon : celui de BDS se noyait dans l'eau laissée par un harnais précédent et
        # mourait avant d'être sellé. L'arpenteur ne se noie pas, et BDS ne le relevait plus après la remise à neuf.
        # Adulte forcé : `/summon` donne un petit arpenteur une fois sur deux et un porcelet une fois sur vingt
        # (`minecraft:entity_spawned` de strider.json et pig.json, bedrock-samples 1.26.70.3), qui ne se sellent pas.
        adult = {"strider": "spawn_adult", "pig": "minecraft:spawn_adult"}[mob]
        steps = [*prelude(item == "carrot_on_a_stick"), give("saddle"), give(item), {"hotbar": 0},
                 cmd(f"/summon {mob} 2.5 200 0.5 {adult}"),
                 wait("200ms"), {"interact": f"minecraft:{mob}"}, wait("300ms"), {"hotbar": 1},
                 {"interact": f"minecraft:{mob}"}, wait("500ms"), {"use_air": True}]
        description = f"{mob} sellé, monté, puis {item} utilisé : monture, accélération, usure."
        compare = [{"packets": ["SetActorLink"], "fields": ["EntityLink.Type"]}, SOUNDS, INVENTORY]
    else:
        # Le cochon de BDS se promène : il sortait parfois de portée avant le clic, et ses drapeaux repartaient à
        # chaque pas. Il est invoqué avant la fenêtre de comparaison et immobilisé par Lenteur 255.
        prepare = [*steps, cmd(f"/effect @e[type={mob}] slowness 30 255 true"), wait("300ms")]
        steps = [{"interact": f"minecraft:{mob}"}]
        description = f"{item} utilisé sur un {mob} immobile : état du {mob}, objet retiré ou gardé."
        # Seul le drapeau propre à l'objet compte : mc-rs pose NO_AI (16) sur ses mobs, choix du chantier des mobs
        # (entity.rs), et BDS lève Moving (34) quand le mob marche.
        label, field, bits = ENTITY_FIELDS[item]
        state = {"label": f"{label} du {mob}", "packets": ["SetActorData"], "actor_type": f"minecraft:{mob}",
                 "fields": [field], "present": True, "order": "last"}
        if bits:
            state["bits"] = {field: bits}
        return harness(f"{cat}-{item}", description, steps, [state, SOUNDS, INVENTORY], prepare=prepare,
                       settle="1500ms")
    return harness(f"{cat}-{item}", description, steps, compare, settle="1500ms")


def mount_gear_harness(item):
    if item == "saddle":
        return entity_use_harness(item, "equipement-de-monture")
    if item == "wolf_armor":
        # Os retirés après l'apprivoisement : leur nombre dépend du hasard, chez BDS comme chez mc-rs.
        mob, prep = "wolf", [give("bone", 64), {"hotbar": 1}, {"tame": "minecraft:wolf"}, cmd("/clear @s bone"),
                             {"hotbar": 0}]
        # Adulte forcé : `/summon wolf` donne un louveteau une fois sur dix, qui ne porte pas d'armure.
        summon = "/summon wolf 2.5 200 0.5 minecraft:spawn_wild_adult"
    elif item.endswith("_horse_armor"):
        mob, prep, summon = "horse", [], "/summon horse 2.5 200 0.5 minecraft:on_tame"
    elif item.endswith("_nautilus_armor"):
        mob, prep, summon = "nautilus", [], "/summon nautilus 2.5 200 0.5 minecraft:on_tame"
    else:
        mob, prep, summon = "happy_ghast", [], "/summon happy_ghast 5.5 200 0.5"
    steps = [*prelude(), give(item), cmd(summon), wait("200ms"), *prep, {"hotbar": 0},
             {"interact": f"minecraft:{mob}"}]
    return harness(
        f"equipement-de-monture-{item}",
        f"{item} mis à un {mob} ({summon}) : équipement envoyé, objet retiré.",
        steps,
        [{"packets": ["MobArmorEquipment"], "actor_type": f"minecraft:{mob}", "order": "last"}, SOUNDS, INVENTORY],
        settle="1500ms",
    )


def block_use_harness(item):
    if item == "bone_meal":
        steps = [*prelude(True), setblock(T, "sand"), setblock([3, 199, 0], "water"), setblock(A, "reeds"),
                 give(item), {"hotbar": 0}, use(A, WEST)]
        description = "Poudre d'os sur une canne à sucre : canne poussée, objet retiré."
    elif item == "honeycomb":
        steps = [*prelude(True), setblock(A, "copper_block"), give(item), {"hotbar": 0}, use(A, WEST)]
        description = "Rayon de miel sur un bloc de cuivre : cuivre ciré."
    elif item == "glass_bottle":
        steps = [*prelude(True), setblock(T, "water"), give(item), {"hotbar": 0}, use(T, TOP)]
        description = "Fiole remplie dans l'eau : fiole d'eau."
    elif item == "compass":
        # Le vrai client demande la position de la magnétite quand il tient la boussole liée ; le bot le fait à sa
        # place (poignée 1, la première donnée par le serveur).
        steps = [*prelude(True), setblock(A, "lodestone"), give(item), {"hotbar": 0}, use(A, WEST), wait("300ms"),
                 {"send": {"packet": "PositionTrackingDBClientRequest",
                           "fields": {"RequestAction": 0, "TrackingID": 1}}}]
        return harness("sur-bloc-compass", "Boussole liée à une magnétite, puis position de la magnétite demandée. "
                       "Blocs, sons, inventaire et réponse du serveur comparés.", steps,
                       [BLOCKS, SOUNDS, INVENTORY,
                        {"packets": ["PositionTrackingDBServerBroadcast"],
                         "fields": ["BroadcastAction", "TrackingID", "Payload"]}], settle="1500ms")
    elif item in ("trial_key", "ominous_trial_key"):
        vault = 'vault ["ominous"=true]' if item == "ominous_trial_key" else "vault"
        steps = [*prelude(True), setblock(A, vault), give(item), {"hotbar": 0}, use(A, WEST)]
        description = f"{item} insérée dans un coffre-fort ({vault})."
    elif item == "firework_rocket":
        steps = [*prelude(True), give(item), {"hotbar": 0}, use(T, TOP)]
        return harness("sur-bloc-firework_rocket", "Fusée lancée sur la pierre : fusée créée, son, objet retiré.",
                       steps, added("minecraft:fireworks_rocket") + [SOUNDS, INVENTORY], settle="1500ms")
    elif item in ("ink_sac", "glow_ink_sac"):
        steps = [*prelude(True), setblock(A, 'standing_sign ["ground_sign_direction"=12]'), give(item),
                 {"hotbar": 0}, use(A, WEST)]
        description = f"{item} sur un panneau vierge."
    elif item == "fire_charge":
        steps = [*prelude(True), give(item), {"hotbar": 0}, use(T, TOP)]
        description = "Boule de feu sur la pierre : feu allumé."
    else:
        raise ValueError(item)
    return harness(f"sur-bloc-{item}", description + " Blocs, sons et inventaire comparés.", steps,
                   [BLOCKS, SOUNDS, INVENTORY], settle="1500ms")


def air_use_harness(item):
    if item in ("potion", "ominous_bottle"):
        return food_harness(item, "dans-le-vide")
    base = [*prelude(), give(item), {"hotbar": 0}, {"look": [-10, 0]}]
    if item == "totem_of_undying":
        return harness("dans-le-vide-totem_of_undying",
                       "Totem tenu, 40 points de dégâts : animation du totem, effets, totem retiré.",
                       [cmd("/damage @s 40")],
                       [{"packets": ["ActorEvent"], "where": {"EntityRuntimeID": "$self"}, "fields": ["EventType"],
                         "order": "set"},
                        {"packets": ["MobEffect"], "where": {"EntityRuntimeID": "$self"},
                         "fields": ["Operation", "EffectType", "Amplifier", "Duration"], "order": "any"},
                        {"attributes": ["minecraft:health"], "tolerance": 0.5}, INVENTORY],
                       settle="1500ms", prepare=base)
    if item == "fishing_rod":
        steps = base + [{"use_air": True}, wait("1s"), {"use_air": True}]
        return harness("dans-le-vide-fishing_rod", "Ligne lancée puis ramenée : flotteur, sons, usure.", steps,
                       [{"packets": ["AddActor"], "actor_type": "minecraft:fishing_hook", "fields": ["EntityType"]},
                        SOUNDS, INVENTORY], settle="1500ms")
    steps = base + [{"use_air": True}, wait("500ms"), {"release": True}]
    compare = [SOUNDS, INVENTORY]
    if item == "empty_map":
        # Sons écoutés autour du joueur seulement : le coffre-fort laissé par `sur-bloc-trial_key` en (2, 200, 0)
        # ferme son volet pendant ce harnais chez BDS.
        sounds = {**SOUNDS, "within": {"from": [-1, 199, -1], "to": [1, 203, 1]}}
        compare = [sounds, {"label": "carte remplie", "packets": ["InventorySlot"],
                            "fields": ["NewItem.Stack.NetworkID", "NewItem.Stack.Count"]}]
    return harness(f"dans-le-vide-{item}", f"{item} utilisé dans le vide puis relâché.", steps, compare)


# ── Suite ───────────────────────────────────────────────────────────────────────────────────────────────────


def usage_harnesses(cat, items):
    gid = cat["id"]
    if gid in ("ingredient", "affichage", "sac"):
        return []
    if gid == "armure":
        return armor_harnesses(items)
    out = []
    for item in items:
        if gid == "nourriture":
            out.append(food_harness(item))
            if item in PLANT_ON or item == "glow_berries":
                out.append(plant_harness(item, gid))
        elif gid == "graine":
            out.append(plant_harness(item, gid))
        elif gid == "lance":
            out.append(melee_harness(item, gid))
        elif gid == "projectile":
            out.append(throw_harness(item) if item != "fire_charge" else block_use_harness(item))
            out.extend(throw_harness(item, *pitch) for pitch in FLASK_PITCHES.get(item, []))
        elif gid == "outil":
            out.append(tool_harness(item))
        elif gid == "arme":
            out.append(weapon_harness(item))
        elif gid == "seau":
            out.append(bucket_harness(item))
        elif gid == "pose-d-entite":
            out.append(placed_entity_harness(item))
        elif gid == "pose-de-bloc":
            out.append(placed_block_harness(item))
        elif gid == "disque":
            out.append(disc_harness(item))
        elif gid == "teinture":
            out.append(dye_harness(item))
        elif gid == "sur-entite":
            out.append(entity_use_harness(item, gid))
        elif gid == "equipement-de-monture":
            out.append(mount_gear_harness(item))
        elif gid == "sur-bloc":
            out.append(block_use_harness(item))
        elif gid == "dans-le-vide":
            out.append(air_use_harness(item))
        else:
            raise ValueError(gid)
    return out


def build():
    categories = tomllib.loads(CLASSES.read_text(encoding="utf-8"))["category"]
    cat_of = check_classes(categories)
    harnesses = pile_harnesses(sorted(cat_of), cat_of)
    pickup = [i for c in categories if c["gesture"] == "ramassage" for i in c["items"]]
    harnesses += pickup_harnesses(pickup)
    for cat in categories:
        harnesses += usage_harnesses(cat, cat["items"])
    names = [h["name"] for h in harnesses]
    assert len(names) == len(set(names)), "noms de harnais en double"
    suite = {
        "suite": "objets",
        "description": "Usage des objets qui ne sont ni des blocs ni des œufs d'apparition, classés dans "
        "dev-docs/inventaire/objets.toml : pile reçue par /give pour tous, puis ramassage ou geste de leur catégorie "
        "(repas, plantation, lancer, port, outil, coup, seau, pose, disque, teinture, usage sur une entité, sur un "
        "bloc ou dans le vide). Le joueur, en survie, reste en (0,5 ; 200 ; 0,5) sur un sol de pierre. Généré par "
        "scripts/dev/items_usage_suite.py.",
        "world": {"difficulty": "normal"},
        "setup": [
            {"console": "gamerule doDaylightCycle false"},
            {"console": "gamerule doWeatherCycle false"},
            {"console": "gamerule doMobSpawning false"},
            {"console": "gamerule randomTickSpeed 0"},
            {"console": "gamerule doTileDrops false"},
            {"console": "gamerule doMobLoot false"},
            {"wait_chunks": 2},
            cmd("/fill -8 197 -8 8 199 8 stone"),
            cmd("/fill -8 200 -8 8 206 8 air"),
            cmd("/tp @s 0.5 200 0.5"),
            {"wait_chunks": 2},
            cmd("/gamemode survival"),
            cmd("/kill @e[type=!player]"),
            cmd("/clear @s"),
            wait("2s"),
        ],
        "harnesses": harnesses,
    }
    HARNESS.write_text(json.dumps(suite, ensure_ascii=False, indent=2) + "\n", encoding="utf-8")
    print(f"{HARNESS.relative_to(ROOT)} : {len(harnesses)} harnais, {len(cat_of)} objets")


if __name__ == "__main__":
    build()
