"""Construit les pools d'une structure puzzle décrite par les données de BDS (`data/structures/pools/<nom>.json`).

Depuis 1.21, BDS lit certaines structures puzzle dans ses packs de comportement, rangées dans des archives
`__brarchive/worldgen/**.brarchive` : `structures/<nom>.json` (réglages de la structure), `template_pools/**`
(pools), `processors/*.json` (listes de processeurs). Une archive est faite d'une magie de 8 octets, d'un nombre
d'entrées (u32), d'une version (u32), d'entrées de 256 octets (longueur u8, nom sur 247 octets, décalage u32,
taille u32), puis des fichiers bout à bout. Le pack de version la plus récente qui fournit un fichier l'emporte.

Le fichier produit suit le format lu par `JigsawData::parse` (`jigsaw.rs`) :
- `pools` : identifiant -> `{fallback, elements: [[clé d'élément, poids], ...]}` ;
- `elements` : clé -> `{location, projection, single, processors}` ou `{empty: true}` ; la clé est le gabarit
  suivi de `#` et de la liste de processeurs (`#raw` sans processeurs) ;
- `processors` : liste -> règles `{input: {block, probability}, location, output}` (`RuleProcessor`) ;
- `capped` : liste -> processeurs `capped` (`{limit, rules}`), appliqués par `jigsaw_structure.rs` ;
- `structure` : réglages de la structure, recopiés tels quels.

Un état de sortie de processeur donné sans ses états est l'état par défaut du bloc chez BDS
(`defaultBlockStateHash` du dump d'Allay, `block_types.json`), qui n'est pas toujours le premier état de la palette
de mc-rs (`suspicious_gravel` : `hanging` vaut 1 chez BDS) ; les états qui diffèrent du premier sont écrits.

Usage : python scripts/dev/build_jigsaw_pools.py <dossier behavior_packs de BDS> <identifiant> <sortie.json>
(variable `MCRS_REFERENCE` pour un dossier des références autre que `.reference/` du dépôt, voir `bds_palette.py`)
Exemple : python scripts/dev/build_jigsaw_pools.py .reference/bds/bedrock-server-1.26.66.1-win/behavior_packs \\
    trail_ruins crates/mc-rs-server/data/structures/pools/trail_ruins.json
"""
import json
import re
import struct
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import bds_palette  # noqa: E402

packs_dir, ident, out = Path(sys.argv[1]), sys.argv[2], Path(sys.argv[3])


def version(pack):
    m = re.fullmatch(r'vanilla_?([\d.]*)', pack.name)
    return tuple(int(x) for x in m.group(1).split('.')) if m and m.group(1) else (0,)


def read_archive(path):
    data = path.read_bytes()
    count, _ = struct.unpack_from('<II', data, 8)
    base = 16 + 256 * count
    for i in range(count):
        entry = 16 + 256 * i
        name = data[entry + 1:entry + 1 + data[entry]].decode()
        offset, size = struct.unpack_from('<II', data, entry + 248)
        yield name, data[base + offset:base + offset + size]


# Fichiers de `worldgen`, chemin relatif -> JSON, le pack le plus récent en dernier.
files = {}
packs = sorted((p for p in packs_dir.iterdir() if p.name.startswith('vanilla')), key=version)
for pack in packs:
    root = pack / '__brarchive' / 'worldgen'
    for archive in sorted(root.rglob('*.brarchive')) if root.is_dir() else []:
        folder = archive.relative_to(root).with_suffix('').as_posix()
        for name, content in read_archive(archive):
            # `metadata/jigsawstructure_metadata_registry.dat` est vide dans tous les packs.
            if name.endswith('.json'):
                files[f'{folder}/{name}'] = json.loads(content)

structure = files[f'structures/{ident}.json']['minecraft:jigsaw']
prefix = 'minecraft:' + structure['start_pool'].split(':')[1].split('/')[0] + '/'

# Bedrock 1.20 a séparé la terre stérile de la terre (`dirt_type`).
FLATTENED = {('minecraft:dirt', 'dirt_type', 'coarse'): 'minecraft:coarse_dirt'}


PALETTE = bds_palette.load_palette()
FIRST = {}
for entry in PALETTE:
    FIRST.setdefault(entry['name'], entry)
BY_HASH = {entry['hash']: entry for entry in PALETTE}
DEFAULTS = json.loads((bds_palette.REFERENCE / 'Allay' / 'data' / 'resources' / 'block_types.json')
                      .read_text(encoding='utf-8'))


def bds_default(name):
    """États de l'état par défaut de BDS qui diffèrent du premier état de la palette de mc-rs."""
    entry = BY_HASH.get(DEFAULTS.get(name, {}).get('defaultBlockStateHash'))
    if entry is None or name not in FIRST:
        return {}
    first = FIRST[name]['states']
    return {k: v[1] for k, v in entry['states'].items() if first.get(k) != v}


def state(spec):
    name = spec['name']
    states = dict(spec.get('states', {}))
    if not states:
        states = bds_default(name)
    for (block, key, value), flat in FLATTENED.items():
        if name == block and states.get(key) == value:
            name = flat
            del states[key]
    if not states:
        return name
    return name + '[' + ','.join(f'{k}={str(v).lower()}' for k, v in sorted(states.items())) + ']'


def predicate(p):
    kind = p['predicate_type']
    if kind == 'minecraft:always_true':
        return None
    if kind == 'minecraft:block_match':
        return {'block': p['block']}
    if kind == 'minecraft:random_block_match':
        return {'block': p['block'], 'probability': p['probability']}
    raise SystemExit(f'prédicat non géré : {kind}')


def rules(proc):
    out = []
    for r in proc['rules']:
        rule = {'output': state(r['output_state'])}
        if (i := predicate(r['input_predicate'])) is not None:
            rule['input'] = i
        if 'location_predicate' in r and (loc := predicate(r['location_predicate'])) is not None:
            rule['location'] = loc
        if 'block_entity_modifier' in r:
            rule['block_entity'] = r['block_entity_modifier']
        out.append(rule)
    return out


processors, capped = {}, {}


def processor_list(name):
    if name in processors:
        return
    plist = files[f'processors/{name.split(":")[1]}.json']['minecraft:processor_list']['processors']
    processors[name], capped[name] = [], []
    for proc in plist:
        kind = proc['processor_type']
        if kind == 'minecraft:rule':
            processors[name] += rules(proc)
        elif kind == 'minecraft:capped':
            capped[name].append({'limit': proc['limit'], 'rules': rules(proc['delegate'])})
        else:
            raise SystemExit(f'processeur non géré : {kind}')


pools, elements = {}, {'minecraft:empty': {'empty': True}}
for path, content in sorted(files.items()):
    if not path.startswith('template_pools/'):
        continue
    pool = content['minecraft:template_pool']
    pid = pool['description']['identifier']
    if not pid.startswith(prefix):
        continue
    entries = []
    for e in pool['elements']:
        el = e['element']
        kind = el['element_type']
        if kind == 'minecraft:empty_pool_element':
            entries.append(['minecraft:empty', e['weight']])
            continue
        if kind == 'minecraft:feature_pool_element':
            elements[el['feature']] = {'feature': el['feature'], 'projection': el.get('projection', 'rigid')}
            entries.append([el['feature'], e['weight']])
            continue
        if kind != 'minecraft:single_pool_element':
            raise SystemExit(f'élément non géré : {kind}')
        proc = el.get('processors')
        key = el['location'] + '#' + (proc.split(':')[1] if proc else 'raw')
        element = {'location': el['location'], 'projection': el.get('projection', 'rigid'), 'single': True}
        if proc:
            processor_list(proc)
            element['processors'] = proc
        elements[key] = element
        entries.append([key, e['weight']])
    pools[pid] = {'fallback': pool.get('fallback', 'minecraft:empty'), 'elements': entries}

data = {
    '_source': f'packs de comportement de BDS ({packs_dir.parent.name}), généré par scripts/dev/build_jigsaw_pools.py',
    'structure': structure,
    'pools': pools,
    'elements': elements,
    'processors': processors,
    'capped': {k: v for k, v in capped.items() if v},
}
out.write_text(json.dumps(data, indent=1, ensure_ascii=False) + '\n', encoding='utf-8', newline='\n')
print(f'{len(pools)} pools, {len(elements)} éléments, {len(processors)} listes de processeurs -> {out}')
