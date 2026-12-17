"""Surface vegetation rules of BDS (grass, flowers, bushes) → `data/worldgen/bedrock/surface_decor.json`.

Usage: python scripts/dev/build_surface_decor.py <BDS>/behavior_packs

Reads the `vanilla*` packs of BDS like `build_underground_pass.py` (same archive reader, same biome filter) and
writes, for each rule of `RULES`, its distribution, the Java biomes of mc-rs it accepts and the tree of features it
places. Data-driven features (`scatter_feature`, `single_block_feature`) come from the pack; the features BDS codes
in C++ are described in `NATIVE`, from their code (Linux 1.26.52.3, ELF addresses) and worlds of BDS 1.26.70.3.

The Molang expressions of the rules are translated into fixed forms; an unknown expression stops the script instead
of being guessed.
"""
import json
import os
import re
import sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import build_underground_pass as bup  # noqa: E402

OUT = os.path.join(bup.DATA, 'worldgen', 'bedrock', 'surface_decor.json')

# Ported rules, in the order a chunk runs them: the passes follow each other (`first_pass`, then
# `after_surface_pass`), and within a pass the order measured on a BDS 1.26.70.3 world (plains of seed
# 4817747595384169343, 100 chunks): the bush and the flowers come before the grass, which does not grow on their
# blocks. The order of the bush and the flowers changes no block of that world.
RULES = [
    'minecraft:plains_first_double_plant_grass_feature',
    'minecraft:overworld_after_surface_bush_feature_rules',
    'minecraft:plains_after_surface_flowers_feature_rules',
    'minecraft:plains_after_surface_tall_grass_feature_rules',
]

# Features BDS codes in C++.
NATIVE = {
    # One block of short grass, with one draw per placement like `SingleBlockFeature` (98% of the plains grass at
    # its BDS block with that draw, 74% without).
    'minecraft:tall_grass_feature': {
        'single_block': {'block': 'minecraft:short_grass', 'may_replace': ['minecraft:air']},
    },
    # Lower then upper half of the tall grass: one draw for the lower half, a second one when it is placed (108 tall
    # grasses out of 108 at their BDS block).
    'minecraft:grass_double_plant_feature': {
        'double_plant': {'block': 'minecraft:tall_grass', 'may_replace': ['minecraft:air', 'minecraft:short_grass']},
    },
    # `LegacyFlowerFeature` (`0x51d18f0`), kind 3 (`0xd2d6c50`) and one try: 82 flowers out of 88 at their block
    # and of their species.
    'minecraft:legacy:plains_flower_feature': {
        'legacy_flower': {'kind': 'plains', 'tries': 1},
    },
}

HEIGHTMAP = 'query.heightmap(variable.worldx, variable.worldz)'
NOISE_ITERATIONS = re.compile(
    r'^\(query\.noise\(\(variable\.originx \+ (-?\d+)\) / ([\d.]+), \(variable\.originz \+ (-?\d+)\) / ([\d.]+)\)'
    r' < (-?[\d.]+)\) \? (\d+) : (\d+)$')


def iterations(value, ident):
    """Iterations of a rule: a constant, or a threshold on `query.noise` at the chunk corner."""
    if isinstance(value, int):
        return {'constant': value}
    # `variable.is_legacy` is 0 in a new world.
    if value == 'variable.is_legacy == 0.0 ? 1 : 0':
        return {'constant': 1}
    m = NOISE_ITERATIONS.match(value)
    if m and m.group(1) == m.group(3) and m.group(2) == m.group(4):
        return {'noise': {'offset': int(m.group(1)), 'scale': float(m.group(2)), 'threshold': float(m.group(5)),
                          'below': int(m.group(6)), 'otherwise': int(m.group(7))}}
    raise ValueError(f'{ident}: unsupported iterations: {value!r}')


def scatter_chance(value, ident):
    """Chance of a rule, `[numerator, denominator]`, or `None` when BDS draws nothing."""
    if value is None:
        return None
    if isinstance(value, dict):
        return [value['numerator'], value['denominator']]
    # A float chance of 100 draws nothing (`ScatterParams`, Windows `0x14478ea70`).
    if value in ('variable.is_legacy ? 0.0 : 100.0', 100, 100.0):
        return None
    raise ValueError(f'{ident}: unsupported scatter_chance: {value!r}')


def block_ref(value):
    """Name of a block without states (the blocks these rules place have none)."""
    if isinstance(value, str):
        return value
    if value.get('states'):
        raise ValueError(f'unsupported states: {value}')
    return value['name']


def feature_tree(ident, pack, out):
    """Adds feature `ident` and the features it places to `out`."""
    if ident in out:
        return
    if ident in NATIVE:
        out[ident] = NATIVE[ident]
        return
    kind, body = pack[ident]
    if kind == 'minecraft:scatter_feature':
        # Format 1.21.60 nests the distribution, format 1.13.0 keeps it in the feature.
        dist = body.get('distribution', body)
        if body.get('project_input_to_floor') or 'scatter_chance' in dist:
            raise ValueError(f'{ident}: unsupported scatter')
        if not isinstance(dist['iterations'], int):
            raise ValueError(f'{ident}: iterations are not constant')
        out[ident] = {'scatter': {
            'iterations': dist['iterations'],
            'order': dist.get('coordinate_eval_order', 'xyz'),
            'x': bup.coordinate(dist['x']),
            'y': bup.coordinate(dist['y']),
            'z': bup.coordinate(dist['z']),
            'feature': body['places_feature'],
        }}
        feature_tree(body['places_feature'], pack, out)
    elif kind == 'minecraft:single_block_feature':
        if body.get('may_attach_to') or not body.get('enforce_survivability_rules'):
            raise ValueError(f'{ident}: unsupported single_block')
        replace = body.get('may_replace', [])
        out[ident] = {'single_block': {
            'block': block_ref(body['places_block']),
            'may_replace': [block_ref(b) for b in (replace if isinstance(replace, list) else [replace])],
        }}
    else:
        raise ValueError(f'{ident}: unsupported feature {kind}')


def main(packs):
    tags = {}
    for path in bup.vanilla_archives(packs, 'biomes'):
        for _, obj in bup.archive_entries(path):
            biome = obj.get('minecraft:biome')
            if biome:
                comp = biome.get('components', {})
                t = comp.get('minecraft:tags', {}).get('tags')
                if t is None:
                    t = [k.split(':', 1)[-1] for k, v in comp.items() if v == {}]
                tags[biome['description']['identifier']] = set(t)
    bedrock = json.load(open(os.path.join(bup.DATA, 'biomes.json')))
    id_to_name = {v['id']: k for k, v in bedrock.items()}
    java = json.load(open(os.path.join(bup.DATA, 'worldgen', 'biome_parameters', 'java_to_bedrock.json')))
    java_tags = {j: tags[id_to_name[i]] for j, i in java.items()}

    pack = {}
    for path in bup.vanilla_archives(packs, 'features'):
        for _, obj in bup.archive_entries(path):
            for kind, body in obj.items():
                if kind.startswith('minecraft:') and isinstance(body, dict) and 'description' in body:
                    pack[body['description']['identifier']] = (kind, body)
    rules = {}
    for path in bup.vanilla_archives(packs, 'feature_rules'):
        for _, obj in bup.archive_entries(path):
            rule = obj['minecraft:feature_rules']
            rules[rule['description']['identifier']] = rule

    out_rules, features = [], {}
    for ident in RULES:
        rule = rules[ident]
        dist = rule['distribution']
        if dist.get('y') != HEIGHTMAP or 'coordinate_eval_order' in dist:
            raise ValueError(f'{ident}: unsupported position')
        feature = rule['description']['places_feature']
        feature_tree(feature, pack, features)
        filt = rule['conditions'].get('minecraft:biome_filter', [])
        out_rules.append({
            'id': ident,
            'pass': rule['conditions']['placement_pass'],
            'iterations': iterations(dist['iterations'], ident),
            'scatter_chance': scatter_chance(dist.get('scatter_chance'), ident),
            'x': bup.coordinate(dist['x']),
            'z': bup.coordinate(dist['z']),
            'feature': feature,
            'biomes': sorted(j for j, t in java_tags.items() if bup.biome_filter_accepts(filt, t)),
        })
    os.makedirs(os.path.dirname(OUT), exist_ok=True)
    with open(OUT, 'w', newline='\n') as f:
        json.dump({'rules': out_rules, 'features': features}, f, indent=1)
        f.write('\n')
    print(f'{len(out_rules)} rules and {len(features)} features written to {os.path.relpath(OUT, bup.ROOT)}')


if __name__ == '__main__':
    main(sys.argv[1])
