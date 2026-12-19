"""Command sweep: every form the client suggests, played on BDS and on mc-rs.

    python scripts/dev/command_sweep_suite.py build [group ...]
        writes scripts/dev/bds_capture/harnesses/99-commandes-<group>.json for each group (all groups by
        default) and prints the number of lines per command
    python scripts/dev/command_sweep_suite.py report <group> [results dir]
        reads run/parity/results/commandes-<group>/{bds,mcrs}_<harness>.jsonl and lists, line by line, the
        commands whose answer (CommandOutput, Text) differs between the two servers

The client builds its suggestions from the AvailableCommands catalogue. mc-rs sends the catalogue recorded on BDS
(crates/mc-rs-server/data/bds_available_commands.json), so a form the client offers must work on mc-rs the way it
works on BDS. The generator reads that catalogue and, for each command and each overload, writes test lines: a
base line (first value of each mandatory parameter), then one line per value of each parameter, the others kept at
their base value, then the optional parameters added one by one. Values come from the parameter type: every value
of a hard or soft enum (large enums are sampled, see ENUM_SAMPLE), integers at their bounds, selectors, the clock
markers of SyncWorldClocks, and the namespace variants a player may type (`day` for `minecraft:day`).

One harness per overload; each line is a `command` step whose answer the bench waits for. Each line carries its own
request UUID (suite/harness/rank), so the report pairs the answers of the two servers line by line. Commands that
would break the bench (server stop, bot kicked or deopped, settings that turn cheats off) are left out, with the
reason in EXCLUDED. Method and results: dev-docs/38-PARITE-BDS.md, "Commandes proposées par le client".
"""

import json
import sys
import uuid
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
CATALOG = ROOT / "crates/mc-rs-server/data/bds_available_commands.json"
HARNESSES = ROOT / "scripts/dev/bds_capture/harnesses"

ARG_FLAG_ENUM = 0x20_0000
ARG_FLAG_POSTFIX = 0x100_0000
ARG_FLAG_SOFT_ENUM = 0x400_0000
ARG_FLAG_CHAINED = 0x800_0000

# Enums larger than this are sampled: items, blocks, entities and recipes run to thousands of values, and each of
# them is already played one by one in its own suite (objets, blocs-masse, entites, butin).
ENUM_LIMIT = 48
ENUM_SAMPLE = 16

# Clock markers of the Overworld clock, as BDS 1.26.70.3 lists them in SyncWorldClocks (the client suggests them
# for a CLOCK_TIME_MARKER parameter).
CLOCK_MARKERS = [
    "minecraft:sunrise",
    "minecraft:night",
    "minecraft:noon",
    "minecraft:midnight",
    "minecraft:day",
    "minecraft:sunset",
]

# Commands the sweep does not play, and why.
EXCLUDED = {
    "stop": "stops the server",
    "reload": "reloads functions and scripts, the server pauses",
    "reloadconfig": "reloads the server configuration files",
    "reloadpacketlimitconfig": "reloads the packet limit configuration",
    "kick": "disconnects the bench player",
    "op": "changes the bench player's permissions",
    "deop": "removes the bench player's operator rights, every later command fails",
    "transfer": "sends the bench player to another server",
    "changesetting": "can turn cheats off for the rest of the suite",
    "setmaxplayers": "changes the server's player limit",
    "allowlist": "writes allowlist.json, measured by the liste-autorisation suite",
    "save": "holds and resumes world saving",
    "wsserver": "connects to a WebSocket server",
    "editor-allowlist": "Editor mode only",
    "gametest": "needs the GameTest module",
    "script": "script debugger",
    "packstack": "dumps the pack stack to the server log",
    "serveridentity": "server identity, no gameplay",
    "sendshowstoreoffer": "opens a Marketplace offer",
}

# Groups of commands, played as one suite each (`commandes-<group>`), in the order of the brief.
GROUPS = {
    "time": ["time", "daylock"],
    "gamemode": ["gamemode"],
    "give": ["give", "clear", "replaceitem"],
    "tp": ["teleport"],
    "effect": ["effect"],
}

# Setup shared by every suite: stone platform at y = 199 around (0, 0), fixed day and weather, no mobs.
SETUP = [
    {"console": "gamerule doDaylightCycle false"},
    {"console": "gamerule doWeatherCycle false"},
    {"console": "gamerule doMobSpawning false"},
    {"command": "/fill -6 199 -6 6 199 6 stone"},
    {"command": "/tp @s 0.5 200 0.5"},
    {"wait_chunks": 2},
    {"command": "/kill @e[type=!player]"},
    {"wait": "1s"},
]

# Played before each harness, outside its window: same position, time and weather on both servers.
PREPARE = [
    {"command": "/tp @s 0.5 200 0.5"},
    {"command": "/time set 6000"},
    {"command": "/weather clear"},
]

# Extra preparation per group (a paused clock would freeze the next harnesses).
GROUP_PREPARE = {
    "time": [{"command": "/time resume"}],
    "gamemode": [{"command": "/gamemode survival"}],
    "give": [{"command": "/clear @s"}],
    "tp": [
        {"command": "/tp @s 0.5 200 0.5 0 0"},
        {"command": "/kill @e[type=!player]"},
        {"wait": "2s"},
        {"command": "/kill @e[type=item]"},
    ],
    # Creative: the damage effects (wither 255, fatal_poison) would kill the bench player in survival.
    "effect": [
        {"command": "/gamemode creative @s"},
        {"command": "/effect @s clear"},
        {"command": "/kill @e[type=!player]"},
    ],
}

# Harnesses of lines the generator would not write, per command: lines a player typed, and probes of a rule
# measured on BDS (time past the int32 range, names out of the catalogue).
EXTRA_LINES = {
    "effect": [
        [
            "/effect @s instant_health 40", "/effect @s instant_health 1", "/effect @s instant_health 0",
            "/effect @s instant_damage 20 1", "/effect @s saturation 40", "/effect @s saturation 1",
            {"wait": "3s"}, "/effect @s speed 10", "/effect @s speed 2 1", {"wait": "3s"}, "/effect @s slowness 2 1",
            "/effect @s slowness 10", {"wait": "3s"}, "/effect @s haste 10", "/effect @s haste 2 1",
            "/effect @s clear haste", {"wait": "3s"}, "/effect @s strength 10", "/effect @s strength 10 0 true",
            "/effect @s strength 5", "/effect @s strength 20", "/effect @s strength 2 1", "/effect @s strength 1 2",
            {"wait": "2s"}, "/effect @s strength 0", "/effect @s jump_boost infinite", "/effect @s jump_boost 5 1",
            {"wait": "6s"}, "/effect @s clear",
        ],
        [
            # The cow walks: far enough that `@e` lists it after the armor stand all the same.
            "/summon armor_stand 2 200 0", "/summon cow 5 200 5", "/effect @e[type=armor_stand] speed",
            "/effect @e[type=cow] speed", "/effect @e[type=cow] clear", "/effect @e[type=cow] clear speed",
            "/effect @e speed 5", "/effect @e clear", "/effect @s speed 1.5", "/effect @s speed 1 1.5",
            "/effect @s speed 1000001", "/effect @s speed 1000000", "/effect @s speed 99999999", "/effect @s clear",
            "/effect @s clear unknown", "/effect @s unknown", "/effect @s 1", "/effect @s minecraft:speed",
            "/effect @s SPEED", "/effect @s clear SPEED", "/effect @s clear", "/effect Nobody speed -1",
            "/effect Nobody speed 1 256", "/effect @s speed -1 256",
        ],
        [
            "/effect @s speed 30 0", "/effect @s speed 4 1", "/effect @s speed 2 2", {"wait": "3s"}, "/effect @s clear",
            "/effect @s haste 30 0", "/effect @s haste 2 2", "/effect @s haste 5 1", {"wait": "3s"}, "/time query daytime",
            {"wait": "3s"}, "/effect @s clear", "/summon cow 2 200 2", "/summon cow 3 200 2", "/effect @e[type=cow] speed",
            "/effect @e[type=cow] clear speed", "/effect @e[type=cow] clear speed", "/effect @e[type=cow] clear",
            "/effect @e[type=cow] speed", "/effect @e[type=cow] speed 0", "/effect @e[type=cow] speed 0",
            "/effect @e[type=cow] speed infinite", "/effect @e[type=cow] clear",
        ],
        [
            "/effect @s haste 5 0", "/effect @s haste 2 2", "/effect @s haste 20 1", {"wait": "6s"},
            "/effect @s clear haste", "/effect @s strength 2 2", "/effect @s strength 20 1", "/effect @s strength 5 0", {"wait": "3s"},
            "/effect @s clear",
        ],
        [
            "/effect @s speed 5 0", "/effect @s speed 10 1", {"wait": "6s"}, "/effect @s clear", "/effect @s haste 2 2",
            "/effect @s haste 4 0", "/effect @s haste 6 1", {"wait": "3s"}, "/time query daytime", {"wait": "4s"},
            "/effect @s clear",
        ],
        [
            "/gamemode survival", "/effect @s instant_damage 1 0", {"wait": "1s"}, "/effect @s instant_health 20 0",
            {"wait": "2s"}, "/effect @s instant_damage 20 0", {"wait": "2s"}, "/effect @s saturation 1 0", {"wait": "1s"},
            "/effect @s saturation 20 0", {"wait": "2s"}, "/gamemode creative", "/effect @s clear",
        ],
        [
            "/gamemode survival", "/effect @s hunger 4 100", {"wait": "5s"}, "/effect @s saturation 1 0", {"wait": "1s"},
            "/effect @s saturation 1 255", {"wait": "1s"}, "/effect @s saturation 1 128", {"wait": "1s"},
            "/effect @s saturation 1 127", {"wait": "1s"}, "/effect @s saturation 1 2", {"wait": "1s"},
            "/gamemode creative", "/effect @s clear",
        ],
    ],
    "time": [
        ["/time set minecraft:day next", "/time set minecraft:night previous", "/time set noon stay"],
        [
            "/time set unknown",
            "/time set Day",
            "/time of nether query time",
            "/time set 2147483647",
            "/time add 1",
            "/time set 2147480000",
            "/time add 10000",
            "/time set 2147471999",
            "/time add 1",
            "/time set 2147471998",
            "/time add 1",
            "/time set 2147400000",
            "/time add 2147483647",
        ],
    ],
    # The clock runs only between `/daylock false` and `/daylock true`: a periodic SyncWorldClocks sent while it
    # runs carries a time the comparison cannot match.
    "gamemode": [
        ["/gamemode 2", "/gamemode 3", "/gamemode 4", "/gamemode 5", "/gamemode 6", "/gamemode 7"],
        ["/gamemode Creative", "/gamemode CREATIVE", "/gamemode C", "/gamemode creative Nobody", "/gamemode survival"],
        ["/gamemode default", "/gamemode survival", "/gamemode default", "/gamemode creative", "/gamemode d", "/gamemode 5"],
    ],
    "give": [
        [
            "/give @s stone 32767", "/give @s stone 32768", "/give @s stone 1 32767", "/give @s stone 1 32768",
            "/give @s stone 0 -1", "/give @s stone 1 1 {", "/give @s stone 1 1 []", "/give @s stone 1 1 1",
            '/give @s stone 1 1 {"can_destroy":{"blocks":["stone"]}}',
            '/give @s stone 1 1 {"minecraft:can_destroy":{}}',
            '/give @s stone 1 1 {"minecraft:can_destroy":{"blocks":["notablock"]}}',
            '/give @s stone 1 1 {"minecraft:item_lock":{"mode":"bad"}}',
            '/give @s stone 1 1 {"minecraft:item_lock":{}}',
            '/give @s stone 1 1 {"minecraft:keep_on_death":1}',
            '/give @s stone 1 1 {"minecraft:keep_on_death":{},"minecraft:unknown":{}}',
            '/give @s stone 1 1 {"minecraft:unknown":{},"minecraft:other":{}}',
            '/give @s stone 1 1 {"minecraft:aaa":{},"minecraft:zzz":{}}',
            '/give @s stone 1 1 {"unknown":{}}',
            '/give @s stone 1 1 {"minecraft:can_destroy":1}',
            '/give @s stone 1 1 {"minecraft:can_destroy":{"blocks":[]}}',
            '/give @s stone 1 1 {"minecraft:can_destroy":{"blocks":"stone"}}',
            '/give @s stone 1 1 {"minecraft:can_destroy":{"blocks":[1]}}',
            '/give @s stone 1 1 {"minecraft:can_place_on":{"blocks":["stone"],"x":1}}',
            '/give @s stone 1 1 {"minecraft:item_lock":{"mode":"lock_in_slot","x":1}}',
            '/give @s stone 1 1 {"minecraft:item_lock":{"mode":1}}',
            '/give @s stone 1 1 {"minecraft:keep_on_death":{"x":1}}',
            '/give @s stone 1 1 {"minecraft:keep_on_death":{},"minecraft:keep_on_death":1}',
            "/give @s stone 1 1 [1]", "/give @s stone 1 1 [ ]", '/give @s stone 1 1 {"a":}',
            '/give @s stone 1 1 {"a" 1}', "/give @s stone 1 1 { x", "/tellraw @s {", "/tellraw @s []",
            "/tellraw @s [1]", '/tellraw @s {"rawtext":[{"text":"a"}]} x',
        ],
        [
            "/give @s red_flower", "/give @s red_flower 1 1", "/give @s wool", "/give @s dye", "/give @s coral",
            "/give @s cyan_terracotta 1 1", "/give @s iron_sword 1 5", "/give @s wool 1 14",
        ],
        [
            "/replaceitem entity @s slot.armor.chest 0 iron_chestplate", "/replaceitem entity @s slot.armor.legs 0 iron_helmet",
            "/replaceitem entity @s slot.armor.feet 0 stone", "/replaceitem entity @s slot.armor.head 0 diamond_sword",
            "/replaceitem entity @s slot.weapon.offhand 0 diamond_sword", "/replaceitem entity @s slot.hotbar 1 stone 1 1",
            "/replaceitem entity @s slot.hotbar 2 cyan_terracotta 1 1", "/replaceitem entity @s slot.hotbar 3 wool 1 14",
            "/replaceitem entity @s slot.hotbar 4 iron_sword 1 5", "/replaceitem entity @s slot.hotbar 5 red_flower",
            "/replaceitem entity @s slot.enderchest 3 stone 4",
        ],
        [
            "/replaceitem entity @s slot.armor.legs 0 elytra", "/replaceitem entity @s slot.armor.chest 0 elytra",
            "/replaceitem entity @s slot.armor.feet 0 diamond_boots", "/replaceitem entity @s slot.armor.head 0 carved_pumpkin",
            "/replaceitem entity @s slot.armor.legs 0 keep diamond_leggings", "/replaceitem entity @s slot.armor.chest 0 iron_helmet",
        ],
    ],
    "teleport": [
        [
            "/summon armor_stand 3.5 200 0.5", "/tp ~ ~ ~", "/tp 2 200 2", "/tp @s 0.5 200 0.5 90 45", "/tp @s ~ ~ ~ facing @e[type=armor_stand]",
            "/tp @s ~ ~ ~ facing 0.5 210 5.5", "/tp @e[type=armor_stand] @s", "/tp @s @e[type=armor_stand]", "/tp @e[type=armor_stand] ~ ~ ~5",
            "/tp @s ~ ~ ~ 400 -100", "/tp @s ~ ~ ~ -720 90.5", "/tp @s 0.5 -100 0.5", "/tp @s 0.5 400 0.5",
            "/tp @s 0.5 200 0.5", "/tp @s 0.5 200.5 0.5 true", "/tp @s 0.5 199 0.5 true",
            "/tp @s 0.5 200 0.5 ~ ~", "/tp Nobody @s", "/tp @s Nobody", "/tp @a @a", "/tp @s @r", "/tp 1 2", "/tp @s 1 2",
        ],
        [
            "/summon armor_stand 3.5 200 0.5", "/summon armor_stand 3.5 200 2.5", "/tp @e[type=armor_stand] @s", "/tp @e[type=armor_stand] ~ ~ ~",
            "/tp @e[type=armor_stand] @e[type=armor_stand,c=1]", "/tp @e[type=armor_stand,c=1] @e[type=armor_stand,c=1]", "/tp @s @e[type=armor_stand,c=1]",
            "/tp @e @s", "/tp @s 30000001 200 0", "/tp @s -30000001 200 0", "/tp @s 29999999.9 200 0", "/tp @s 0 200 30000001",
            "/tp @s 0 20000000 0", "/tp @s 0 -20000000 0", "/tp @s 0.5 200 0.5",
        ],
        [
            "/tp @s ~ ~ ~ facing ~ ~ ~", "/tp @s ^ ^ ^1", "/tp @s ~ ~ ~ facing ~ ~1 ~", "/tp @s ~ ~ ~ facing ~ ~-1 ~",
            "/tp @s 0.5 200 0.5 0 0", "/tp @s ~ ~ ~ facing ~ ~1.62 ~-1", "/tp @s ~ ~ ~ facing ~ ~ ~-1", "/tp @s ~ ~ ~ facing ~1 ~ ~",
            "/tp @s ~ ~ ~ facing ~-1 ~ ~", "/tp @s ~ ~ ~ facing ~ ~ ~1", "/tp @s ~ ~ ~ 180", "/tp @s ~ ~ ~ -180", "/tp @s ~ ~ ~ 190",
            "/tp 1abc", "/tp abc1", "/tp 1 @s", "/kill 1", "/kill 1.5", "/kill -1", "/kill 1e", "/tp @s 0.5 200 0.5 0 0",
        ],
        [
            "/tp @s ~ ~ ~ 90 30", "/tp @s ~ ~ ~ facing ~ ~ ~", "/tp @s ~ ~ ~ 90 30", "/tp @s ~ ~ ~ facing ~ ~1.62 ~",
            "/tp @s ~ ~ ~ 90 30", "/tp @s 2.5 200 0.5 facing 2.5 200 0.5", "/tp @s ~ ~ ~ 90 30", "/tp @s ~ ~ ~ facing @s",
            "/tp @s ~ ~ ~ 90 30", "/tp @s ~ ~ ~ facing ~ ~0.001 ~", "/tp @s 0.5 200 0.5 0 0",
        ],
        [
            "/summon armor_stand 3.5 200 0.5", "/summon armor_stand 6.5 200 0.5", "/tp @e ~ ~ ~", "/tp @s ~ ~ ~ 30 45",
            "/tp @s @s", "/tp @e[type=armor_stand,c=1] @s", "/tp @s ~ ~ ~ 0 0", "/tp @s @e[type=armor_stand,c=1]",
            "/tp @s ~ ~ ~ 60 -30", "/tp @a @s", "/tp @s 0.5 200 0.5 0 0",
        ],
    ],
    "clear": [["/give @s stone 5", "/clear @s stone -1 2", "/clear @s stone -2", "/clear @s stone 0 -1", "/clear @s stone 0 -2"]],
    "replaceitem": [
        [
            "/replaceitem entity @s slot.hotbar -1 stone", "/replaceitem entity @s slot.hotbar 8 stone",
            "/replaceitem entity @s slot.hotbar 9 stone", "/replaceitem entity @s slot.inventory 26 stone",
            "/replaceitem entity @s slot.inventory 27 stone", "/replaceitem entity @s slot.enderchest 26 stone",
            "/replaceitem entity @s slot.enderchest 27 stone", "/replaceitem entity @s slot.armor.head 5 stone",
            "/replaceitem entity @s slot.weapon.offhand -3 stone", "/replaceitem entity @s slot.armor.body 0 stone",
            "/replaceitem entity @s slot.hotbar 0 stone 65", "/replaceitem entity @s slot.hotbar 0 stone 0",
            "/replaceitem entity @s slot.hotbar 0 stone 1 -1", "/replaceitem entity @s slot.hotbar 0 stone 1 32768",
            "/replaceitem entity @s slot.hotbar 0 stone 1 0 {}",
            '/replaceitem entity @s slot.hotbar 0 stone 1 0 {"minecraft:unknown":{}}',
            "/replaceitem entity @s slot.hotbar 0 keep stone", "/replaceitem entity @s slot.hotbar 0 destroy dirt",
        ],
    ],
    "daylock": [
        ["/daylock false", "/daylock true"],
        ["/time set 1000", "/daylock true", "/time set 7000", "/daylock", "/time set 8000", "/time pause", "/daylock true"],
    ],
}

# Packets each group compares besides the answers, and how. SyncWorldClocks also leaves every 256 game ticks on
# both servers, at moments that differ: only the packets sent with an answer count (`near`), and a state sent
# again unchanged counts once (`collapse`).
EFFECTS = {
    "time": [{"packets": ["SyncWorldClocks"], "near": ["CommandOutput", "Text"], "collapse": True}],
    "gamemode": [
        {"packets": ["SetPlayerGameType", "UpdatePlayerGameType"], "input_tick": ["Tick"]},
        {"packets": ["UpdateAbilities", "UpdateAdventureSettings"]},
    ],
    "give": [{"inventory": True}],
    "tp": [
        # BDS turns the yaw taken from an entity through floats: 30 comes back as 29.998.
        {"packets": ["MovePlayer"], "where": {"EntityRuntimeID": "$self_runtime"}, "input_tick": ["Tick"], "tolerance": 0.01},
        {"position": True},
    ],
    # MobEffect carries the tick of the player's input: compared with that tick put aside. The duration left to a
    # hidden effect runs from the command that hid it, so it moves with the time between two commands: compared
    # to 2 ticks.
    "effect": [
        {
            "packets": ["MobEffect"],
            "where": {"EntityRuntimeID": "$self_runtime"},
            "input_tick": ["Tick"],
            "fields": ["Operation", "EffectType", "Amplifier", "Particles", "Ambient", "Tick"],
        },
        {"packets": ["MobEffect"], "where": {"EntityRuntimeID": "$self_runtime"}, "fields": ["Duration"], "tolerance": 2},
    ],
}

# Lines whose answer carries a value that depends on timing, and why. They go to a harness of their own whose
# comparison leaves the message parameters out.
VOLATILE = {
    "/time query gametime": "world age in ticks, counted from a start that differs by a few ticks",
    '/give @s stone 1 1 {"a":}': "JSON error text: JsonCpp's on BDS, serde_json's in mc-rs",
}


def load_catalog():
    return json.loads(CATALOG.read_text(encoding="utf-8"))


def spread(values, count):
    """`count` values evenly spread over the list, first and last included."""
    if len(values) <= count:
        return list(values)
    step = (len(values) - 1) / (count - 1)
    return [values[round(i * step)] for i in range(count)]


def namespace_variants(value):
    """Forms a player may type for a namespaced name: without the namespace, in capitals."""
    if not value.startswith("minecraft:"):
        return []
    short = value[len("minecraft:") :]
    return [short, value.upper()]


# Values of a parameter by its name, where its type alone gives no useful line (the item components of `/give`
# are JSON of a given shape).
PARAM_VALUES = {
    "components": [
        '{"minecraft:keep_on_death":{}}',
        '{"minecraft:item_lock":{"mode":"lock_in_slot"}}',
        '{"minecraft:item_lock":{"mode":"lock_in_inventory"}}',
        '{"minecraft:can_destroy":{"blocks":["stone"]}}',
        '{"minecraft:can_place_on":{"blocks":["grass_block"]}}',
        "{}",
        '{"minecraft:unknown":{}}',
    ],
}


class Values:
    """Test values for each parameter type of the catalogue."""

    def __init__(self, catalog):
        self.catalog = catalog
        self.enum_values = catalog["enum_values"]

    def enum(self, index):
        values = [self.enum_values[i] for i in self.catalog["enums"][index]["values"]]
        if len(values) > ENUM_LIMIT:
            values = spread(values, ENUM_SAMPLE)
        out = list(values)
        if len(values) <= ENUM_LIMIT:
            for value in values:
                out += [v for v in namespace_variants(value) if v not in out]
        return out

    def soft_enum(self, index):
        values = list(self.catalog["soft_enums"][index]["values"])
        if len(values) > ENUM_LIMIT:
            values = spread(values, ENUM_SAMPLE)
        out = list(values)
        for value in values:
            out += [v for v in namespace_variants(value) if v not in out]
        return out or ["sweep"]

    def basic(self, kind):
        return {
            1: ["1", "0", "-1", "24000", "2147483647", "-2147483648", "2147483648"],  # int
            3: ["1.5", "0", "-1.5"],  # float
            4: ["1", "~", "~1", "0.5"],  # value
            5: ["1", "*"],  # wildcard int
            6: ["=", "+=", "-=", "*=", "/=", "%=", "<", ">", "><"],  # operator
            7: ["=", "<", "<=", ">", ">="],  # compare operator
            8: ["@s", "@p", "@a", "@r", "@e[type=player]", "{bot}", "@e[type=cow]", "Nobody"],  # target
            10: ["@s", "*"],  # wildcard target
            17: ["sweep"],  # file path
            23: ["1..5", "1", "..5", "5.."],  # integer range
            56: ["sweep"],  # string
            64: ["~ ~ ~", "0 199 0", "^ ^ ^1"],  # block position
            65: ["~ ~ ~", "0.5 200 0.5", "^ ^ ^1"],  # position
            68: ["sweep"],  # message
            70: ["sweep"],  # raw text
            74: ['{"rawtext":[{"text":"sweep"}]}'],  # json
            84: ["[]"],  # block states
            86: CLOCK_MARKERS
            + [v for m in CLOCK_MARKERS for v in namespace_variants(m)]
            + ["minecraft:unknown"],  # clock time marker
            87: ["sweep"],  # poi tags
            88: ["sweep"],  # poi type
            90: ["say sweep"],  # command
        }.get(kind, ["sweep"])

    def of(self, type_info, name=None):
        if name in PARAM_VALUES:
            return PARAM_VALUES[name]
        low = type_info & 0xFFFF
        if type_info & ARG_FLAG_CHAINED:
            return ["run say sweep"]
        if type_info & ARG_FLAG_POSTFIX:
            suffix = self.catalog["suffixes"][low]
            return [f"1{suffix}", f"0{suffix}", f"-1{suffix}"]
        if type_info & ARG_FLAG_SOFT_ENUM:
            return self.soft_enum(low)
        if type_info & ARG_FLAG_ENUM:
            return self.enum(low)
        return self.basic(low)


def overload_lines(name, overload, values):
    """Test lines of one overload: base line, each value of each parameter, optional parameters added."""
    params = overload["parameters"]
    choices = [values.of(p["type"], p["name"]) for p in params]
    base = [c[0] for c in choices]
    mandatory = [i for i, p in enumerate(params) if not p["optional"]]
    first_optional = len(params)
    for i, p in enumerate(params):
        if p["optional"]:
            first_optional = i
            break

    def line(parts):
        return " ".join([f"/{name}"] + parts)

    lines = [line(base[:first_optional])]
    for i in mandatory:
        for value in choices[i][1:]:
            parts = base[:first_optional]
            parts[i] = value
            lines.append(line(parts))
    for end in range(first_optional + 1, len(params) + 1):
        lines.append(line(base[:end]))
        i = end - 1
        for value in choices[i][1:]:
            parts = base[:end]
            parts[i] = value
            lines.append(line(parts))
    seen, out = set(), []
    for item in lines:
        if item not in seen:
            seen.add(item)
            out.append(item)
    return out


def command_lines(catalog, command_name):
    values = Values(catalog)
    command = next(c for c in catalog["commands"] if c["name"] == command_name)
    return [overload_lines(command_name, o, values) for o in command["overloads"]]


def build_group(catalog, group):
    harnesses = []
    for command in GROUPS[group]:
        overloads = command_lines(catalog, command)
        catalogued = len(overloads)
        overloads += EXTRA_LINES.get(command, [])
        # A line is a command, or a step of its own (`{"wait": "3s"}` to let an effect run out).
        volatile = [line for lines in overloads for line in lines if isinstance(line, str) and line in VOLATILE]
        overloads = [[line for line in lines if not isinstance(line, str) or line not in VOLATILE] for lines in overloads]
        for index, lines in enumerate(overloads):
            description = (
                f"Overload {index} of /{command}, as the AvailableCommands catalogue lists it."
                if index < catalogued
                else f"Lines of /{command} out of the catalogue (EXTRA_LINES)."
            )
            harness = {
                "name": f"{command}-{index}",
                "domain": "commandes",
                "description": description,
                "prepare": PREPARE + GROUP_PREPARE.get(group, []),
                "steps": [line if isinstance(line, dict) else {"command": line} for line in lines],
                "compare": [{"packets": ["CommandOutput", "Text"]}],
            }
            harness["compare"] += [dict(effect) for effect in EFFECTS.get(group, [])]
            harnesses.append(harness)
            print(f"  {command}-{index}: {len(lines)} lines")
        if volatile:
            harnesses.append(
                {
                    "name": f"{command}-volatile",
                    "domain": "commandes",
                    "description": "Answers whose parameters depend on timing: "
                    + "; ".join(f"{line}, {VOLATILE[line]}" for line in volatile),
                    "prepare": PREPARE + GROUP_PREPARE.get(group, []),
                    "steps": [{"command": line} for line in volatile],
                    "compare": [{"packets": ["CommandOutput", "Text"], "ignore": ["OutputMessages.Parameters"]}],
                }
            )
    suite = {
        "suite": f"commandes-{group}",
        "description": (
            "Every form the client suggests for these commands (AvailableCommands catalogue), "
            "written by scripts/dev/command_sweep_suite.py: answer and effect on both servers."
        ),
        "setup": SETUP,
        "harnesses": harnesses,
    }
    path = HARNESSES / f"99-commandes-{group}.json"
    path.write_text(json.dumps(suite, ensure_ascii=False, indent=2) + "\n", encoding="utf-8", newline="\n")
    total = sum(len(h["steps"]) for h in harnesses)
    print(f"{path.name}: {len(harnesses)} harnesses, {total} lines")


def request_ids(suite, harness, count):
    """Request UUIDs the bench gives the steps of a harness (parity.go: SHA-1 of suite/harness/rank)."""
    return [str(uuid.uuid5(uuid.NAMESPACE_OID, f"{suite}/{harness}/{i}")) for i in range(count)]


def answers(path):
    """Answers in a harness window, by request UUID: CommandOutput messages and the Text packets that came
    before it (the servers send the Text of a command, `/give` to its recipient, ahead of its CommandOutput)."""
    by_id, order, pending = {}, [], []
    if not path.exists():
        return by_id, order
    for raw in path.read_text(encoding="utf-8").splitlines():
        record = json.loads(raw)
        packet = record.get("packet") or {}
        if record.get("name") == "CommandOutput":
            origin = packet.get("CommandOrigin") or {}
            rid = str(origin.get("UUID", "")).lower()
            by_id[rid] = {
                "success": packet.get("SuccessCount"),
                "messages": [
                    [m.get("Message"), m.get("Parameters"), m.get("Success")] for m in packet.get("OutputMessages") or []
                ],
                "text": pending,
            }
            pending = []
            order.append(rid)
        elif record.get("name") == "Text":
            pending.append([packet.get("TextType"), packet.get("Message"), packet.get("Parameters")])
    return by_id, order


def report(group, results=None):
    suite = f"commandes-{group}"
    folder = Path(results) if results else ROOT / "run/parity/results" / suite
    data = json.loads((HARNESSES / f"99-commandes-{group}.json").read_text(encoding="utf-8"))
    differing = 0
    for harness in data["harnesses"]:
        # The request UUID counts every step, waits included.
        ids = request_ids(suite, harness["name"], len(harness["steps"]))
        lines = [(step["command"], rid) for step, rid in zip(harness["steps"], ids) if "command" in step]
        bds, _ = answers(folder / f"bds_{harness['name']}.jsonl")
        mcrs, _ = answers(folder / f"mcrs_{harness['name']}.jsonl")
        for line, rid in lines:
            a, b = bds.get(rid), mcrs.get(rid)
            if a == b:
                continue
            differing += 1
            print(f"{harness['name']}  {line}")
            print(f"    bds : {json.dumps(a, ensure_ascii=False)}")
            print(f"    mcrs: {json.dumps(b, ensure_ascii=False)}")
    print(f"{differing} differing lines")


def main():
    if len(sys.argv) < 2 or sys.argv[1] not in ("build", "report"):
        print(__doc__)
        sys.exit(1)
    catalog = load_catalog()
    if sys.argv[1] == "build":
        for group in sys.argv[2:] or list(GROUPS):
            build_group(catalog, group)
    else:
        report(sys.argv[2], sys.argv[3] if len(sys.argv) > 3 else None)


if __name__ == "__main__":
    main()
