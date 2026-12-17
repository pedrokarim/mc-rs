"""Construit la table des blocs des gabarits de structures : état Java -> état Bedrock.

BDS livre ses gabarits de structures (`behavior_packs/*/structures/**/*.nbt`) au format Java (NBT gros-boutiste
compressé, palette `Name` + `Properties` aux noms Java) et les convertit au chargement. mc-rs fait la même
conversion avec cette table, limitée aux états réellement présents dans les gabarits copiés dans
`crates/mc-rs-server/data/structures/`.

Sources :
- table Java -> Bedrock de PrismarineJS minecraft-data, `data/bedrock/1.26.0/blocksJ2B.json` ;
- états par défaut des blocs Java (`blocks/data.json` du tag `26.2-summary` de misode/mcmeta), pour compléter
  les gabarits qui omettent des propriétés (`waterlogged`, `powered`…) ;
- états de voisinage de Bedrock 1.26.50 (`minecraft:corner`, `minecraft:connection_*`), absents de la table
  1.26.0, déduits des propriétés Java (`neighbour_states`) ;
- quelques noms d'avant l'aplatissement de Java 1.13 (`planks[variant=oak]`…), renommés ici selon
  l'aplatissement de Java (`legacy` ci-dessous), et les écarts de BDS pour les gabarits sans `DataVersion`
  (`undated_state`).

Les états Bedrock produits sont vérifiés côté Rust contre la palette 1.26.50 (test
`structures::template::tests::block_table_resolves`). Un état sans correspondance est écrit `null` et
listé à la fin : le gabarit le pose en air.

Usage : python scripts/dev/build_structure_blocks.py <blocksJ2B.json> <data.json 26.2-summary>
"""
import json
import sys
from pathlib import Path

import nbtlib

ROOT = Path(__file__).resolve().parents[2]
TEMPLATES = ROOT / 'crates/mc-rs-server/data/structures'
OUT = TEMPLATES / 'java_blocks.json'

j2b = json.load(open(sys.argv[1], encoding='utf-8'))
java_blocks = json.load(open(sys.argv[2], encoding='utf-8'))

WOOD = ['oak', 'spruce', 'birch', 'jungle', 'acacia', 'dark_oak']
COLORS = {'silver': 'light_gray'}
# États posés par les processeurs de vanilla (mousse, rues, etc.), absents des palettes des gabarits.
EXTRA = [
    'minecraft:mossy_cobblestone', 'minecraft:mossy_stone_bricks', 'minecraft:cracked_stone_bricks',
    'minecraft:cobblestone', 'minecraft:dirt_path', 'minecraft:grass_block', 'minecraft:water', 'minecraft:dirt',
    'minecraft:oak_planks', 'minecraft:spruce_planks', 'minecraft:snow_block', 'minecraft:packed_ice',
    'minecraft:smooth_sandstone', 'minecraft:red_sand', 'minecraft:magma_block', 'minecraft:netherrack',
    'minecraft:gold_block', 'minecraft:blackstone', 'minecraft:gilded_blackstone', 'minecraft:obsidian',
    'minecraft:crying_obsidian', 'minecraft:air', 'minecraft:mossy_stone_brick_stairs', 'minecraft:stone_bricks',
    'minecraft:polished_blackstone_bricks', 'minecraft:cracked_polished_blackstone_bricks',
    'minecraft:lava', 'minecraft:jungle_planks', 'minecraft:spruce_log', 'minecraft:oak_log',
]


def color(c):
    return COLORS.get(c, c)


def legacy(name, props):
    """Nom et propriétés Java modernes d'un bloc écrit avec un nom d'avant l'aplatissement (1.13)."""
    p = dict(props)
    v = p.pop('variant', None)
    if name == 'planks':
        return f'{v}_planks', {}
    if name == 'cauldron' and 'level' in p:
        # Pre-1.17 Java cauldron: filled with water from level 1 up (`water_cauldron`), as BDS converts it
        # (tannery of the plains village at chunk (-44, -94), `structures` suite: `fill_level=6`).
        level = p.pop('level')
        return ('cauldron', {}) if level == '0' else ('water_cauldron', {'level': level})
    if name == 'wooden_slab':
        return f'{v}_slab', {'type': p.get('half', 'bottom')}
    if name == 'double_wooden_slab':
        return f'{v}_slab', {'type': 'double'}
    if name in ('log', 'log2'):
        return f'{v}_log', {'axis': p.get('axis', 'y')}
    if name in ('leaves', 'leaves2'):
        return f'{v}_leaves', {'persistent': 'true' if p.get('decayable') == 'false' else 'false'}
    if name == 'stone':
        return {'stone': 'stone', 'granite': 'granite', 'smooth_granite': 'polished_granite',
                'diorite': 'diorite', 'smooth_diorite': 'polished_diorite', 'andesite': 'andesite',
                'smooth_andesite': 'polished_andesite'}.get(v), {}
    if name == 'stonebrick':
        return {'stonebrick': 'stone_bricks', 'mossy_stonebrick': 'mossy_stone_bricks',
                'cracked_stonebrick': 'cracked_stone_bricks',
                'chiseled_stonebrick': 'chiseled_stone_bricks'}.get(v), {}
    if name == 'stone_slab':
        return {'cobblestone': 'cobblestone_slab', 'stone': 'smooth_stone_slab', 'smoothstone': 'smooth_stone_slab',
                'sandstone': 'sandstone_slab',
                'brick': 'brick_slab', 'stone_brick': 'stone_brick_slab'}.get(v), {'type': p.get('half', 'bottom')}
    if name == 'double_stone_slab':
        return {'smoothstone': 'smooth_stone_slab', 'stone': 'smooth_stone_slab',
                'cobblestone': 'cobblestone_slab'}.get(v), {'type': 'double'}
    if name == 'purpur_slab':
        return 'purpur_slab', {'type': p.get('half', 'bottom')}
    if name in ('carpet', 'wool', 'stained_glass', 'stained_glass_pane', 'stained_hardened_clay'):
        suffix = {'carpet': 'carpet', 'wool': 'wool', 'stained_glass': 'stained_glass',
                  'stained_glass_pane': 'stained_glass_pane', 'stained_hardened_clay': 'terracotta'}[name]
        return f"{color(p.pop('color'))}_{suffix}", p
    if name == 'sapling':
        return f"{p['type']}_sapling", {'stage': p.get('stage', '0')}
    if name == 'dirt':
        return {'dirt': 'dirt', 'coarse_dirt': 'coarse_dirt', 'podzol': 'podzol'}.get(v), {}
    if name == 'sand':
        return {'sand': 'sand', 'red_sand': 'red_sand'}.get(v), {}
    if name == 'monster_egg':
        return {'cobblestone': 'infested_cobblestone', 'stone': 'infested_stone',
                'stone_brick': 'infested_stone_bricks', 'mossy_brick': 'infested_mossy_stone_bricks',
                'chiseled_brick': 'infested_chiseled_stone_bricks'}.get(v), {}
    if name == 'illager_captain_wall_banner':
        # Bannière de capitaine (Bedrock) : le motif est dans l'entité de bloc, pas dans l'état.
        return 'white_wall_banner', {'facing': p['facing']}
    if name == 'torch':
        f = p.get('facing', 'up')
        return ('torch', {}) if f == 'up' else ('wall_torch', {'facing': f})
    if name == 'flower_pot':
        contents = p.get('contents', 'empty')
        return ('flower_pot' if contents == 'empty' else f'potted_{contents}'), {}
    if name in ('pumpkin_stem', 'melon_stem') and p.get('facing', 'up') != 'up':
        return f'attached_{name}', {'facing': p['facing']}
    if name == 'pumpkin' and 'facing' in p:
        return 'carved_pumpkin', {'facing': p['facing']}
    if name == 'anvil' and 'damage' in p:
        return {'0': 'anvil', '1': 'chipped_anvil', '2': 'damaged_anvil'}[p.pop('damage')], p
    if name == 'skull':
        f = p.get('facing', 'up')
        return ('skeleton_skull', {}) if f == 'up' else ('skeleton_wall_skull', {'facing': f})
    renames = {'fence': 'oak_fence', 'wooden_door': 'oak_door', 'trapdoor': 'oak_trapdoor',
               'grass_path': 'dirt_path', 'grass': 'short_grass', 'web': 'cobweb', 'waterlily': 'lily_pad',
               'melon_block': 'melon', 'mob_spawner': 'spawner', 'end_bricks': 'end_stone_bricks',
               'wall_sign': 'oak_wall_sign', 'wall_banner': 'white_wall_banner',
               # Java 1.21.9 : la chaîne devient `iron_chain` (gabarits des chambres d'épreuves).
               'chain': 'iron_chain'}
    if name in renames:
        return renames[name], p
    return name, props


def undated_state(short, props):
    """Noms des gabarits sans `DataVersion` (manoir), tels que BDS 1.26.66 les pose (relevé sur deux manoirs) :
    `stone_stairs` y est l'escalier de pierre taillée d'avant l'aplatissement (`cobblestone_stairs`), et toute
    dalle de bois `wooden_slab` devient une dalle de chêne, quelle que soit sa variante."""
    if short == 'stone_stairs':
        return 'cobblestone_stairs', props
    if short == 'wooden_slab':
        return short, {**props, 'variant': 'oak'}
    return short, props


def java_state(name, props, undated=False):
    """Nom court et propriétés complètes (état par défaut de Java pour celles qui manquent), ou None."""
    short = name.removeprefix('minecraft:')
    if undated:
        short, props = undated_state(short, props)
    # Nom ancien, ou nom resté le même avec des propriétés d'avant 1.13 (`purpur_slab[half=top,variant=…]`).
    if short not in java_blocks or any(k not in java_blocks[short][0] for k in props):
        short, props = legacy(short, props)
    if short is None or short not in java_blocks:
        return None
    defs, default = java_blocks[short]
    if short.endswith('_wall') and props.get('north') in ('true', 'false'):
        # Murets d'avant Java 1.16 : côtés booléens, devenus none / low / tall.
        props = {k: ({'true': 'low', 'false': 'none'}[v] if k in ('north', 'south', 'east', 'west') else v)
                 for k, v in props.items()}
    return short, {k: str(props.get(k, default[k])) for k in defs}


CW = {'north': 'east', 'east': 'south', 'south': 'west', 'west': 'north'}
FB = {'east': 'west', 'west': 'east'}  # Mirror.FRONT_BACK : x inversé


def rotate(name, props):
    """`BlockState.rotate(Rotation.CLOCKWISE_90)` de Java, pour les propriétés des gabarits."""
    p = dict(props)
    if p.get('facing') in CW:
        p['facing'] = CW[p['facing']]
    if p.get('axis') in ('x', 'z'):
        p['axis'] = 'z' if p['axis'] == 'x' else 'x'
    if 'rotation' in p:
        p['rotation'] = str((int(p['rotation']) + 4) % 16)
    if all(k in props for k in CW):
        for k in CW:
            p[CW[k]] = props[k]
    if 'shape' in p and ('rail' in name):
        rails = {'north_south': 'east_west', 'east_west': 'north_south', 'ascending_east': 'ascending_south',
                 'ascending_south': 'ascending_west', 'ascending_west': 'ascending_north',
                 'ascending_north': 'ascending_east', 'south_east': 'south_west', 'south_west': 'north_west',
                 'north_west': 'north_east', 'north_east': 'south_east'}
        p['shape'] = rails[p['shape']]
    return p


def mirror(name, props):
    """`BlockState.mirror(Mirror.FRONT_BACK)` de Java (est et ouest échangés)."""
    p = dict(props)
    if p.get('facing') in FB:
        p['facing'] = FB[p['facing']]
        if 'stairs' in name and p.get('shape', 'straight') != 'straight':
            p['shape'] = {'inner_left': 'inner_right', 'inner_right': 'inner_left',
                          'outer_left': 'outer_right', 'outer_right': 'outer_left'}[p['shape']]
    elif 'stairs' in name and p.get('shape', 'straight') != 'straight' and p.get('facing') in ('north', 'south'):
        p['shape'] = {'inner_left': 'inner_right', 'inner_right': 'inner_left',
                      'outer_left': 'outer_right', 'outer_right': 'outer_left'}[p['shape']]
    if 'hinge' in p and p.get('facing') in ('north', 'south'):
        p['hinge'] = 'left' if p['hinge'] == 'right' else 'right'
    if 'rotation' in p:
        p['rotation'] = str((16 - int(p['rotation'])) % 16)
    if 'east' in props and 'west' in props:
        p['east'], p['west'] = props['west'], props['east']
    return p


def bedrock_spec(target):
    """`minecraft:x[a=b,minecraft:c=d]` -> syntaxe de `block_state_lookup::resolve` (clés entre guillemets)."""
    name, _, rest = target.partition('[')
    rest = rest.rstrip(']')
    if not rest:
        return name
    pairs = [p.split('=', 1) for p in rest.split(',')]
    return name + '[' + ','.join(f'"{k}"={v}' for k, v in pairs) + ']'


LEGACY_DOORS = {f'{w}_door' for w in WOOD} | {'iron_door'}
CORNERS = {'straight': 'none', 'inner_left': 'inner_left', 'inner_right': 'inner_right',
           'outer_left': 'outer_left', 'outer_right': 'outer_right'}


def neighbour_states(short, props, target, undated=False):
    """Ajoute à l'état Bedrock les états de voisinage apparus en 1.26.50 que la table 1.26.0 ignore :
    `minecraft:corner` des escaliers (propriété Java `shape`) et `minecraft:connection_*` des barrières, vitres
    et barreaux (propriétés Java `north`, `east`, `south`, `west`). BDS les reprend du gabarit. Corrige aussi
    les portes en bois et en fer, que BDS convertit par leurs anciennes valeurs de données (relevé sur les
    épaves et les villages de BDS 1.26.66)."""
    extra = []
    if short.endswith('_stairs') and 'shape' in props:
        extra.append(f"minecraft:corner={CORNERS[props['shape']]}")
    if (short.endswith('_fence') or short.endswith('_pane') or short.endswith('_bars'))             and all(props.get(k) in ('true', 'false') for k in CW):
        for k in ('east', 'north', 'south', 'west'):
            extra.append(f"minecraft:connection_{k}={1 if props[k] == 'true' else 0}")
    if short == 'redstone_wire' and all(k in props for k in CW):
        # Redstone wire connections, added in 1.26.50: BDS keeps the template ones (ancient cities, `structures`
        # suite).
        for k in ('east', 'north', 'south', 'west'):
            extra.append(f"redstone_{k}={props[k]}")
    name, _, rest = target.partition('[')
    rest = rest.rstrip(']')
    parts = [r for r in rest.split(',') if r]
    fixed = {}
    if short in LEGACY_DOORS:
        # Porte d'avant l'aplatissement : comme dans ses anciennes valeurs de données, BDS ne garde que
        # l'orientation et l'ouverture sur le bas, que la charnière sur le haut (haut orienté au sud).
        upper = props.get('half') == 'upper'
        fixed = {'door_hinge_bit': None if upper else 'false'}
        if upper:
            fixed.update({'minecraft:cardinal_direction': 'south', 'open_bit': 'false'})
    elif short.endswith('copper_door'):
        # Portes en cuivre des chambres d'épreuves (relevé sur BDS 1.26.66) : le bas garde l'orientation Java
        # telle quelle, sans charnière ; le haut garde la charnière, orienté d'un quart de tour dans le sens
        # horaire (charnière à gauche) ou antihoraire (à droite).
        facing = props['facing']
        if props.get('half') == 'upper':
            side = CW[facing] if props.get('hinge') == 'left' else CW[CW[CW[facing]]]
            fixed = {'minecraft:cardinal_direction': side}
        else:
            fixed = {'minecraft:cardinal_direction': facing, 'door_hinge_bit': 'false'}
    elif short == 'decorated_pot':
        # BDS oriente le pot à l'opposé de la table de Geyser (chambres d'épreuves, BDS 1.26.66).
        d = next(int(v) for k, v in (q.split('=', 1) for q in parts) if k == 'direction')
        fixed = {'direction': str((d + 2) % 4)}
    elif short == 'redstone_wire':
        # BDS places template redstone wire unpowered, whatever `power` says (ancient cities, `structures` suite).
        fixed = {'redstone_signal': '0'}
    elif short == 'bell':
        # BDS turns template bells half a turn, standing or hanging (5 bells out of 5 in the villages of the
        # `structures` suite).
        d = next(int(v) for k, v in (q.split('=', 1) for q in parts) if k == 'direction')
        fixed = {'direction': str((d + 2) % 4)}
    elif short == 'farmland' and not undated:
        # BDS places the farmland of dated templates dry, whatever `moisture` says (27 blocks out of 27 in the small
        # farm of the plains village at chunk (-44, -94), `structures` suite). The mansion, whose templates have no
        # `DataVersion`, keeps `moisture=7`: its two measured mansions have that farmland and no state gap there.
        fixed = {'moisturized_amount': '0'}
    elif short == 'hopper':
        # `toggle_bit` vaut 1 pour un entonnoir bloqué : l'inverse de `enabled` (BDS 1.26.66).
        fixed = {'toggle_bit': 'false' if props.get('enabled') == 'true' else 'true'}
    parts = [f"{k}={fixed[k]}" if fixed.get(k) is not None else f"{k}={v}"
             for k, v in (q.split('=', 1) for q in parts)]
    if not extra and not fixed:
        return target
    parts += extra
    return f"{name}[{','.join(parts)}]"


def parse_state(text):
    name, _, rest = text.strip().partition('[')
    rest = rest.rstrip(']')
    props = dict(p.split('=', 1) for p in rest.split(',')) if rest else {}
    return name, props


specs = []
spec_index = {}
table = {}
missing = set()


def variants(raw, undated=False):
    """Huit états Bedrock (indices dans `specs`) : rotations 0, 90, 180, 270 sans miroir, puis avec miroir."""
    name, props = parse_state(raw)
    st = java_state(name, props, undated)
    if st is None:
        missing.add(raw)
        return None
    short, full = st
    if short == 'oxidized_copper_trapdoor' and full.get('facing') == 'north':
        # BDS 1.26.66 convertit cette trappe tournée au nord comme si elle était tournée au sud, avant la
        # rotation de la pièce (30 trappes de `trial_chambers/chamber/chamber_8`, sous deux rotations).
        full = {**full, 'facing': 'south'}
    out = []
    for m in (False, True):
        p = mirror(short, full) if m else full
        for _ in range(4):
            key = f"minecraft:{short}[{','.join(f'{k}={p[k]}' for k in sorted(p))}]"
            target = j2b.get(key)
            if target is None:
                missing.add(key)
                out.append(-1)
            else:
                if undated and name == 'minecraft:pumpkin':
                    # Citrouille orientée d'avant l'aplatissement : BDS pose une citrouille Bedrock (qui a une
                    # face) dans l'orientation de la citrouille sculptée de Java (manoir, BDS 1.26.66).
                    target = target.replace('minecraft:carved_pumpkin', 'minecraft:pumpkin')
                spec = bedrock_spec(neighbour_states(short, p, target, undated))
                if spec not in spec_index:
                    spec_index[spec] = len(specs)
                    specs.append(spec)
                out.append(spec_index[spec])
            p = rotate(short, p)
    return out


raws = set()
undated = set()  # états lus dans un gabarit sans `DataVersion`
dated = set()
for path in sorted(TEMPLATES.rglob('*.nbt')):
    nbt = nbtlib.load(path)
    palette = nbt.get('palette') or (nbt['palettes'][0] if 'palettes' in nbt else [])
    for entry in palette:
        props = {k: str(v) for k, v in entry.get('Properties', {}).items()}
        raw = f"{entry['Name']}[{','.join(f'{k}={props[k]}' for k in sorted(props))}]"
        raws.add(raw)
        (dated if 'DataVersion' in nbt else undated).add(raw)
    for block in nbt.get('blocks', []):
        final = block.get('nbt', {}).get('final_state')
        if final is not None:
            n, p = parse_state(str(final))
            raws.add(f"{n}[{','.join(f'{k}={p[k]}' for k in sorted(p))}]")
for extra in EXTRA:
    n, p = parse_state(extra)
    raws.add(f"{n}[{','.join(f'{k}={p[k]}' for k in sorted(p))}]")

for raw in sorted(raws):
    table[raw] = variants(raw, raw in undated and raw not in dated)
    if raw in undated and raw in dated:
        # State found in both kinds of templates: the `<state>|undated` key keeps the conversion for templates
        # without `DataVersion` when it differs (`template::BlockTable::index_in`).
        old = variants(raw, True)
        if old != table[raw]:
            table[f'{raw}|undated'] = old

OUT.write_text(json.dumps({'states': specs, 'blocks': table}, separators=(',', ':'), sort_keys=True) + '\n',
               encoding='utf-8')
print(f'{len(table)} états Java, {len(specs)} états Bedrock, {len(missing)} sans correspondance -> {OUT}')
for m in sorted(missing):
    print('  ', m)
