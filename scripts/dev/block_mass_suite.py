"""Blocs simples mesurés en masse : suite de banc `blocs-masse` et verdict de chaque bloc.

    python scripts/dev/block_mass_suite.py build [--toute-la-palette]
        écrit scripts/dev/bds_capture/harnesses/74-blocs-masse.json, 74-blocs-vus.json et 74-blocs-tuiles.json
        (avec l'option, `blocs-tuiles` pose toute la palette au lieu des seuls blocs à tuile)
    python scripts/dev/block_mass_suite.py report [dossier]
        lit les verdicts du banc (défaut : run/parity/results/blocs-masse/verdicts.json), attribue chaque écart à
        son bloc par le libellé de la comparaison et écrit dev-docs/inventaire/blocs-masse.json, que lit
        scripts/dev/inventory/build_inventory.py.

Blocs couverts : ceux que l'inventaire classait « à évaluer » le 15 décembre 2026 (bloc sans comportement codé, 562
noms) et les 37 doubles dalles dont la table de butin n'avait pas été relevée sur BDS.

Chaque harnais prend une famille (planches, laines, minerais…), au plus 12 blocs. Le joueur, en survie sous
Célérité II, reste en (0,5 ; 200 ; 0,5) sur un sol de terre (y = 199). Chaque bloc a deux cases voisines sur
l'anneau de rayon 3 : dans la première, il est posé par `/setblock` ; dans la seconde, par le joueur, s'il a un
objet du même nom (une double dalle : deux dalles posées l'une sur l'autre). Puis les deux sont cassés avec
l'outil adapté (netherite, Efficacité V), maintenu le temps du cassage. Comparaisons, par bloc, sur ses deux
cases : changements de blocs avec leur tick, tuiles (`BlockActorData`), sons (`LevelSoundEvent`), événements
(`LevelEvent` : vitesse, fissures, particules), objets lâchés (objet, tick depuis le changement de la case, forme
du départ et de l'élan, `parity_drops.go`) et orbes d'XP. Méthode et résultats : dev-docs/36-CASSAGE-DE-BLOCS.md,
« Blocs simples mesurés en masse ».
"""

import json
import math
import re
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(Path(__file__).resolve().parent))
import nbt_codec  # noqa: E402

HARNESS = ROOT / "scripts/dev/bds_capture/harnesses/74-blocs-masse.json"
SEEN_HARNESS = ROOT / "scripts/dev/bds_capture/harnesses/74-blocs-vus.json"
TILES_HARNESS = ROOT / "scripts/dev/bds_capture/harnesses/74-blocs-tuiles.json"
VERDICTS = ROOT / "dev-docs/inventaire/blocs-masse.json"
DATA = ROOT / "crates/mc-rs-server/data/block_break.json"
REGISTRY = ROOT / "crates/mc-rs-server/src/world/block_registry_data.rs"
ITEMS = ROOT / "crates/mc-rs-server/data/vanilla_items.nbt"
DROPS = ROOT / "crates/mc-rs-server/data/block_drops_bds.json"
SUITE = "blocs-masse"

BLOCKS = """
acacia_planks air allow amethyst_block ancient_debris andesite bamboo_mosaic bamboo_planks barrier bedrock bee_nest
beehive birch_planks black_candle black_concrete black_stained_glass black_terracotta black_wool blackstone
blue_candle blue_concrete blue_ice blue_stained_glass blue_terracotta blue_wool bookshelf brain_coral_block
brain_coral_fan brain_coral_wall_fan brick_block brittle_ice brown_candle brown_concrete brown_mushroom_block
brown_stained_glass brown_terracotta brown_wool bubble_column bubble_coral_block bubble_coral_fan
bubble_coral_wall_fan budding_amethyst bush calcite calibrated_sculk_sensor camera candle cauldron
chain_command_block chemical_heat cherry_planks chiseled_cinnabar chiseled_copper chiseled_deepslate
chiseled_nether_bricks chiseled_packed_ice chiseled_polished_blackstone chiseled_red_sandstone chiseled_resin_bricks
chiseled_sandstone chiseled_soulshale chiseled_stone_bricks chiseled_sulfur chiseled_tuff chiseled_tuff_bricks
cinnabar cinnabar_bricks clay closed_eyeblossom coal_block coal_ore cobbled_deepslate cobblestone command_block
composter compound_creator conduit copper_block copper_golem_statue copper_grate copper_lantern copper_ore
cracked_deepslate_bricks cracked_deepslate_tiles cracked_nether_bricks cracked_polished_blackstone_bricks
cracked_stone_bricks creeper_head crimson_nylium crimson_planks crying_obsidian cut_copper cut_red_sandstone
cut_sandstone cyan_candle cyan_concrete cyan_stained_glass cyan_terracotta cyan_wool dark_oak_planks dark_prismarine
dead_brain_coral dead_brain_coral_block dead_brain_coral_fan dead_brain_coral_wall_fan dead_bubble_coral
dead_bubble_coral_block dead_bubble_coral_fan dead_bubble_coral_wall_fan dead_fire_coral dead_fire_coral_block
dead_fire_coral_fan dead_fire_coral_wall_fan dead_horn_coral dead_horn_coral_block dead_horn_coral_fan
dead_horn_coral_wall_fan dead_tube_coral dead_tube_coral_block dead_tube_coral_fan dead_tube_coral_wall_fan
deepslate_bricks deepslate_coal_ore deepslate_copper_ore deepslate_diamond_ore deepslate_emerald_ore
deepslate_gold_ore deepslate_iron_ore deepslate_lapis_ore deepslate_redstone_ore deepslate_tiles deny diamond_block
diamond_ore diorite dragon_head dried_ghast dried_kelp_block dripstone_block element_constructor
emerald_block emerald_ore end_bricks end_portal end_rod end_stone exposed_chiseled_copper exposed_copper
exposed_copper_golem_statue exposed_copper_grate exposed_copper_lantern exposed_cut_copper exposed_lightning_rod
fire_coral_block fire_coral_fan fire_coral_wall_fan fletching_table flowing_lava flowing_water frog_spawn
gilded_blackstone glass glowstone gold_block gold_ore golden_dandelion granite gray_candle gray_concrete
gray_stained_glass gray_terracotta gray_wool green_candle green_concrete green_stained_glass green_terracotta
green_wool hard_black_stained_glass hard_blue_stained_glass hard_brown_stained_glass hard_cyan_stained_glass
hard_glass hard_gray_stained_glass hard_green_stained_glass hard_light_blue_stained_glass
hard_light_gray_stained_glass hard_lime_stained_glass hard_magenta_stained_glass hard_orange_stained_glass
hard_pink_stained_glass hard_purple_stained_glass hard_red_stained_glass hard_white_stained_glass
hard_yellow_stained_glass hardened_clay heavy_core honey_block honeycomb_block horn_coral_block horn_coral_fan
horn_coral_wall_fan ice_crystal icicle infested_chiseled_stone_bricks infested_cobblestone
infested_cracked_stone_bricks infested_mossy_stone_bricks infested_stone infested_stone_bricks iron_block iron_ore
jigsaw jukebox jungle_planks lab_table lapis_block lapis_ore lava light_block_0 light_block_1 light_block_10
light_block_11 light_block_12 light_block_13 light_block_14 light_block_15 light_block_2 light_block_3 light_block_4
light_block_5 light_block_6 light_block_7 light_block_8 light_block_9 light_blue_candle light_blue_concrete
light_blue_stained_glass light_blue_terracotta light_blue_wool light_gray_candle light_gray_concrete
light_gray_stained_glass light_gray_terracotta light_gray_wool lightning_rod lime_candle lime_concrete
lime_stained_glass lime_terracotta lime_wool lit_deepslate_redstone_ore lit_redstone_ore lodestone magenta_candle
magenta_concrete magenta_stained_glass magenta_terracotta magenta_wool magma mangrove_planks mangrove_roots
material_reducer melon_block mob_spawner moss_block mossy_cobblestone mossy_stone_bricks mud mud_bricks
mushroom_stem nether_brick nether_gold_ore nether_wart_block netherite_block netherrack oak_planks obsidian
open_eyeblossom orange_candle orange_concrete orange_stained_glass orange_terracotta orange_wool
oxidized_chiseled_copper oxidized_copper oxidized_copper_golem_statue oxidized_copper_grate oxidized_copper_lantern
oxidized_cut_copper oxidized_lightning_rod packed_ice packed_ice_bricks packed_mud pale_hanging_moss pale_moss_block
pale_oak_planks piglin_head pink_candle pink_concrete pink_stained_glass pink_terracotta pink_wool player_head
podzol polished_andesite polished_blackstone polished_blackstone_bricks polished_calcite polished_calcite_bricks
polished_cinnabar polished_deepslate polished_diorite polished_granite polished_sulfur polished_tuff poplar_planks
portal potent_sulfur powder_snow prismarine prismarine_bricks pumpkin purple_candle purple_concrete
purple_stained_glass purple_terracotta purple_wool purpur_block quartz_bricks quartz_ore raw_copper_block
raw_gold_block raw_iron_block red_candle red_concrete red_mushroom_block red_nether_brick red_sandstone red_shrub
red_stained_glass red_terracotta red_wool redstone_ore reinforced_deepslate repeating_command_block resin_block
resin_bricks sandstone sculk sculk_catalyst sculk_sensor sculk_shrieker sea_lantern shelf_mushroom short_dry_grass
shroomlight skeleton_skull slime smooth_basalt smooth_red_sandstone smooth_sandstone smooth_stone sniffer_egg snow
snow_bricks soul_sand soul_soil sponge spruce_planks stone stone_bricks straw_bed structure_block structure_void
sulfur sulfur_bricks sulfur_spike suspicious_gravel suspicious_sand tall_dry_grass tinted_glass trial_spawner
tube_coral_block tube_coral_fan tube_coral_wall_fan tuff tuff_bricks turtle_egg unknown vault warped_nylium
warped_planks warped_wart_block water waxed_chiseled_copper waxed_copper waxed_copper_golem_statue
waxed_copper_grate waxed_copper_lantern waxed_cut_copper waxed_exposed_chiseled_copper waxed_exposed_copper
waxed_exposed_copper_golem_statue waxed_exposed_copper_grate waxed_exposed_copper_lantern waxed_exposed_cut_copper
waxed_exposed_lightning_rod waxed_lightning_rod waxed_oxidized_chiseled_copper waxed_oxidized_copper
waxed_oxidized_copper_golem_statue waxed_oxidized_copper_grate waxed_oxidized_copper_lantern
waxed_oxidized_cut_copper waxed_oxidized_lightning_rod waxed_weathered_chiseled_copper waxed_weathered_copper
waxed_weathered_copper_golem_statue waxed_weathered_copper_grate waxed_weathered_copper_lantern
waxed_weathered_cut_copper waxed_weathered_lightning_rod weathered_chiseled_copper weathered_copper
weathered_copper_golem_statue weathered_copper_grate weathered_copper_lantern weathered_cut_copper
weathered_lightning_rod web wet_sponge white_candle white_concrete white_stained_glass white_terracotta white_wool
wither_skeleton_skull yellow_candle yellow_concrete yellow_stained_glass yellow_terracotta yellow_wool zombie_head
""".split() + [f"element_{n}" for n in range(119)]

DOUBLE_SLABS = """
black_concrete_double_slab black_wool_double_slab blue_concrete_double_slab blue_wool_double_slab
brown_concrete_double_slab brown_wool_double_slab calcite_double_slab cyan_concrete_double_slab
cyan_wool_double_slab gray_concrete_double_slab gray_wool_double_slab green_concrete_double_slab
green_wool_double_slab light_blue_concrete_double_slab light_blue_wool_double_slab light_gray_concrete_double_slab
light_gray_wool_double_slab lime_concrete_double_slab lime_wool_double_slab magenta_concrete_double_slab
magenta_wool_double_slab orange_concrete_double_slab orange_wool_double_slab packed_ice_brick_double_slab
pink_concrete_double_slab pink_wool_double_slab polished_calcite_brick_double_slab polished_calcite_double_slab
purple_concrete_double_slab purple_wool_double_slab red_concrete_double_slab red_wool_double_slab
snow_brick_double_slab white_concrete_double_slab white_wool_double_slab yellow_concrete_double_slab
yellow_wool_double_slab
""".split()

# Blocs techniques et blocs de l'édition Éducation : posés par `/setblock` seulement (BDS refuse ceux de
# l'Éducation hors d'un monde qui l'active) ; la réponse de la commande se compare.
TECHNICAL = {"air", "water", "lava", "flowing_water", "flowing_lava", "bubble_column", "portal", "end_portal",
             "unknown"}
EDUCATION = {"camera", "chemical_heat", "compound_creator", "element_constructor", "lab_table", "material_reducer",
             "ice_crystal", "icicle", "hard_glass"} | {b for b in BLOCKS if b.startswith(("element_", "hard_"))}

# Familles, dans l'ordre : (nom, test sur le nom du bloc).
FAMILIES = [
    ("doubles-dalles", lambda b: b.endswith("_double_slab")),
    ("education", lambda b: b in EDUCATION),
    ("techniques", lambda b: b in TECHNICAL),
    ("planches", lambda b: b.endswith("_planks") or b == "bamboo_mosaic"),
    ("laines", lambda b: b.endswith("_wool")),
    ("betons", lambda b: b.endswith("_concrete")),
    ("terres-cuites", lambda b: b.endswith("_terracotta") or b == "hardened_clay"),
    ("verres", lambda b: b.endswith("glass")),
    ("bougies", lambda b: b.endswith("candle")),
    ("coraux", lambda b: "coral" in b),
    ("cuivre", lambda b: "copper" in b or b.endswith("lightning_rod")),
    ("minerais", lambda b: b.endswith("_ore") or b in ("ancient_debris", "gilded_blackstone")),
    ("metaux", lambda b: b.endswith("_block") and b.split("_")[0] in (
        "iron", "gold", "diamond", "emerald", "lapis", "coal", "netherite", "raw")),
    ("tetes", lambda b: b.endswith(("_head", "_skull"))),
    ("blocs-de-lumiere", lambda b: b.startswith("light_block_")),
    ("commandes", lambda b: b in ("command_block", "chain_command_block", "repeating_command_block", "jigsaw",
                                  "structure_block", "structure_void", "barrier", "allow", "deny", "bedrock")),
    # Blocs des chambres d'épreuve, à part : la casse inachevée du générateur raccourcit chez BDS celle du bloc
    # suivant (œuf de tortue cassé en 5 ticks au lieu de 10, passe du 2026-12-17).
    ("epreuves", lambda b: b in ("trial_spawner", "vault")),
    ("infestes", lambda b: b.startswith("infested_")),
    ("ardoises", lambda b: "deepslate" in b),
    ("pierres-du-nether", lambda b: "nether" in b or "blackstone" in b or b in (
        "netherrack", "crimson_nylium", "warped_nylium", "soul_sand", "soul_soil", "magma", "shroomlight",
        "warped_wart_block", "crying_obsidian", "obsidian", "smooth_basalt")),
    ("tuf-et-calcite", lambda b: "tuff" in b or "calcite" in b),
    ("cinabre-et-soufre", lambda b: "cinnabar" in b or "sulfur" in b or b == "chiseled_soulshale"),
    ("sables-et-briques", lambda b: "sandstone" in b or "brick" in b or "prismarine" in b or "purpur" in b
        or b.startswith("end_")),
    ("pierres", lambda b: b in ("stone", "cobblestone", "mossy_cobblestone", "andesite", "diorite", "granite",
                                "smooth_stone") or b.startswith("polished_") or b.endswith("stone_bricks")),
    ("glaces-et-neige", lambda b: "ice" in b or "snow" in b),
    ("sculk", lambda b: "sculk" in b),
    ("plantes", lambda b: b in ("bush", "closed_eyeblossom", "open_eyeblossom", "golden_dandelion", "red_shrub",
                                "short_dry_grass", "tall_dry_grass", "pale_hanging_moss", "shelf_mushroom",
                                "web", "frog_spawn", "mangrove_roots", "moss_block", "pale_moss_block")),
    ("vegetaux", lambda b: b in ("melon_block", "pumpkin", "brown_mushroom_block", "red_mushroom_block",
                                 "mushroom_stem", "dried_kelp_block", "podzol", "mud", "packed_mud", "clay",
                                 "sponge", "wet_sponge", "bee_nest", "beehive", "honey_block", "honeycomb_block",
                                 "slime", "resin_block", "sea_lantern", "glowstone", "amethyst_block",
                                 "budding_amethyst", "dripstone_block", "suspicious_sand", "suspicious_gravel")),
]

# Blocs dont l'XP est fixe (BDS 1.26.70.3) : leurs orbes se comptent. Celle des minerais et de la cage à monstres
# est tirée au hasard, parfois nulle.
# Objet lâché non comparé : `cyan_terracotta` est l'indice 0 de la palette de mc-rs, que le banc lit comme « pas de
# bloc » dans le `BlockRuntimeID` d'un objet (BDS envoie une empreinte, jamais 0).
SEEN_GAP = (
    "Moment des objets vus par l'autre joueur : BDS traite le paquet du joueur au début de son tick et envoie le "
    "changement du monde au tick d'après (47 ms après la particule) ; mc-rs traite le paquet à sa réception et "
    "envoie le changement au tick de jeu suivant, 0 à 50 ms plus tard selon la phase, parfois moins de 5 ms après "
    "la particule.")

# Écarts connus, par famille ou par harnais : le harnais reste joué, son échec est nommé. Relevés sur la passe du
# 2026-12-15 (BDS 1.26.70.3), revus le 2026-12-17.
KNOWN_GAPS = {
    "commandes": (
        "Blocs réservés aux opérateurs : BDS refuse la pose d'allow et de deny par un joueur en survie et ne les "
        "casse pas, mc-rs les pose et les casse ; blocs de commande, de structure et jigsaw : pose, orientation "
        "(jigsaw tourné vers le haut chez mc-rs) et tuiles à relever."),
    "minerais-2": (
        "Minerai de redstone cassé par le joueur, selon la phase du tick de BDS : quand BDS traite le début et la "
        "fin de la casse dans le même tick, il envoie l'état allumé au tick suivant, dans le même "
        "UpdateSubChunkBlocks que l'air ; sinon il l'envoie seul avant la casse, comme mc-rs (relevés du "
        "2026-12-17, l'un échoue, l'autre réussit)."),
    "techniques": (
        "Liquides et colonne de bulles posés par `/setblock` : BDS pose la source immobile pour `flowing_*` puis "
        "l'écoule, change la colonne de bulles sans eau en air et répond `noChange` quand le bloc est déjà là."),
}

NAMES_ONLY = {"cyan_terracotta": " (objet non comparé : indice 0 de la palette de mc-rs)"}
FIXED_XP = {"sculk", "sculk_catalyst", "sculk_sensor", "calibrated_sculk_sensor", "sculk_shrieker"}

PER_HARNESS = 12
# Anneau de rayon 3 autour du joueur, dans l'ordre du tour : deux cases voisines par bloc.
RING = ([(x, -3) for x in range(-3, 3)] + [(3, z) for z in range(-3, 3)] + [(x, 3) for x in range(3, -3, -1)]
        + [(-3, z) for z in range(3, -3, -1)])
Y = 200

# Bits de type d'outil (PMMP BlockToolType), dans l'ordre de préférence.
TOOL_BITS = [(4, "netherite_pickaxe"), (8, "netherite_axe"), (2, "netherite_shovel"), (32, "netherite_hoe"),
             (16, "shears"), (1, "netherite_sword")]
NETHERITE_SPEED, EFFICIENCY_V, HASTE_II = 9.0, 26.0, 1.4
MAX_TICKS = 120


# Blocs dont les objets lâchés à la main peuvent manquer (rempli par `load`).
MAYBE_EMPTY = set()


def load():
    data = json.loads(DATA.read_text(encoding="utf-8"))
    src = REGISTRY.read_text(encoding="utf-8").split("BLOCK_NAME_TO_FIRST_RUNTIME_ID")[1]
    first = {n.split(":")[1]: int(r) for n, r in re.findall(r'\("(minecraft:[a-z0-9_]+)", (\d+)\)', src)}
    items = nbt_codec.read_network_roots(ITEMS.read_bytes())[0][1]
    drops = json.loads(DROPS.read_text(encoding="utf-8"))
    # Bloc aux drops tirés au hasard : une table de son premier état a plus d'une issue pour un outil.
    random = set()
    for name, runtime in first.items():
        index = drops["states"][runtime] if runtime < len(drops["states"]) else -1
        if index >= 0 and any(len(outcomes) > 1 for outcomes in drops["tables"][index].values()):
            random.add(name)
            # À la main, tantôt rien, tantôt des objets (blocs de champignon : rien 3 fois sur 4) : la présence
            # d'un objet dans une case est tirée au hasard, elle ne se compare pas d'un serveur à l'autre. Les
            # fréquences sont celles du relevé de BDS (`block_drops_bds.json`), que mc-rs tire telles quelles.
            hand = drops["tables"][index].get("main", [])
            if any(not o["items"] for o in hand) and any(o["items"] for o in hand):
                MAYBE_EMPTY.add(name)
    return data, first, {k.removeprefix("minecraft:") for k in items}, random


def family(block):
    return next((name for name, test in FAMILIES if test(block)), "divers")


def tool_and_ticks(profile, efficiency=True):
    """Outil tenu et ticks de maintien : Efficacité V (sauf `efficiency` faux) et Célérité II, la durée de PMMP
    `getBreakTime`."""
    hardness = profile["hardness"]
    tool = next((name for bit, name in TOOL_BITS if profile["tool_type"] & bit), None)
    if hardness < 0:
        return tool, 5
    if hardness == 0:
        return tool, 0
    bonus = EFFICIENCY_V if efficiency else 0.0
    speed = NETHERITE_SPEED + bonus if tool and tool != "netherite_sword" else 1.5 if tool else 1.0
    harvestable = not profile["requires_correct_tool"] or tool is not None
    ticks = math.ceil(hardness * (30 if harvestable else 100) / (speed * HASTE_II))
    return tool, min(MAX_TICKS, ticks + 2)


def unbroken(profile):
    """Bloc que le joueur ne casse pas dans le temps de frappe : incassable en survie, ou plus long à casser que
    `MAX_TICKS` (générateur d'épreuve et coffre-fort, dureté 50 sans outil adapté)."""
    if profile["hardness"] < 0:
        return True
    tool, ticks = tool_and_ticks(profile)
    return ticks >= MAX_TICKS


def face_toward_player(x, z):
    if x == 3:
        return 4
    if x == -3:
        return 5
    return 2 if z == 3 else 3


def region(cells, y0=Y - 1, y1=Y + 1):
    xs, zs = [c[0] for c in cells], [c[1] for c in cells]
    return {"from": [min(xs), y0, min(zs)], "to": [max(xs), y1, max(zs)]}


def block_steps(block, cells, profile, placeable, setblock_only, held):
    """Étapes d'un bloc : pose par commande en a, par le joueur en b, puis cassage des deux. `held` : outil déjà
    dans la case 0 de la barre (mis à jour), pour ne pas le redonner au bloc suivant."""
    (ax, az), (bx, bz) = cells
    double = block.endswith("_double_slab")
    steps = [{"command": f"/setblock {ax} {Y} {az} {block}"}]
    if setblock_only:
        return steps + [{"wait": "500ms"}]
    if double:
        slab = block.replace("_double_slab", "_slab")
        steps += [{"command": f"/replaceitem entity @s slot.hotbar 1 {slab} 2"}, {"wait": "150ms"}, {"hotbar": 1},
                  {"place": [bx, Y - 1, bz], "face": 1}, {"wait": "300ms"},
                  {"place": [bx, Y, bz], "face": 1}, {"wait": "300ms"}]
    elif placeable:
        # L'attente laisse à BDS le temps d'exécuter les commandes en file (`/fill` du bloc précédent compris)
        # avant la pose : sinon le joueur pose avec une main vide et BDS refuse.
        steps += [{"command": f"/replaceitem entity @s slot.hotbar 1 {block}"}, {"wait": "150ms"}, {"hotbar": 1},
                  {"place": [bx, Y - 1, bz], "face": 1}, {"wait": "300ms"}]
    tool, ticks = tool_and_ticks(profile)
    if tool and held[0] == tool:
        steps.append({"hotbar": 0})
    elif tool:
        steps += [{"hotbar": 0}, {"command": f"/replaceitem entity @s slot.hotbar 0 {tool}"}]
        if tool != "netherite_sword":
            steps.append({"command": "/enchant @s efficiency 5"})
        held[0] = tool
    else:
        steps.append({"hotbar": 2})
    for x, z in cells if (placeable or double) else cells[:1]:
        steps += [{"break": [x, Y, z], "face": face_toward_player(x, z), "ticks": ticks},
                  {"wait": f"{(ticks + 6) * 50}ms"}]
        if block == "calibrated_sculk_sensor":
            # La casse du premier capteur active le second (10 ticks actif, 10 de recharge) ; cassé sans attente,
            # le second tombe au tick où sa recharge finit, et BDS comme mc-rs le cassent d'un côté ou de l'autre
            # de cette limite selon la passe (2026-12-17). Une seconde de plus le laisse revenu au repos.
            steps.append({"wait": "1000ms"})
        if block.startswith("infested_"):
            # Le poisson d'argent sorti du bloc est tué dès l'attente finie : chez mc-rs, il mord le joueur moins de
            # deux secondes après sa sortie (BDS non, passe du 2026-12-17), et le joueur blessé tombe ensuite à la
            # mort dans le harnais suivant.
            steps.append({"command": "/kill @e[type=silverfish]"})
    # Un bloc que le joueur ne casse pas en survie (lumière, barrière, commande) resterait sur l'anneau pour les
    # harnais suivants : les deux cases sont vidées, sans effet si elles le sont déjà.
    steps.append({"command": f"/fill {min(ax, bx)} {Y} {min(az, bz)} {max(ax, bx)} {Y + 2} {max(az, bz)} air"})
    return steps


def block_compares(block, cells, setblock_only, random, unbreakable):
    box = region(cells, Y - 1, Y + 2)
    # Les ticks des changements comptent depuis le premier changement de la case ; l'attente des réponses aux
    # commandes du bot les décale de 2 à 4 ticks d'un serveur à l'autre au fil des étapes d'un même bloc. Le moment
    # des objets lâchés (`drops`) garde la mesure au tick près.
    out = [
        {"label": f"{block} : changements", "changes": box, "tolerance": 5},
        {"label": f"{block} : tuiles", "packets": ["BlockActorData"], "within": box},
        {"label": f"{block} : sons", "packets": ["LevelSoundEvent"], "within": box,
         "fields": ["SoundType", "ExtraData", "Position"]},
        {"label": f"{block} : événements", "packets": ["LevelEvent"], "within": box,
         "fields": ["EventType", "EventData", "Position"]},
    ]
    if block == "vault":
        # L'objet montré par le coffre-fort actif change quand le temps de jeu est multiple de 20 ticks (BDS
        # 1.26.70.3) : le nombre de tuiles envoyées dépend de l'horloge de chaque monde. Les tuiles se comparent par
        # valeurs distinctes.
        out[1] = dict(out[1], order="set")
    if unbreakable and not setblock_only:
        # Le joueur frappe un bloc incassable en survie, ou trop long à casser, jusqu'au `/fill` qui le retire ; chaque tick de frappe donne
        # une particule de coup et une vitesse de casse (3602). Le nombre de ticks dépend du tick où tombe le
        # `/fill` : trois passes du 2026-12-17 sur les blocs de lumière ont donné deux événements de plus chez mc-rs,
        # puis deux de plus chez BDS. Les événements se comparent donc par valeurs distinctes (types, données,
        # positions) et leur nombre à un tick près.
        events = out[3]
        out[3:4] = [dict(events, label=f"{block} : événements (valeurs distinctes)", order="set"),
                    {"label": f"{block} : nombre d'événements", "packets": ["LevelEvent"], "within": box,
                     "order": "count", "tolerance": 2}]
    if block.startswith("infested_"):
        # Poisson d'argent sorti du bloc : son apparition se compare ; sa prise de cible (`mob.warning`, absente
        # pour certains poissons chez BDS) relève de l'IA du poisson d'argent, pas du bloc.
        sounds = out[2]
        sounds["label"] = f"{block} : sons du bloc"
        sounds["where"] = {"EntityType": ""}
        out.insert(3, dict(sounds, label=f"{block} : apparition du poisson d'argent",
                           where={"SoundType": "spawn"}))
    if not setblock_only and block not in MAYBE_EMPTY:
        names_only = random or block in NAMES_ONLY
        why = " (tirés au hasard)" if random else NAMES_ONLY.get(block, "")
        drops = dict(box, names_only=True) if names_only else box
        out.append({"label": f"{block} : objets lâchés" + why, "drops": drops})
        if block in FIXED_XP:
            out.append({"label": f"{block} : orbes d'XP", "packets": ["AddActor"], "within": box,
                        "where": {"EntityType": "minecraft:xp_orb"}, "fields": ["EntityType", "Position"]})
    return out


def build():
    data, first, items, random = load()
    names = list(dict.fromkeys(BLOCKS)) + DOUBLE_SLABS
    missing = [b for b in names if b not in first]
    if missing:
        sys.exit(f"absents de la palette : {missing}")
    groups = {}
    for b in sorted(names):
        groups.setdefault(family(b), []).append(b)
    # Les liquides du harnais `techniques` coulent sur l'anneau et faussent les harnais qui le suivent : il passe
    # en dernier.
    # Les blocs infestés avant les techniques, à la fin : un joueur blessé par les poissons d'argent ne gêne plus.
    order = [n for n, _ in FAMILIES if n not in ("techniques", "infestes")] + ["divers", "infestes", "techniques"]
    harnesses = []
    for fam in order:
        members = groups.get(fam, [])
        chunks = [members[i:i + PER_HARNESS] for i in range(0, len(members), PER_HARNESS)]
        for n, chunk in enumerate(chunks):
            setblock_only = fam in ("education", "techniques")
            steps = [{"command": "/kill @e[type=item]"}, {"command": "/kill @e[type=xp_orb]"},
                     {"command": "/kill @e[type=silverfish]"}, {"command": "/clear @s"}]
            compares = []
            held = [None]
            # Un harnais d'un seul bloc finit sur une casse en (-2, -3), où le harnais suivant pose son premier bloc ;
            # BDS y casse aussitôt le bloc posé, comme s'il poursuivait la casse précédente (passe du 2026-12-17,
            # bibliothèque de `divers-1`, premier bloc infesté). Ce bloc seul prend les cases du milieu de l'anneau, où
            # ne finit ni ne commence aucun autre harnais.
            start = PER_HARNESS if len(chunk) == 1 and not setblock_only else 0
            for k, block in enumerate(chunk):
                cells = RING[start + 2 * k:start + 2 * k + 2]
                profile = data["profiles"][data["states"][first[block]]]
                steps += block_steps(block, cells, profile, block in items, setblock_only, held)
                compares += block_compares(block, cells, setblock_only, block in random, unbroken(profile))
            if setblock_only:
                compares.append({"label": "réponses des commandes", "packets": ["CommandOutput"],
                                 "fields": ["OutputMessages", "SuccessCount"]})
            name = fam + (f"-{n + 1}" if len(chunks) > 1 else "")
            what = ("posés par /setblock seulement, réponse comparée" if setblock_only else
                    "posés par /setblock et par le joueur, puis cassés en survie")
            harness = {
                "name": name, "domain": "blocs", "description": f"{', '.join(chunk)} : {what}.",
                "steps": steps, "settle": "1500ms", "compare": compares,
            }
            gap = KNOWN_GAPS.get(name, KNOWN_GAPS.get(fam))
            if gap:
                harness["known"] = gap
            harnesses.append(harness)
    suite = {
        "suite": SUITE,
        "description": (f"{len(names)} blocs sans comportement propre, par familles : chacun posé par `/setblock` et "
                        "par le joueur, puis cassé en survie avec l'outil adapté (Efficacité V, Célérité II) ; "
                        "changements de blocs, tuiles, sons, événements, objets lâchés et orbes d'XP comparés bloc "
                        "par bloc. Généré par scripts/dev/block_mass_suite.py."),
        "setup": [
            {"console": "gamerule doDaylightCycle false"},
            {"console": "gamerule doWeatherCycle false"},
            {"console": "gamerule doMobSpawning false"},
            {"console": "gamerule randomTickSpeed 0"},
            {"wait_chunks": 2},
            {"command": "/fill -5 197 -5 5 198 5 stone"},
            {"command": "/fill -5 199 -5 5 199 5 dirt"},
            {"command": "/fill -5 200 -5 5 205 5 air"},
            {"command": "/tp @s 0.5 200 0.5"},
            {"wait_chunks": 2},
            {"command": "/gamemode survival"},
            {"command": "/effect @s haste 100000 1 true"},
            {"command": "/kill @e[type=!player]"},
            {"command": "/clear @s"},
            {"wait": "2s"},
        ],
        "harnesses": harnesses,
    }
    with open(HARNESS, "w", encoding="utf-8", newline="\n") as f:
        f.write(json.dumps(suite, ensure_ascii=False, indent=2) + "\n")
    print(f"{HARNESS.relative_to(ROOT)} : {len(names)} blocs, {len(harnesses)} harnais")


# Blocs cassés par un second joueur sous les yeux du premier : un par outil, plus le sable qui tombe.
# Les feuilles en sont retirées : posées par `/setblock`, BDS ne met leur `update_bit` qu'au cassage, mc-rs tout de
# suite, écart qui ne tient pas à ce que voit l'autre joueur (dev-docs/36).
SEEN = ["stone", "oak_planks", "glass", "iron_ore", "white_wool", "sand", "coal_ore", "dirt"]


def build_seen():
    """Suite `blocs-vus` : effets du cassage reçus par un autre joueur (fissures, particules, sons, bras, objets)."""
    data, first, _, random = load()
    steps = [{"player2": {"wait": "1s"}}, {"console": "tp Survivant2 0.5 200 0.5"},
             {"console": "gamemode survival Survivant2"}, {"console": "effect Survivant2 haste 100000 1 true"},
             {"console": "clear Survivant2"}, {"wait": "1s"}]
    compares = []
    for k, block in enumerate(SEEN):
        cells = RING[2 * k:2 * k + 1]
        (x, z), = cells
        profile = data["profiles"][data["states"][first[block]]]
        tool, ticks = tool_and_ticks(profile, efficiency=False)
        steps.append({"command": f"/setblock {x} {Y} {z} {block}"})
        steps.append({"console": f"replaceitem entity Survivant2 slot.hotbar 0 {tool}" if tool else "clear Survivant2"})
        steps += [{"wait": "300ms"}, {"player2": {"hotbar": 0}},
                  {"player2": {"break": [x, Y, z], "face": face_toward_player(x, z), "ticks": ticks}},
                  {"wait": f"{(ticks + 8) * 50}ms"}]
        box = region(cells, Y - 1, Y + 2)
        compares += [
            {"label": f"{block} : changements", "changes": box, "tolerance": 5},
            {"label": f"{block} : sons", "packets": ["LevelSoundEvent"], "within": box,
             "fields": ["SoundType", "ExtraData", "Position"]},
            {"label": f"{block} : événements", "packets": ["LevelEvent"], "within": box,
             "fields": ["EventType", "EventData", "Position"]},
            {"label": f"{block} : objets lâchés" + (" (tirés au hasard)" if block in random else ""),
             "drops": dict(box, names_only=True) if block in random else box},
        ]
    compares.append({"label": "bras du second joueur", "packets": ["Animate"], "fields": ["ActionType"],
                     "order": "count"})
    suite = {
        "suite": "blocs-vus",
        "description": ("Effets du cassage vus par un autre joueur : « Survivant2 » (hors ligne, en survie sous "
                        "Célérité II, outil adapté) casse des blocs posés par le premier joueur, qui reçoit les "
                        "fissures, les particules, les sons, le geste du bras et les objets. Généré par "
                        "scripts/dev/block_mass_suite.py."),
        "world": {"transport": "raknet"},
        "setup": [
            {"console": "gamerule doDaylightCycle false"},
            {"console": "gamerule doWeatherCycle false"},
            {"console": "gamerule doMobSpawning false"},
            {"console": "gamerule randomTickSpeed 0"},
            {"wait_chunks": 2},
            {"command": "/fill -5 197 -5 5 198 5 stone"},
            {"command": "/fill -5 199 -5 5 199 5 dirt"},
            {"command": "/fill -5 200 -5 5 205 5 air"},
            {"command": "/tp @s 0.5 200 0.5"},
            {"wait_chunks": 2},
            {"command": "/kill @e[type=!player]"},
            {"wait": "2s"},
        ],
        "harnesses": [{"name": "cassage-vu", "domain": "blocs",
                       "description": f"{', '.join(SEEN)} : cassés par le second joueur.",
                       "steps": steps, "settle": "1500ms", "compare": compares, "known": SEEN_GAP}],
    }
    with open(SEEN_HARNESS, "w", encoding="utf-8", newline="\n") as f:
        f.write(json.dumps(suite, ensure_ascii=False, indent=2) + "\n")
    print(f"{SEEN_HARNESS.relative_to(ROOT)} : {len(SEEN)} blocs")


# Cases de la suite `blocs-tuiles` : coordonnées impaires de -13 à 13, deux blocs d'écart, hors du joueur (0, 0).
TILE_GRID = [(x, z) for z in range(-13, 14, 2) for x in range(-13, 14, 2)]
# Blocs qui agissent sur leurs voisins ou sur le joueur une fois posés : hors de cette suite.
TILE_SKIP = TECHNICAL | {"fire", "soul_fire", "end_gateway", "structure_block", "jigsaw"}


COMMAND_TILES = ROOT / "crates/mc-rs-server/data/command_tiles_bds.json"


def has_tile(name):
    """Bloc dont BDS envoie la tuile neuve au `/setblock` : relevé dans `command_tiles_bds.json`, ou tuile venue de
    `block::bed`, `block::sign` ou `block::shelf`."""
    tables = json.loads(COMMAND_TILES.read_text(encoding="utf-8"))
    return f"minecraft:{name}" in tables or name.endswith(("bed", "_sign", "_shelf"))


TRIAL = {"trial_spawner", "vault"}
TRIAL_GAP = ("Le coffre de l'épreuve ne s'active pas chez mc-rs à l'approche du joueur (vault_state, "
             "connected_players, objet montré) : 11 envois chez BDS, 1 chez mc-rs.")


def build_tiles(everything=False):
    """Suite `blocs-tuiles` : les blocs à tuile posés par `/setblock`, pour comparer l'UpdateBlock envoyé et la
    tuile neuve (BlockActorData). Avec `everything`, toute la palette : c'est cette passe, faite une fois sur BDS,
    qui a donné `command_tiles_bds.json` (`build_command_tiles.py`), les états par défaut de BDS
    (`block_state_lookup::BDS_DEFAULTS`) et les blocs qui restent tels quels (`support::stays_on_command`)."""
    _, first, _, _ = load()
    names = sorted(n for n in first if n not in TILE_SKIP and n not in TRIAL and (everything or has_tile(n)))
    chunks = [names[i:i + len(TILE_GRID)] for i in range(0, len(names), len(TILE_GRID))]
    # Le coffre de l'épreuve change d'état quand le joueur approche ; BDS envoie alors les blocs posés dans le même
    # tick par UpdateSubChunkBlocks, ce qui fausserait la comparaison des voisins : les blocs de l'épreuve ont leur
    # propre harnais.
    chunks.append(sorted(TRIAL))
    harnesses = []
    for i, chunk in enumerate(chunks, 1):
        steps = [{"command": "/fill -14 200 -14 14 203 14 air"}, {"wait": "1s"}]
        compares = []
        for block, (x, z) in zip(chunk, TILE_GRID):
            steps += [{"command": f"/setblock {x} {Y} {z} {block}"}, {"wait": "250ms"}]
            cell = {"from": [x, Y, z], "to": [x, Y + 1, z]}
            compares += [
                {"label": f"{block} : blocs envoyés", "packets": ["UpdateBlock"], "within": cell,
                 "fields": ["NewBlockRuntimeID", "Flags", "Layer", "Position"]},
                {"label": f"{block} : tuile", "packets": ["BlockActorData"], "within": cell,
                 "fields": ["NBTData"]},
            ]
        harness = {"name": "tuiles-epreuve" if i == len(chunks) else f"tuiles-{i}", "domain": "blocs",
                   "description": f"{chunk[0]} à {chunk[-1]} : posés par /setblock.",
                   "steps": steps, "settle": "1s", "compare": compares}
        if i == len(chunks):
            harness["known"] = TRIAL_GAP
        harnesses.append(harness)
    suite = {
        "suite": "blocs-tuiles",
        "description": ("Chaque bloc de la palette posé par /setblock à son état par défaut, deux blocs d'écart : "
                        "UpdateBlock envoyés et tuile neuve. Liquides, feu et blocs techniques exclus. Généré par "
                        "scripts/dev/block_mass_suite.py."),
        "setup": [
            {"console": "gamerule doDaylightCycle false"},
            {"console": "gamerule doWeatherCycle false"},
            {"console": "gamerule doMobSpawning false"},
            {"console": "gamerule doFireTick false"},
            {"console": "gamerule randomTickSpeed 0"},
            {"wait_chunks": 2},
            {"command": "/fill -14 198 -14 14 198 14 stone"},
            {"command": "/fill -14 199 -14 14 199 14 dirt"},
            {"command": "/fill -14 200 -14 14 205 14 air"},
            {"command": "/tp @s 0.5 200 0.5"},
            {"wait_chunks": 2},
            {"command": "/gamemode creative"},
            {"wait": "2s"},
        ],
        "harnesses": harnesses,
    }
    with open(TILES_HARNESS, "w", encoding="utf-8", newline="\n") as f:
        f.write(json.dumps(suite, ensure_ascii=False, indent=2) + "\n")
    print(f"{TILES_HARNESS.relative_to(ROOT)} : {len(names)} blocs, {len(harnesses)} harnais")


def report(folder):
    """Verdict de chaque bloc, avec la réussite de son harnais : écarts dont le libellé commence par son nom ;
    une réponse de commande en écart va au bloc que pose la commande de même rang, sinon au bloc nommé dans la
    ligne, sinon à tous les blocs du harnais."""
    suite = json.loads(HARNESS.read_text(encoding="utf-8"))
    results = {r["Name"]: r for r in json.loads((folder / "verdicts.json").read_text(encoding="utf-8"))}
    out = {}
    for h in suite["harnesses"]:
        blocks = list(dict.fromkeys(c["label"].split(" : ")[0] for c in h["compare"] if " : " in c["label"]))
        r = results.get(h["name"])
        if r is None:
            for b in blocks:
                out[b] = {"harness": h["name"], "harness_passed": False, "status": "non joué", "diffs": []}
            continue
        per = {b: [] for b in blocks}
        # Une réponse par commande, dans l'ordre des étapes : la commande de rang i pose son bloc par `/setblock`.
        commands = [st["command"] for st in h["steps"] if "command" in st]
        for d in (r.get("Diffs") or []) + ([r["Error"]] if r.get("Error") else []):
            owner = d.split(" : ")[0]
            if owner in per:
                per[owner].append(d[len(owner) + 3:])
                continue
            rank = re.match(r"réponses des commandes : \[(\d+)\]", d)
            if rank and int(rank.group(1)) < len(commands):
                placed = commands[int(rank.group(1))].split()
                if placed[0] == "/setblock" and placed[-1] in per:
                    per[placed[-1]].append(d)
                    continue
            named = [b for b in blocks if re.search(rf"\b{re.escape(b)}\b", d)]
            for b in named or blocks:
                per[b].append(d)
        for b in blocks:
            out[b] = {
                "harness": h["name"],
                "harness_passed": bool(r["Pass"]),
                "status": "écart" if per[b] else "conforme",
                "diffs": per[b][:8],
            }
    with open(VERDICTS, "w", encoding="utf-8", newline="\n") as f:
        f.write(json.dumps(dict(sorted(out.items())), ensure_ascii=False, indent=1) + "\n")
    ok = sum(1 for v in out.values() if v["status"] == "conforme")
    print(f"{VERDICTS.relative_to(ROOT)} : {len(out)} blocs, {ok} conformes, {len(out) - ok} en écart")


if __name__ == "__main__":
    if len(sys.argv) < 2 or sys.argv[1] not in ("build", "report"):
        sys.exit(__doc__)
    if sys.argv[1] == "build":
        build()
        build_seen()
        build_tiles(everything="--toute-la-palette" in sys.argv)
    else:
        report(Path(sys.argv[2]) if len(sys.argv) > 2 else ROOT / "run/parity/results" / SUITE)
