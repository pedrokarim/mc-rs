"""Quick command pass: one to three common forms of the commands the full sweep has not covered.

    python scripts/dev/command_quick_suite.py build
        writes scripts/dev/bds_capture/harnesses/99-commandes-rapide.json
    python scripts/dev/command_quick_suite.py report [results dir]
        lists the lines whose answer differs between BDS and mc-rs (see command_sweep_suite.py)

command_sweep_suite.py plays every form of a command; this suite plays the lines a player or an operator types, one
harness per command. Commands whose common form another suite already compares are left out, with their proof in
MEASURED_ELSEWHERE.
"""

import json
import sys

import command_sweep_suite as sweep

GROUP = "rapide"

# Commands whose answer another suite already compares on its common form.
MEASURED_ELSEWHERE = {
    "camera": "camera/libre-position",
    "camerashake": "camera/secousses",
    "damage": "joueur/degats",
    "difficulty": "commandes/difficulty",
    "hud": "camera/interface",
    "list": "sans-triche/commande-permise",
    "locate": "biomes/locate-bamboo_jungle",
    "testfor": "dragon/cristaux",
    "testforblock": "dragon/cristaux",
    "xp": "commandes/xp",
}

# Commands mc-rs does not run.
ABSENT = {"place": "structures, pools, features and feature rules placed on demand"}

# Functions of the bench behaviour pack.
FUNCTIONS = {"sweep/hello": "say hello\nsetblock 3 200 3 gold_block"}

PREPARE = [
    {"command": "/gamemode creative @s"},
    {"command": "/kill @e[type=!player]"},
    {"wait": "1s"},
    {"command": "/fill -6 200 -6 6 206 6 air"},
    {"command": "/clear @s"},
    *sweep.PREPARE,
]

PLATFORM = {"from": [-6, 199, -6], "to": [6, 206, 6]}

# Command: lines (a dict is a step of its own), then what is compared besides the answers.
QUICK = {
    # Texts
    "say": (["/say hello", "/say hello @s"], []),
    "me": (["/me waves"], []),
    "tell": (["/tell @s hello", "/msg @s hello", "/tell Nobody hello"], []),
    "tellraw": (
        ['/tellraw @s {"rawtext":[{"text":"hello"}]}', '/tellraw @s {"rawtext":[{"selector":"@s"}]}'],
        [],
    ),
    "title": (
        ["/title @s title Hello", "/title @s actionbar Hello", "/title @s times 10 40 10", "/title @s clear"],
        [{"packets": ["SetTitle"]}],
    ),
    "titleraw": (
        ['/titleraw @s title {"rawtext":[{"text":"hello"}]}', "/titleraw @s reset"],
        [{"packets": ["SetTitle"]}],
    ),
    # Player
    "aimassist": (["/aimassist @s set", "/aimassist @s clear"], [{"packets": ["CameraAimAssist"]}]),
    "controlscheme": (
        ["/controlscheme @s set player_relative", "/controlscheme @s clear"],
        [{"packets": ["ClientBoundControlSchemeSet"]}],
    ),
    "inputpermission": (
        [
            "/inputpermission query @s movement",
            "/inputpermission set @s movement disabled",
            "/inputpermission set @s movement enabled",
        ],
        [{"packets": ["UpdateClientInputLocks"]}],
    ),
    "spawnpoint": (["/spawnpoint", "/spawnpoint @s 2 200 2"], [{"packets": ["SetSpawnPosition"]}]),
    "clearspawnpoint": (["/clearspawnpoint @s", "/clearspawnpoint"], [{"packets": ["SetSpawnPosition"]}]),
    "setworldspawn": (["/setworldspawn", "/setworldspawn 2 200 2"], [{"packets": ["SetSpawnPosition"]}]),
    "permission": (["/permission list", "/permission set @s operator"], []),
    "recipe": (
        ["/recipe give @s minecraft:oak_planks", "/recipe take @s minecraft:oak_planks"],
        [{"packets": ["UnlockedRecipes"]}],
    ),
    "tag": (["/tag @s add sweep", "/tag @s list", "/tag @s remove sweep", "/tag @s list"], []),
    "scoreboard": (
        [
            "/scoreboard objectives add quick dummy",
            "/scoreboard objectives setdisplay sidebar quick",
            "/scoreboard players set @s quick 3",
            "/scoreboard players add @s quick 2",
            "/scoreboard players list @s",
            "/scoreboard players set ghost quick 1",
            "/scoreboard objectives remove quick",
            "/scoreboard objectives add hidden dummy",
            "/scoreboard players set @s hidden 1",
            "/scoreboard objectives remove hidden",
        ],
        [{"packets": ["SetDisplayObjective", "SetScore", "RemoveObjective"]}],
    ),
    # Presentation
    "fog": (
        [
            "/fog @s push minecraft:fog_hell quick",
            "/fog @s pop quick",
            "/fog @s remove quick",
        ],
        [{"packets": ["PlayerFog"]}],
    ),
    "music": (["/music play music.game", "/music volume 0.5", "/music stop"], [{"packets": ["PlaySound", "StopSound"]}]),
    "particle": (
        ["/particle minecraft:basic_flame_particle 2 201 2", "/particle minecraft:basic_flame_particle"],
        [{"packets": ["SpawnParticleEffect"]}],
    ),
    "playanimation": (["/playanimation @s animation.player.sleeping"], [{"packets": ["AnimateEntity"]}]),
    "playsound": (
        ["/playsound random.orb", "/playsound random.orb @s", "/playsound note.harp @s 2 200 2 1 2"],
        [{"packets": ["PlaySound"]}],
    ),
    "stopsound": (["/stopsound @s random.orb", "/stopsound @s"], [{"packets": ["StopSound"]}]),
    # Entities
    "dialogue": (
        [
            "/summon npc 2 200 2",
            {"wait": "1s"},
            "/dialogue open @e[type=npc,c=1] @s",
            "/dialogue change @e[type=npc,c=1] quick",
        ],
        [],
    ),
    "event": (
        [
            "/summon creeper 3 200 3",
            {"wait": "1s"},
            "/event entity @e[type=creeper] minecraft:become_charged",
            "/event entity @e[type=creeper] minecraft:unknown",
        ],
        [],
    ),
    "ride": (
        [
            "/summon horse 3 200 3",
            {"wait": "1s"},
            "/ride @e[type=horse] summon_rider zombie",
            "/ride @e[type=horse] evict_riders",
            "/ride @s start_riding @e[type=horse,c=1] teleport_rider",
            {"wait": "1s"},
            "/ride @s stop_riding",
        ],
        [{"packets": ["SetActorLink"]}],
    ),
    "mobevent": (
        ["/mobevent events_enabled", "/mobevent events_enabled false", "/mobevent events_enabled true"],
        [],
    ),
    # World
    "testforblocks": (["/testforblocks -2 199 -2 0 199 0 2 199 2", "/testforblocks -2 199 -2 0 199 0 2 200 2"], []),
    "tickingarea": (
        [
            "/tickingarea add 0 0 0 15 0 15 quick",
            "/tickingarea list",
            "/tickingarea remove quick",
            "/tickingarea list",
        ],
        [],
    ),
    "structure": (
        [
            "/setblock 2 200 2 gold_block",
            "/structure save quick 2 199 2 3 201 3",
            "/structure load quick -4 200 -4",
            "/structure delete quick",
        ],
        [{"blocks": PLATFORM}],
    ),
    "loot": (
        [
            "/loot give @s mine 0 199 0 diamond_pickaxe",
            "/loot spawn 2 200 2 mine 0 199 0 diamond_pickaxe",
        ],
        [{"inventory": True}],
    ),
    "function": (["/function sweep/hello", "/function sweep/unknown"], [{"blocks": PLATFORM}]),
    "schedule-delay": (["/schedule delay add sweep/hello 1s", {"wait": "2s"}], [{"blocks": PLATFORM}]),
    "schedule-clear": (["/schedule clear sweep/hello", "/schedule clear sweep/hello"], []),
    # Twice: the area is loaded, BDS runs the function on the spot.
    "schedule-area": (
        [
            "/schedule on_area_loaded add 0 199 0 1 200 1 sweep/hello",
            {"wait": "1s"},
            "/schedule on_area_loaded add 0 199 0 1 200 1 sweep/hello",
            {"wait": "1s"},
        ],
        [{"blocks": PLATFORM}],
    ),
    "scriptevent": (["/scriptevent sweep:test hello"], []),
    # The bench player ends at a random place: last.
    "spreadplayers": (["/spreadplayers 0 0 1 4 @s"], []),
}

# Message parameters that differ from one run to the next, and why.
IGNORE = {
    "spreadplayers": "distances measured after a random draw",
    "schedule-delay": "tick the function runs at, counted from a world age that differs",
}

# Steps added to PREPARE, out of the compared window.
EXTRA_PREPARE = {"schedule-clear": [{"command": "/schedule delay add sweep/hello 10000"}]}


def build():
    harnesses = []
    for name, (lines, effects) in QUICK.items():
        answers = {"packets": ["CommandOutput", "Text"]}
        description = f"Common forms of /{name.partition('-')[0]}."
        if name in IGNORE:
            answers["ignore"] = ["OutputMessages.Parameters"]
            description += f" Message parameters left out: {IGNORE[name]}."
        harnesses.append(
            {
                "name": name,
                "domain": "commandes",
                "description": description,
                "prepare": PREPARE + EXTRA_PREPARE.get(name, []),
                "steps": [line if isinstance(line, dict) else {"command": line} for line in lines],
                "compare": [answers, *effects],
            }
        )
    suite = {
        "suite": f"commandes-{GROUP}",
        "description": (
            "Common forms of the commands out of the full sweep, "
            "written by scripts/dev/command_quick_suite.py: answer and effect on both servers."
        ),
        "world": {"functions": FUNCTIONS},
        "setup": [{"console": "gamerule doMobLoot false"}, *sweep.SETUP],
        "harnesses": harnesses,
    }
    path = sweep.HARNESSES / f"99-commandes-{GROUP}.json"
    path.write_text(json.dumps(suite, ensure_ascii=False, indent=2) + "\n", encoding="utf-8", newline="\n")
    print(f"{path.name}: {len(harnesses)} harnesses, {sum(len(h['steps']) for h in harnesses)} steps")


def main():
    if len(sys.argv) < 2 or sys.argv[1] not in ("build", "report"):
        print(__doc__)
        sys.exit(1)
    if sys.argv[1] == "build":
        build()
    else:
        sweep.report(GROUP, sys.argv[2] if len(sys.argv) > 2 else None)


if __name__ == "__main__":
    main()
