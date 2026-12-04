"""Règles de la passe souterraine de BDS (`underground_pass`) → `data/worldgen/bedrock/underground_pass.json`.

Usage : python scripts/dev/build_underground_pass.py <BDS>/behavior_packs

Lit les packs `vanilla*` de BDS (archives `__brarchive`, la version de pack la plus récente gagne, les packs
expérimentaux et éducation sont ignorés) : règles de placement (`feature_rules`), filons (`features`) et
étiquettes des biomes (`biomes`). Pour chaque règle active de la passe, écrit sa distribution, son filon et
la liste des biomes Java de mc-rs qu'elle accepte (filtre de biome évalué sur les étiquettes de BDS, via
`biome_parameters/java_to_bedrock.json` et `data/biomes.json`).

L'ordre des règles compte : un bloc déjà remplacé par une règle n'est plus de la pierre pour les suivantes.
Le chargeur de BDS range les règles d'une passe dans un `unordered_map<HashedString, FeatureRule>` (libc++,
clé = FNV-1 64 de l'identifiant, `0xd400ec0`), parcouru pour remplir la liste de chaque biome (`0xd403eb0`) ;
rejouer ces insertions dans l'ordre des archives ne redonne pas l'ordre observé. `ORDER` est donc relevé
sur des mondes de BDS : pour chaque paire de règles, la règle dont le bloc reste là où leurs premiers filons
d'un même chunk se recouvrent est passée avant (parmi plus de 48 000 blocs, 94 % sont expliqués par cet
ordre ; le reste vient des chunks voisins et des chunks à plusieurs biomes).
"""
import glob
import json
import os
import re
import struct
import sys

ROOT = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
DATA = os.path.join(ROOT, 'crates', 'mc-rs-server', 'data')
OUT = os.path.join(DATA, 'worldgen', 'bedrock', 'underground_pass.json')
PASS = 'underground_pass'

# Ordre des règles relevé sur BDS 1.26.66.1 (graine 4817747595384169343). Les règles des hauteurs
# (`*_upper`, émeraude, charbon des montagnes) se recouvrent rarement dans les zones relevées : leur place
# est la moins sûre.
ORDER = [
    'minecraft:overworld_underground_gold_ore_feature',
    'minecraft:overworld_underground_diamond_ore_feature_square',
    'minecraft:overworld_underground_iron_ore_small_feature',
    'minecraft:overworld_underground_andesite_lower_feature',
    'minecraft:overworld_underground_gravel_ore_feature',
    'minecraft:overworld_underground_diamond_ore_feature',
    'minecraft:overworld_underground_copper_ore_feature',
    'minecraft:overworld_underground_diamond_ore_buried_feature',
    'minecraft:mountains_underground_coal_ore_feature',
    'minecraft:overworld_underground_andesite_upper_feature',
    'minecraft:overworld_underground_iron_ore_upper_feature',
    'minecraft:overworld_underground_diorite_upper_feature',
    'minecraft:overworld_underground_iron_ore_middle_feature',
    'minecraft:overworld_underground_coal_ore_upper_feature',
    'minecraft:overworld_underground_coal_ore_lower_feature',
    'minecraft:overworld_underground_granite_upper_feature',
    'minecraft:overworld_underground_diorite_lower_feature',
    'minecraft:overworld_underground_granite_lower_feature',
    'minecraft:overworld_underground_emerald_ore_feature',
    'minecraft:overworld_underground_lapis_ore_feature',
    'minecraft:overworld_underground_redstone_ore_feature',
    'minecraft:lush_caves_underground_clay_ore_feature',
    'minecraft:dripstone_caves_underground_copper_ore_feature',
    'minecraft:mesa_underground_gold_ore_feature',
    'minecraft:overworld_underground_lapis_ore_buried_feature',
    'minecraft:overworld_underground_diamond_ore_large_feature',
    'minecraft:overworld_underground_redstone_ore_lower_feature',
    'minecraft:overworld_underground_gold_ore_lower_feature',
    'minecraft:overworld_underground_tuff_feature',
]


def pack_version(path):
    m = re.search(r'vanilla_([\d.]+)', path.replace('\\', '/'))
    return tuple(int(x) for x in m.group(1).split('.')) if m else (0,)


def archive_entries(path):
    """Fichiers d'une archive `.brarchive`, dans l'ordre de son répertoire : [(nom, objet JSON)]."""
    data = open(path, 'rb').read()
    count = struct.unpack_from('<I', data, 8)[0]
    base = 16 + count * 0x100
    out = []
    for i in range(count):
        entry = 16 + i * 0x100
        name = data[entry + 1:entry + 1 + data[entry]].decode()
        offset, size = struct.unpack_from('<II', data, entry + 0xf8)
        out.append((name, json.loads(data[base + offset:base + offset + size])))
    return out


def vanilla_archives(packs, kind):
    paths = glob.glob(os.path.join(packs, 'vanilla*', '__brarchive', f'{kind}.brarchive'))
    return sorted(paths, key=pack_version)


def biome_filter_accepts(node, tags):
    if isinstance(node, list):
        return all(biome_filter_accepts(n, tags) for n in node)
    if 'all_of' in node:
        return biome_filter_accepts(node['all_of'], tags)
    if 'any_of' in node:
        sub = node['any_of']
        return any(biome_filter_accepts(n, tags) for n in (sub if isinstance(sub, list) else [sub]))
    if node.get('test') != 'has_biome_tag':
        raise ValueError(f'filtre de biome non géré : {node}')
    has = node['value'] in tags
    op = node.get('operator', '==')
    if op in ('==', 'equals'):
        return has
    if op in ('!=', 'not'):
        return not has
    raise ValueError(f'opérateur non géré : {op}')


def places_block(value):
    """Nom du bloc posé ; `stone` + `stone_type` est remonté en bloc distinct comme le fait BDS."""
    if isinstance(value, str):
        return value
    states = value.get('states', {})
    if value['name'] == 'minecraft:stone' and 'stone_type' in states:
        return 'minecraft:' + states['stone_type']
    if states:
        raise ValueError(f'états non gérés : {value}')
    return value['name']


def block_name(value):
    if isinstance(value, str):
        return value
    if value.get('states'):
        raise ValueError(f'états non gérés : {value}')
    return value['name']


def coordinate(axis):
    if not isinstance(axis, dict) or not all(isinstance(v, int) for v in axis['extent']):
        raise ValueError(f'coordonnée non gérée : {axis}')
    return [axis['distribution'], axis['extent'][0], axis['extent'][1]]


def main(packs):
    # Étiquettes des biomes de BDS, puis biomes Java de mc-rs → étiquettes.
    tags = {}
    for path in vanilla_archives(packs, 'biomes'):
        for _, obj in archive_entries(path):
            biome = obj.get('minecraft:biome')
            if biome:
                comp = biome.get('components', {})
                t = comp.get('minecraft:tags', {}).get('tags')
                if t is None:
                    t = [k.split(':', 1)[-1] for k, v in comp.items() if v == {}]
                tags[biome['description']['identifier']] = set(t)
    bedrock = json.load(open(os.path.join(DATA, 'biomes.json')))
    id_to_name = {v['id']: k for k, v in bedrock.items()}
    java = json.load(open(os.path.join(DATA, 'worldgen', 'biome_parameters', 'java_to_bedrock.json')))
    java_tags = {j: tags[id_to_name[i]] for j, i in java.items()}

    features = {}
    for path in vanilla_archives(packs, 'features'):
        for _, obj in archive_entries(path):
            ore = obj.get('minecraft:ore_feature')
            if ore:
                features[ore['description']['identifier']] = ore

    # Règles : la version la plus récente gagne.
    rules = {}
    for path in vanilla_archives(packs, 'feature_rules'):
        for _, obj in archive_entries(path):
            rule = obj['minecraft:feature_rules']
            if rule['conditions'].get('placement_pass') == PASS:
                rules[rule['description']['identifier']] = rule
    active = {i for i, r in rules.items()
              if r['distribution'].get('iterations') and r['description']['places_feature'] in features}
    if active != set(ORDER):
        raise SystemExit(f'règles actives différentes de ORDER : {sorted(active ^ set(ORDER))}')

    out = []
    for ident in ORDER:
        rule = rules[ident]
        dist = rule['distribution']
        feature = features[rule['description']['places_feature']]
        if not isinstance(dist['iterations'], int):
            raise ValueError(f'{ident} : nombre d\'itérations non constant')
        chance = dist.get('scatter_chance')
        if chance is not None and not isinstance(chance, dict):
            raise ValueError(f'{ident} : scatter_chance non géré')
        filt = rule['conditions'].get('minecraft:biome_filter', [])
        out.append({
            'id': ident,
            'iterations': dist['iterations'],
            'scatter_chance': [chance['numerator'], chance['denominator']] if chance else None,
            'coordinate_eval_order': dist.get('coordinate_eval_order', 'xyz'),
            'x': coordinate(dist['x']),
            'y': coordinate(dist['y']),
            'z': coordinate(dist['z']),
            'count': feature['count'],
            'discard_chance_on_air_exposure': feature.get('discard_chance_on_air_exposure', 0.0),
            'replace_rules': [
                {
                    'places_block': places_block(r['places_block']),
                    'may_replace': [block_name(b) for b in
                                    (r['may_replace'] if isinstance(r['may_replace'], list) else [r['may_replace']])],
                }
                for r in feature['replace_rules']
            ],
            'biomes': sorted(j for j, t in java_tags.items() if biome_filter_accepts(filt, t)),
        })
    os.makedirs(os.path.dirname(OUT), exist_ok=True)
    with open(OUT, 'w', newline='\n') as f:
        json.dump({'rules': out}, f, indent=1)
        f.write('\n')
    print(f'{len(out)} règles écrites dans {os.path.relpath(OUT, ROOT)}')


if __name__ == '__main__':
    main(sys.argv[1])
