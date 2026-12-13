"""Vitesses de cassage : suite de banc `casse-vitesses` et comparaison avec `data/block_break.json`.

    python scripts/dev/break_speed_suite.py build
        écrit scripts/dev/bds_capture/harnesses/62-casse-vitesses.json
    python scripts/dev/break_speed_suite.py duration [dossier]
        suite casse-duree (écrite par build) : réponse du serveur à une destruction prédite après N ticks
    python scripts/dev/break_speed_suite.py report [dossier]
        lit les fenêtres du banc (défaut : run/parity/results/casse-vitesses) et compare, cas par cas, la
        vitesse annoncée par BDS et par mc-rs (`LevelEvent` 3600, progression par tick sur 65 535) à celle que
        prédit block_break.json.

Chaque cas pose un bloc sur l'anneau de rayon 2 autour du joueur (y = 200, sol de pierre en y = 199), met
l'objet en main, puis commence le cassage (StartBreak) et prédit la destruction au tick suivant. Le serveur
annonce sa vitesse dans le LevelEvent 3600 du début de cassage. Méthode et résultats :
dev-docs/36-CASSAGE-DE-BLOCS.md, « Vitesses relevées sur BDS ».
"""

import json
import math
import re
import struct
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
HARNESS = ROOT / "scripts/dev/bds_capture/harnesses/62-casse-vitesses.json"
DATA = ROOT / "crates/mc-rs-server/data/block_break.json"
REGISTRY = ROOT / "crates/mc-rs-server/src/world/block_registry_data.rs"

# Blocs qui tombent sans appui (bouton, liane) : relevés dans COMPLEMENTS, avec leur appui.
# Blocs relevés : un ou plusieurs par classe (dureté, outil, outil requis, rang) de block_break.json, plus les
# blocs où BDS a ses règles propres (épée, cisailles, laine, feuilles, toile, bambou).
BLOCKS = """
dandelion short_grass white_carpet snow_layer moss_block big_dripleaf snow glow_lichen brown_mushroom_block
oak_leaves azalea_leaves daylight_detector suspicious_sand glass glowstone bee_nest sea_lantern redstone_lamp
netherrack crimson_nylium ladder dirt sand soul_sand ice packed_ice magma snow_bricks hay_block target
wooden_pressure_plate brewing_stand grass_block gravel clay beehive composter sponge
honeycomb_block grass_path rail mangrove_roots muddy_mangrove_roots calcite infested_stone sandstone
quartz_block white_wool noteblock melon_block pumpkin carved_pumpkin bamboo nether_wart_block shroomlight
packed_mud skeleton_skull basalt white_terracotta white_glazed_terracotta stone amethyst_block piston
amethyst_cluster bookshelf sculk_sensor white_concrete cobblestone oak_planks oak_log white_shulker_box
bone_block brick_block chest crafting_table barrel blue_ice beacon coal_ore deepslate end_stone copper_block
iron_ore diamond_ore gold_block trapdoor sculk_catalyst lantern furnace cobbled_deepslate web
deepslate_coal_ore deepslate_iron_ore deepslate_diamond_ore anvil coal_block iron_bars iron_block
diamond_block heavy_core creaking_heart ender_chest ancient_debris obsidian crying_obsidian netherite_block
respawn_anchor vault reinforced_deepslate mud soul_soil red_sand coarse_dirt podzol mycelium dirt_with_roots
moss_carpet dried_kelp_block lit_pumpkin oak_fence oak_slab stone_bricks andesite tuff end_bricks
purpur_block prismarine nether_brick blackstone gilded_blackstone lodestone smithing_table loom
stonecutter_block grindstone enchanting_table jukebox observer dispenser hopper cauldron redstone_block
lapis_block emerald_block raw_iron_block copper_ore lapis_ore nether_gold_ore quartz_ore gold_ore
redstone_ore emerald_ore mushroom_stem red_mushroom_block warped_wart_block tinted_glass glass_pane
iron_chain vine slime honey_block sculk sculk_vein cherry_log crimson_stem bamboo_block stripped_oak_log
cocoa sweet_berry_bush mangrove_propagule pale_oak_leaves cherry_leaves bamboo_planks hardened_clay
smooth_stone polished_deepslate deepslate_bricks mossy_cobblestone budding_amethyst dripstone_block
pointed_dripstone sniffer_egg turtle_egg
""".split()

# Bits de type d'outil (PMMP BlockToolType) et outil de chaque famille.
SWORD, SHOVEL, PICKAXE, AXE, SHEARS, HOE = 1, 2, 4, 8, 16, 32
FAMILIES = [(PICKAXE, "pickaxe"), (AXE, "axe"), (SHOVEL, "shovel"), (HOE, "hoe"), (SHEARS, "shears"), (SWORD, "sword")]
# Rangs dans l'ordre de rotation, avec leur niveau de récolte (PMMP ToolTier).
TIERS = [("wooden", 1), ("stone", 3), ("iron", 4), ("diamond", 5), ("netherite", 6), ("golden", 2), ("copper", 3)]

# Cas particuliers : (bloc, outil, enchantement d'Efficacité) ; joués aussi sous Célérité I et II.
EXTRAS = [
    ("stone", "wooden_pickaxe", 1), ("stone", "iron_pickaxe", 3), ("obsidian", "diamond_pickaxe", 5),
    ("oak_planks", "stone_axe", 2), ("dirt", "iron_shovel", 4), ("white_wool", "shears", 2),
    ("web", "iron_sword", 0), ("bamboo", "iron_sword", 0), ("oak_leaves", "iron_sword", 0),
    ("melon_block", "iron_sword", 0), ("pumpkin", "iron_sword", 0), ("cocoa", "iron_sword", 0),
    ("hay_block", "iron_sword", 0), ("glow_lichen", "iron_sword", 0),
    ("stone", "iron_sword", 0), ("oak_planks", "iron_sword", 0),
    ("white_wool", "shears", 0), ("oak_leaves", "shears", 0), ("web", "shears", 0),
    ("glow_lichen", "shears", 0), ("short_grass", "shears", 0), ("hay_block", "shears", 0),
    ("stone", "shears", 0), ("oak_planks", "shears", 0), ("sculk", "shears", 0),
    ("iron_ore", "wooden_pickaxe", 0), ("diamond_ore", "stone_pickaxe", 0), ("obsidian", "iron_pickaxe", 0),
    ("ancient_debris", "iron_pickaxe", 0), ("iron_bars", "wooden_pickaxe", 0), ("iron_block", "golden_pickaxe", 0),
    ("stone", "mace", 0), ("web", "mace", 0),
]
# Conditions des harnais : effet (nom, amplificateur, libellé) ou outil essayé sur tous les blocs.
EFFECTS = {
    "haste1": ("haste", 0, "Sous Célérité I"), "haste2": ("haste", 1, "Sous Célérité II"),
    "fatigue1": ("mining_fatigue", 0, "Sous Fatigue de minage I"),
    "fatigue2": ("mining_fatigue", 1, "Sous Fatigue de minage II"),
    "fatigue3": ("mining_fatigue", 2, "Sous Fatigue de minage III"),
    "conduit1": ("conduit_power", 0, "Sous Puissance du conduit I"),
    "conduit2": ("conduit_power", 1, "Sous Puissance du conduit II"),
}
CONDITIONS = {**{k: v[2] for k, v in EFFECTS.items()}, "epee": "Épée en fer", "cisailles": "Cisailles"}
HASTE_CASES = [("stone", "hand", 0), ("stone", "wooden_pickaxe", 0), ("dirt", "hand", 0), ("obsidian", "diamond_pickaxe", 0)]

# Durée minimale : (harnais, bloc, outil, ticks de maintien avant la prédiction).
DURATION_CASES = [
    ("pierre", "stone", "wooden_pickaxe", [12, 18, 19, 20, 21, 22, 23]),
    ("terre", "dirt", "hand", [8, 12, 13, 14, 15]),
    ("obsidienne", "obsidian", "diamond_pickaxe", [100, 127, 128, 129, 130, 131]),
]
DURATION_HARNESS = ROOT / "scripts/dev/bds_capture/harnesses/63-casse-duree.json"

# Compléments : (bloc avec état éventuel, bloc d'appui à l'est, outil, Efficacité), posés en x = 2.
COMPLEMENTS = [
    ('vine ["vine_direction_bits"=8]', "stone", "hand", 0),
    ('vine ["vine_direction_bits"=8]', "stone", "iron_sword", 0),
    ('vine ["vine_direction_bits"=8]', "stone", "shears", 0),
    ('vine ["vine_direction_bits"=8]', "stone", "shears", 3),
    ('wooden_button ["facing_direction"=1]', None, "hand", 0),
    ('wooden_button ["facing_direction"=1]', None, "iron_axe", 0),
    ('wooden_button ["facing_direction"=1]', None, "iron_sword", 0),
    ("oak_leaves", None, "shears", 3),
    ("web", None, "shears", 3),
    ("white_wool_slab", None, "hand", 0),
    ("white_wool_slab", None, "shears", 0),
    ("white_wool_stairs", None, "shears", 0),
    ("glow_lichen", None, "shears", 3),
    ("chorus_plant", None, "hand", 0),
    ("chorus_plant", None, "iron_sword", 0),
    ("chorus_flower", None, "iron_sword", 0),
    ("pale_moss_carpet", None, "hand", 0),
    ("pale_moss_carpet", None, "iron_sword", 0),
    ("dirt", None, "iron_pickaxe", 3),
    ("stone", None, "shears", 3),
    ("bamboo_sapling", None, "iron_sword", 0),
]

RING = [(x, z) for x in range(-2, 3) for z in range(-2, 3) if max(abs(x), abs(z)) == 2]
BATCH = 24


def load_data():
    data = json.loads(DATA.read_text(encoding="utf-8"))
    src = REGISTRY.read_text(encoding="utf-8").split("BLOCK_NAME_TO_FIRST_RUNTIME_ID")[1]
    first = {n.split(":")[1]: int(r) for n, r in re.findall(r'\("(minecraft:[a-z0-9_]+)", (\d+)\)', src)}
    return data, first


def profile_of(data, first, block):
    return data["profiles"][data["states"][first[block]]]


def cases():
    """Liste des cas : (condition, bloc, outil, Efficacité). Condition : '' ou haste1, haste2."""
    data, first = load_data()
    out = []
    for i, block in enumerate(dict.fromkeys(BLOCKS)):
        p = profile_of(data, first, block)
        out.append(("", block, "hand", 0))
        tier, level = TIERS[i % len(TIERS)]
        while level < p["harvest_level"]:
            tier, level = next(t for t in TIERS if t[1] >= p["harvest_level"])
        adapted = [name for bit, name in FAMILIES if p["tool_type"] & bit]
        for fam in adapted[:1]:
            out.append(("", block, "shears" if fam == "shears" else f"{tier}_{fam}", 0))
        others = [name for bit, name in FAMILIES if not p["tool_type"] & bit and name not in ("shears", "sword")]
        if others:
            fam = others[i % len(others)]
            out.append(("", block, f"{tier}_{fam}", 0))
    out += [("", b, t, e) for b, t, e in EXTRAS]
    for cond in ("haste1", "haste2", "fatigue1", "fatigue2", "fatigue3", "conduit1", "conduit2"):
        out += [(cond, b, t, e) for b, t, e in HASTE_CASES]
    # Épée et cisailles sur chaque bloc qui ne casse pas d'un coup.
    for cond, tool in (("epee", "iron_sword"), ("cisailles", "shears")):
        done = {b for b, t, _ in EXTRAS if t == tool}
        for block in dict.fromkeys(BLOCKS):
            if block not in done and profile_of(data, first, block)["hardness"] > 0:
                out.append((cond, block, tool, 0))
    return out


def face_toward_player(x, z):
    if x == 2:
        return 4
    if x == -2:
        return 5
    return 2 if z == 2 else 3


def build():
    all_cases = cases()
    harnesses = []
    batches = []
    for cond in ("", *CONDITIONS):
        group = [c for c in all_cases if c[0] == cond]
        for start in range(0, len(group), BATCH):
            batches.append((cond, group[start:start + BATCH]))
    for n, (cond, group) in enumerate(batches):
        steps = [{"command": "/effect @s clear"}]
        if cond in EFFECTS:
            effect, amplifier, _ = EFFECTS[cond]
            steps.append({"command": f"/effect @s {effect} 600 {amplifier} true"})
        held = None
        for k, (_, block, tool, eff) in enumerate(group):
            x, z = RING[k % len(RING)]
            steps.append({"command": f"/setblock {x} 200 {z} {block}"})
            if (tool, eff) != held:
                steps.append({"command": "/clear @s"})
                if tool != "hand":
                    steps.append({"command": f"/replaceitem entity @s slot.weapon.mainhand 0 {tool}"})
                    if eff:
                        steps.append({"command": f"/enchant @s efficiency {eff}"})
                steps.append({"wait": "150ms"})
                held = (tool, eff)
            steps.append({"break": [x, 200, z], "face": face_toward_player(x, z), "ticks": 0})
            steps.append({"wait": "300ms"})
        names = ", ".join(f"{b} ({t}{f' Efficacité {e}' if e else ''})" for _, b, t, e in group)
        harnesses.append({
            "name": f"vitesses-{n + 1:02d}" + (f"-{cond}" if cond else ""),
            "domain": "survie",
            "description": (f"{CONDITIONS[cond]} : " if cond else "") + names + ".",
            "steps": steps,
            "settle": "500ms",
            "compare": [
                {"label": "vitesse de cassage", "packets": ["LevelEvent"], "where": {"EventType": 3600},
                 "fields": ["Position", "EventData"]},
            ],
        })
    # Compléments : blocs qui ont besoin d'un appui ou d'un état, posés le long de x = 2 (appui en x = 3).
    steps = [{"command": "/effect @s clear"}]
    held = None
    for k, (block, support, tool, eff) in enumerate(COMPLEMENTS):
        x, z = 2, k % 5 - 2
        steps.append({"command": f"/setblock 3 200 {z} {support or 'air'}"})
        steps.append({"command": f"/setblock {x} 200 {z} {block}"})
        if (tool, eff) != held:
            steps.append({"command": "/clear @s"})
            if tool != "hand":
                steps.append({"command": f"/replaceitem entity @s slot.weapon.mainhand 0 {tool}"})
                if eff:
                    steps.append({"command": f"/enchant @s efficiency {eff}"})
            steps.append({"wait": "150ms"})
            held = (tool, eff)
        steps.append({"break": [x, 200, z], "face": 4, "ticks": 0})
        steps.append({"wait": "300ms"})
    harnesses.append({
        "name": f"vitesses-{len(harnesses) + 1:02d}-complements", "domain": "survie",
        "description": "Blocs posés avec leur appui ou leur état (liane accrochée, bouton au sol), dalles de laine, "
                       "chorus, cisailles et pioche avec Efficacité.",
        "steps": steps, "settle": "500ms",
        "compare": [{"label": "vitesse de cassage", "packets": ["LevelEvent"], "where": {"EventType": 3600},
                     "fields": ["Position", "EventData"]}],
    })
    steps = [{"command": "/effect @s clear"}, {"command": "/effect @s haste 600 0 true"},
             {"command": "/effect @s conduit_power 600 1 true"}, {"command": "/clear @s"}, {"wait": "150ms"}]
    for k, block in enumerate(["stone", "dirt"]):
        x, z = RING[k]
        steps += [{"command": f"/setblock {x} 200 {z} {block}"},
                  {"break": [x, 200, z], "face": face_toward_player(x, z), "ticks": 0}, {"wait": "300ms"}]
    harnesses.append({
        "name": f"vitesses-{len(harnesses) + 1:02d}-haste1conduit2", "domain": "survie",
        "description": "Célérité I et Puissance du conduit II ensemble : pierre et terre à la main.",
        "steps": steps, "settle": "500ms",
        "compare": [{"label": "vitesse de cassage", "packets": ["LevelEvent"], "where": {"EventType": 3600},
                     "fields": ["Position", "EventData"]}],
    })
    suite = {
        "suite": "casse-vitesses",
        "description": ("Vitesse de cassage annoncée par le serveur (LevelEvent 3600 au début du cassage) pour "
                        f"{len(dict.fromkeys(BLOCKS))} blocs, à la main, avec l'outil adapté et avec un autre outil, "
                        "plus Efficacité, épée, cisailles, rang insuffisant et Célérité. Le joueur, en survie, reste "
                        "en (0,5 ; 200 ; 0,5) sur un sol de pierre ; chaque bloc est posé sur l'anneau de rayon 2, "
                        "puis cassé : StartBreak et prédiction de destruction au tick suivant. Généré par "
                        "scripts/dev/break_speed_suite.py."),
        "setup": [
            {"console": "gamerule doDaylightCycle false"},
            {"console": "gamerule doWeatherCycle false"},
            {"console": "gamerule doMobSpawning false"},
            {"console": "gamerule randomTickSpeed 0"},
            {"console": "gamerule doTileDrops false"},
            {"wait_chunks": 2},
            {"command": "/fill -6 198 -6 6 199 6 stone"},
            {"command": "/fill -6 200 -6 6 205 6 air"},
            {"command": "/tp @s 0.5 200 0.5"},
            {"wait_chunks": 2},
            {"command": "/gamemode survival"},
            {"command": "/kill @e[type=!player]"},
            {"command": "/clear @s"},
            {"wait": "2s"},
        ],
        "harnesses": harnesses,
    }
    HARNESS.write_text(json.dumps(suite, ensure_ascii=False, indent=2) + "\n", encoding="utf-8")
    print(f"{HARNESS.relative_to(ROOT)} : {len(all_cases)} cas, {len(harnesses)} harnais")
    build_duration(suite["setup"])


def build_duration(setup):
    """Suite casse-duree : prédiction de destruction après N ticks de maintien, autour de la durée du cassage."""
    harnesses = []
    for name, block, tool, holds in DURATION_CASES:
        steps = [{"command": "/clear @s"}]
        if tool != "hand":
            steps.append({"command": f"/replaceitem entity @s slot.weapon.mainhand 0 {tool}"})
        steps.append({"wait": "150ms"})
        for k, n in enumerate(holds):
            x, z = RING[k % len(RING)]
            steps.append({"command": f"/setblock {x} 200 {z} {block}"})
            steps.append({"break": [x, 200, z], "face": face_toward_player(x, z), "ticks": n})
            steps.append({"wait": "2500ms"})
        harnesses.append({
            "name": name,
            "domain": "survie",
            "description": f"{block} ({tool}) : prédiction de destruction après {', '.join(map(str, holds))} ticks de "
                           "maintien (StartBreak, CrackBreak à chaque tick, PredictDestroyBlock, StopBreak), chacun "
                           "sur un bloc neuf, puis 2,5 s d'attente.",
            "steps": steps,
            "settle": "500ms",
            "compare": [
                {"label": "blocs après les cassages", "blocks": {"from": [-2, 200, -2], "to": [2, 200, 2]}},
            ],
        })
    suite = {
        "suite": "casse-duree",
        "description": ("Durée minimale du cassage : le serveur accepte-t-il une destruction prédite avant que sa "
                        "propre progression n'atteigne 1 ? Mise en place de casse-vitesses. Généré par "
                        "scripts/dev/break_speed_suite.py ; lecture : `break_speed_suite.py duration`."),
        "setup": setup,
        "harnesses": harnesses,
    }
    DURATION_HARNESS.write_text(json.dumps(suite, ensure_ascii=False, indent=2) + "\n", encoding="utf-8")
    print(f"{DURATION_HARNESS.relative_to(ROOT)} : {len(harnesses)} harnais")


def duration(folder):
    """Pour chaque cassage de casse-duree : tick de la prédiction, réponse du serveur (bloc gardé ou détruit) et
    instant de chaque UpdateBlock à la position, depuis le LevelEvent 3600 du début."""
    suite = json.loads(DURATION_HARNESS.read_text(encoding="utf-8"))
    for h in suite["harnesses"]:
        for target in ("bds", "mcrs"):
            path = folder / f"{target}_{h['name']}.jsonl"
            if not path.exists():
                print(f"{target} {h['name']} : pas de fenêtre")
                continue
            recs = [json.loads(line) for line in path.read_text(encoding="utf-8").splitlines()]
            breaks = [st for st in h["steps"] if "break" in st]
            starts = {}
            for rec in recs:
                p = rec.get("packet") or {}
                if rec["name"] == "LevelEvent" and p.get("EventType") == 3600:
                    starts.setdefault(tuple(p["Position"]), (rec["ms"], p["EventData"]))
            for st in breaks:
                pos = tuple(st["break"])
                t0, speed = starts.get(pos, (None, None))
                if t0 is None:
                    print(f"{target:5} {h['name']:10} {pos} N={st['ticks']:3} : pas de début")
                    continue
                updates = []
                for rec in recs:
                    p = rec.get("packet") or {}
                    if rec["name"] == "UpdateBlock" and tuple(p.get("Position", ())) == pos and rec["ms"] >= t0 \
                            and rec["ms"] <= t0 + 10000 and p.get("Layer", 0) == 0:
                        updates.append(f"{rec['ms'] - t0} ms {p.get('NewBlockRuntimeID')}")
                    if rec["name"] == "LevelEvent" and tuple(p.get("Position", ())) == pos and rec["ms"] > t0 \
                            and rec["ms"] <= t0 + 10000 and p.get("EventType") in (3600, 3601):
                        updates.append(f"{rec['ms'] - t0} ms LE{p.get('EventType')}")
                print(f"{target:5} {h['name']:10} {pos} N={st['ticks']:3} vitesse {speed} "
                      f"({65535 / speed:.1f} ticks) : {'; '.join(updates)}")


def speed_group(block):
    """SpeedGroup::of_name de block_break.rs."""
    if block == "web":
        return "web"
    if block in ("vine", "glow_lichen"):
        return "vine"
    if block in ("pumpkin", "carved_pumpkin", "lit_pumpkin", "melon_block", "cocoa", "big_dripleaf", "moss_carpet",
                 "chorus_plant", "chorus_flower"):
        return "sword"
    if block in ("bamboo", "bamboo_sapling"):
        return "sword_instant"
    if block.endswith("_leaves") or block == "azalea_leaves_flowered":
        return "leaves"
    if block.endswith(("_wool", "_wool_slab", "_wool_double_slab", "_wool_stairs")):
        return "wool"
    return ""


def predicted(data, first, block, tool, eff, cond):
    """EventData prévu par block_break.json et les règles de block_break.rs."""
    p = profile_of(data, first, block)
    if p["hardness"] < 0:
        return None
    info = data["tools"].get(f"minecraft:{tool}") if tool not in ("hand", "mace") else None
    t_type = info["tool_type"] if info else 0
    t_level = info["harvest_level"] if info else 0
    compatible = p["tool_type"] == 0 or p["harvest_level"] == 0 or (p["tool_type"] & t_type and t_level >= p["harvest_level"])
    multiplier = 1.5 if compatible or not p["requires_correct_tool"] else 5.0
    correct = p["tool_type"] & t_type != 0
    group = speed_group(block)
    if t_type == SWORD:
        if group == "sword_instant":
            return 65535
        speed = info["efficiency_correct"] if correct else 1.5 if group in ("leaves", "vine", "sword") else 1.0
    elif t_type == SHEARS:
        speed = {"web": 15.0, "leaves": 15.0, "wool": 5.0, "vine": 2.0}.get(group, 1.0)
    else:
        speed = info["efficiency_correct"] if correct and info else 1.0
    if speed > 1 and eff:
        speed += eff * eff + 1
    if p["hardness"] == 0:
        return 65535
    level = int(cond[-1]) if cond and cond[-1].isdigit() else 0
    effects = 1.0
    if cond.startswith(("haste", "conduit")):
        effects = 1 + 0.2 * level
    elif cond.startswith("fatigue"):
        effects = 0.3 ** level
    # Ordre des opérations et float32 de BDS (break_progress_per_tick de block_break.rs).
    denominator = f32(f32(f32(p["hardness"]) * f32(multiplier)) * 20)
    progress = f32(f32(f32(speed) * f32(effects)) / denominator)
    return int(f32(65535 * progress))


def f32(x):
    """Arrondi en float32, comme les calculs de BDS et de mc-rs."""
    return struct.unpack("f", struct.pack("f", x))[0]


def events(path):
    out = {}
    if not path.exists():
        return out
    for line in path.read_text(encoding="utf-8").splitlines():
        rec = json.loads(line)
        if rec["name"] != "LevelEvent" or rec["packet"].get("EventType") != 3600:
            continue
        pos = tuple(rec["packet"]["Position"])
        out.setdefault(pos, []).append(rec["packet"]["EventData"])
    return out


def report(folder):
    suite = json.loads(HARNESS.read_text(encoding="utf-8"))
    data, first = load_data()
    rows = []
    for h in suite["harnesses"]:
        cond = ""
        m = re.search(r"-([a-z]+\d?)$", h["name"])
        if m and m.group(1) in EFFECTS:
            cond = m.group(1)
        elif h["name"].endswith("-haste1conduit2"):
            cond = "conduit2"  # seul le plus fort des deux effets compte
        bds, mcrs = events(folder / f"bds_{h['name']}.jsonl"), events(folder / f"mcrs_{h['name']}.jsonl")
        seen = {}
        tool, eff = "hand", 0
        block = None
        for st in h["steps"]:
            cmd = st.get("command", "")
            if cmd.startswith("/setblock"):
                if not cmd.startswith("/setblock 3 "):  # appui des compléments
                    block = cmd.split()[4]
            elif cmd == "/clear @s":
                tool, eff = "hand", 0
            elif cmd.startswith("/replaceitem"):
                tool = cmd.split()[-1]
            elif cmd.startswith("/enchant"):
                eff = int(cmd.split()[-1])
            elif "break" in st:
                pos = tuple(st["break"])
                k = seen.get(pos, 0)
                seen[pos] = k + 1
                b = bds.get(pos, [])
                c = mcrs.get(pos, [])
                rows.append({
                    "harness": h["name"], "cond": cond, "block": block, "tool": tool, "eff": eff,
                    "bds": b[k] if k < len(b) else None, "mcrs": c[k] if k < len(c) else None,
                    "data": predicted(data, first, block, tool, eff, cond),
                })
    def close(a, b):
        return a is not None and b is not None and a == b
    bad = [r for r in rows if not close(r["bds"], r["data"]) or not close(r["bds"], r["mcrs"])]
    print(f"{len(rows)} cas, {len(set(r['block'] for r in rows))} blocs ; {len(bad)} écarts (BDS, mc-rs, données) :")
    for r in bad:
        secs = f"{65535 / r['bds'] / 20:.3f} s" if r["bds"] else "-"
        print(f"  {r['block']:28} {r['tool'] + (' eff' + str(r['eff']) if r['eff'] else ''):24} {r['cond']:7}"
              f" BDS {str(r['bds']):>6} ({secs})  mc-rs {str(r['mcrs']):>6}  données {str(r['data']):>6}")
    out = folder / "vitesses.json"
    out.write_text(json.dumps(rows, ensure_ascii=False, indent=1), encoding="utf-8")
    print(f"détail : {out}")


if __name__ == "__main__":
    if len(sys.argv) >= 2 and sys.argv[1] == "build":
        build()
    elif len(sys.argv) >= 2 and sys.argv[1] == "duration":
        duration(Path(sys.argv[2]) if len(sys.argv) > 2 else ROOT / "run/parity/results/casse-duree")
    elif len(sys.argv) >= 2 and sys.argv[1] == "report":
        report(Path(sys.argv[2]) if len(sys.argv) > 2 else ROOT / "run/parity/results/casse-vitesses")
    else:
        print(__doc__)
