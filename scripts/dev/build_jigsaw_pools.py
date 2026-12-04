"""Pools de puzzle (jigsaw) des villages et des avant-postes, pour `data/structures/pools/jigsaw.json`.

Source : `template_pool/village/**` et `template_pool/pillager_outpost/*` de vanilla Java (mcmeta, branche
data), avec les listes de processeurs qu'ils citent (`processor_list/*`). BDS 1.26.52.3 code ses pools en dur
mais ses gabarits portent les mêmes noms ; un élément dont le gabarit n'existe pas dans BDS (variantes zombies,
gabarits d'entités, plaques de base des avant-postes) est retiré.

Usage : python scripts/dev/build_jigsaw_pools.py <mcmeta>/data/minecraft/worldgen
"""
import glob
import json
import os
import sys
from pathlib import Path

WORLDGEN = Path(sys.argv[1])
ROOT = Path(__file__).resolve().parents[2]
DATA = ROOT / 'crates/mc-rs-server/data/structures'


def template(location):
    path = location.removeprefix('minecraft:').replace('pillager_outpost/', 'pillageroutpost/')
    return path if (DATA / f'{path}.nbt').exists() else None


pools = {}
processors = set()


def convert(el, name):
    """Élément de pool au format de `jigsaw.json`, ou None si son gabarit manque dans BDS."""
    kind = el['element_type'].removeprefix('minecraft:')
    if kind in ('legacy_single_pool_element', 'single_pool_element'):
        path = template(el['location'])
        if path is None:
            dropped.append(el['location'])
            return None
        proc = el['processors']
        if isinstance(proc, str):
            proc = proc.removeprefix('minecraft:')
            processors.add(proc)
        elif proc.get('processors'):
            raise SystemExit(f'processeurs en ligne non gérés : {name}')
        else:
            proc = None
        return {'type': 'single', 'location': path, 'processors': proc, 'projection': el['projection']}
    if kind == 'feature_pool_element':
        return {'type': 'feature', 'feature': el['feature'].removeprefix('minecraft:'),
                'projection': el['projection']}
    if kind == 'empty_pool_element':
        return {'type': 'empty'}
    if kind == 'list_pool_element':
        parts = [convert(e, name) for e in el['elements']]
        if any(p is None for p in parts):
            return None
        return {'type': 'list', 'elements': parts, 'projection': el['projection']}
    raise SystemExit(f'élément inconnu {kind} dans {name}')


dropped = []
files = sorted(glob.glob(str(WORLDGEN / 'template_pool/village/**/*.json'), recursive=True)
               + glob.glob(str(WORLDGEN / 'template_pool/pillager_outpost/*.json')))
for file in files:
    name = Path(file).relative_to(WORLDGEN / 'template_pool').with_suffix('').as_posix()
    pool = json.loads(Path(file).read_text(encoding='utf-8'))
    elements = []
    for entry in pool['elements']:
        el = convert(entry['element'], name)
        if el is not None:
            el['weight'] = entry['weight']
            elements.append(el)
    pools[name] = {'fallback': pool['fallback'].removeprefix('minecraft:'), 'elements': elements}

lists = {p: json.loads((WORLDGEN / f'processor_list/{p}.json').read_text(encoding='utf-8'))['processors']
         for p in sorted(processors)}
out = DATA / 'pools/jigsaw.json'
os.makedirs(out.parent, exist_ok=True)
out.write_text(json.dumps({'pools': pools, 'processors': lists}, separators=(',', ':'), sort_keys=True) + '\n',
               encoding='utf-8')
print(f'{len(pools)} pools, {len(lists)} listes de processeurs, {len(dropped)} éléments retirés -> {out}')
for d in sorted(set(dropped)):
    print('  ', d)
