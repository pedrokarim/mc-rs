"""Surface vegetation rules of BDS (grass, flowers, bushes, trees) → `data/worldgen/bedrock/surface_decor.json`.

Usage: python scripts/dev/build_surface_decor.py <BDS>/behavior_packs

Reads the `vanilla*` packs of BDS like `build_underground_pass.py` (same archive reader, same biome filter) and
writes, for each rule of `RULES`, its distribution, the Java biomes of mc-rs it accepts and the tree of features it
places. Data-driven features (`scatter_feature`, `single_block_feature`, `aggregate_feature`, `tree_feature`) come
from the pack. BDS also builds some of them in C++ with the same JSON form (`optional_fallen_birch_tree_feature`,
`optional_beehive_feature`…): those are read from `<BDS>/definitions/features`, which describes them, when the pack
does not have them. The features BDS codes in C++ with their own logic are described in `NATIVE`, from their code
(Linux 1.26.52.3, ELF addresses) and worlds of BDS 1.26.70.3.

Block tags (`query.any_tag('dirt')`) are resolved with the block tag table of Allay, dumped from BDS
(`.reference/Allay/data/resources/unpacked/block_tags.json`).

The Molang expressions are translated into fixed forms; an unknown expression stops the script instead of being
guessed.
"""
import json
import os
import re
import sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import build_underground_pass as bup  # noqa: E402

OUT = os.path.join(bup.DATA, 'worldgen', 'bedrock', 'surface_decor.json')
BLOCK_TAGS = os.path.join(bup.ROOT, '.reference', 'Allay', 'data', 'resources', 'unpacked', 'block_tags.json')

# Ported rules, in the order a chunk runs them: the passes follow each other (`first_pass`, `before_surface_pass`,
# `surface_pass`, then `after_surface_pass`), and within a pass the order measured on a BDS 1.26.70.3 world (plains
# of seed 4817747595384169343, 100 chunks): the bush and the flowers come before the grass, which does not grow on
# their blocks. The order of the bush and the flowers changes no block of that world.
RULES = [
    'minecraft:forest_first_foliage_feature',
    'minecraft:flower_forest_first_foliage_feature',
    'minecraft:plains_first_double_plant_grass_feature',
    'minecraft:savanna_first_double_plant_grass_feature',
    'minecraft:taiga_first_double_plant_fern_feature',
    'minecraft:birch_forest_before_surface_wildflowers_feature_rules',
    'minecraft:bamboo_jungle_before_surface_bamboo_feature_rules',
    'minecraft:birch_forest_surface_trees_feature',
    'minecraft:forest_surface_trees_feature',
    'minecraft:flower_forest_surface_trees_feature',
    'minecraft:plains_surface_trees_feature',
    'minecraft:taiga_surface_trees_feature',
    'minecraft:mega_taiga_first_forest_rock_feature',
    'minecraft:mega_taiga_surface_trees_feature',
    'minecraft:redwood_taiga_mutated_surface_trees_feature',
    'minecraft:ice_surface_trees_feature',
    'minecraft:savanna_surface_trees_feature',
    'minecraft:savanna_mutated_surface_trees_feature',
    'minecraft:grove_pine_tree_feature',
    'minecraft:grove_spruce_tree_feature',
    'minecraft:jungle_surface_trees_feature',
    'minecraft:bamboo_jungle_surface_trees_feature',
    'minecraft:jungle_edge_surface_trees_feature',
    'minecraft:swamp_surface_swamp_foliage_feature',
    'minecraft:overworld_after_surface_bush_feature_rules',
    'minecraft:flower_forest_after_surface_flowers_feature_rules',
    'minecraft:plains_after_surface_flowers_feature_rules',
    'minecraft:plains_after_surface_tall_grass_feature_rules',
    'minecraft:savanna_after_surface_flowers_feature_rules',
    'minecraft:savanna_after_surface_tall_grass_feature_rules',
    'minecraft:minecraft:savanna_mutated_after_surface_tall_grass_feature_rules',
    'minecraft:cold_taiga_after_surface_sweet_berry_bush_feature_rules',
    'minecraft:taiga_after_surface_brown_mushroom_feature_rules',
    'minecraft:taiga_after_surface_red_mushroom_feature_rules',
    'minecraft:taiga_after_surface_sweet_berry_bush_feature_rules',
    'minecraft:taiga_after_surface_tall_grass_feature_rules',
    'minecraft:mega_taiga_after_surface_brown_mushroom_feature_rules',
    'minecraft:mega_taiga_after_surface_dead_bush_feature_rules',
    'minecraft:mega_taiga_after_surface_red_mushroom_feature_rules',
    'minecraft:mega_taiga_after_surface_tall_grass_feature_rules',
    'minecraft:overworld_after_surface_flowers_feature_rules',
    'minecraft:forest_after_surface_tall_grass_feature_rules',
    'minecraft:overworld_after_surface_tall_grass_feature_rules',
    'minecraft:bamboo_jungle_after_surface_tall_grass_feature_rules',
    'minecraft:jungle_after_surface_bamboo_feature',
    'minecraft:jungle_after_surface_flowers_feature_rules',
    'minecraft:jungle_after_surface_tall_grass_feature_rules',
    'minecraft:jungle_after_surface_melon_feature',
    'minecraft:jungle_edge_after_surface_melon_feature',
    'minecraft:jungle_after_surface_vines_feature',
    'minecraft:swamp_after_surface_flowers_feature_rules',
    'minecraft:swamp_after_surface_brown_mushroom_feature_rules',
    'minecraft:swamp_after_surface_red_mushroom_feature_rules',
    'minecraft:swamp_after_surface_dead_bush_feature_rules',
    'minecraft:swamp_after_surface_tall_grass_feature_rules',
    'minecraft:swamp_after_surface_seagrass_feature_rules',
]

# Features BDS codes in C++.
NATIVE = {
    # One block of short grass, with one draw per placement like `SingleBlockFeature` (98% of the plains grass at
    # its BDS block with that draw, 74% without).
    'minecraft:tall_grass_feature': {
        'single_block': {'block': 'minecraft:short_grass', 'may_replace': ['minecraft:air']},
    },
    # The fern of the taiga, written `minecraft:tallgrass` of type `fern` in the pack: the fern block of 1.26.70.
    'minecraft:fern_feature': {
        'single_block': {'block': 'minecraft:fern', 'may_replace': ['minecraft:air']},
    },
    # Lower then upper half of the tall grass: one draw for the lower half, a second one when it is placed (108 tall
    # grasses out of 108 at their BDS block).
    'minecraft:grass_double_plant_feature': {
        'double_plant': {'block': 'minecraft:tall_grass', 'may_replace': ['minecraft:air', 'minecraft:short_grass']},
    },
    # The large fern of the taiga, placed like the tall grass (the pack aggregate of its lower half and of the fixup
    # of its upper half, `fern_double_plant_feature`).
    'minecraft:fern_double_plant_feature': {
        'double_plant': {'block': 'minecraft:large_fern', 'may_replace': ['minecraft:air']},
    },
    # `LegacyFlowerFeature` (`0x51d18f0`), kind 3 (`0xd2d6c50`) and one try: 82 flowers out of 88 at their block
    # and of their species.
    'minecraft:legacy:plains_flower_feature': {
        'legacy_flower': {'kind': 'plains', 'tries': 1},
    },
    # Kind 0 (`0xd2d6c50`), without a draw: the flower of the noise at (x / 48, z / 48). One try, as in the plains.
    'minecraft:legacy:flower_forest_flower_feature': {
        'legacy_flower': {'kind': 'flower_forest', 'tries': 1},
    },
    # Kind 4 (`0xd2d6c50`, case 4): the blue orchid, without a draw. One try.
    'minecraft:legacy:swamp_flower_feature': {'legacy_flower': {'kind': 'swamp', 'tries': 1}},
    # Kind 2 (`0xd2d6c50`, default case): a dandelion when `nextInt(3)` is 0, otherwise a poppy. One try, as in the
    # plains (`+0x28` of the constructor in the feature registry).
    'minecraft:legacy:overworld_flower_feature': {
        'legacy_flower': {'kind': 'overworld', 'tries': 1},
    },
    # `FlowerBedFeature` (`0x51c0110`): growth then direction, `nextInt(4)` each, then the block where the origin
    # is air and the flower survives (500 wildflowers of a BDS birch forest out of 500 at their block and state).
    'minecraft:wildflowers_feature': {'flower_bed': {'block': 'minecraft:wildflowers'}},
    # `LegacyTreeFeature` (`0x51d7b00`), case 1 (`0x51d3ea0`): ten trees, the selector (`0x51ea650`) always gives
    # its first feature.
    'minecraft:legacy:birch_forest_tree_feature': {
        'legacy_trees': {'count': 10.0, 'selector': 'first', 'trees': ['minecraft:select_birch_tree_feature']},
    },
    # Case 6 with the leaf litter (on in 1.26.70.3): ten trees; the selector (`0x51eabe0`) gives the birch when
    # `nextInt(5)` is 0, otherwise the fancy oak when `nextInt(10)` is 0, otherwise the oak.
    'minecraft:legacy:forest_tree_feature': {
        'legacy_trees': {'count': 10.0, 'selector': 'forest', 'trees': [
            'minecraft:select_birch_tree_with_leaf_litter_feature',
            'minecraft:fancy_oak_tree_with_leaf_litter_and_optional_beehive',
            'minecraft:select_oak_tree_with_leaf_litter_feature',
        ]},
    },
    # `LegacyForestFoliageFeature` (`0x51d1e10`), type 1 (forest): `nextInt(5) - 3` rounds of a plant drawn by
    # `nextInt(3)` (BDS forest: 0 lilac, 1 rose bush, 2 peony), then five points where `DoublePlantFeature` (`0x49a1160`)
    # makes 64 tries.
    'minecraft:legacy:forest_foliage_feature': {
        'forest_foliage': {'offset': -3, 'points': 5, 'tries': 64,
                           'plants': ['minecraft:lilac', 'minecraft:rose_bush', 'minecraft:peony']},
    },
    # Case 4 (flower forest), without the leaf litter: six trees; its selector (`0x51ea9a0`) draws like the forest one.
    'minecraft:legacy:flower_forest_tree_feature': {
        'legacy_trees': {'count': 6.0, 'selector': 'forest', 'trees': [
            'minecraft:select_birch_tree_feature',
            'minecraft:fancy_oak_tree_with_optional_beehive_feature',
            'minecraft:oak_tree_with_optional_beehive_feature',
        ]},
    },
    # Type 0 (flower forest): `nextInt(5) - 1` rounds, the same plants.
    'minecraft:legacy:flower_forest_foliage_feature': {
        'forest_foliage': {'offset': -1, 'points': 5, 'tries': 64,
                           'plants': ['minecraft:lilac', 'minecraft:rose_bush', 'minecraft:peony']},
    },
    # Case 11 (plains): a twentieth of a tree; the selector (`0x51eb170`) gives the fancy oak when `nextInt(3)` is 0,
    # otherwise the oak (the third tree of the list is never drawn).
    'minecraft:legacy:plains_tree_feature': {
        'legacy_trees': {'count': 0.05, 'selector': 'one_in_three', 'trees': [
            'minecraft:fancy_oak_tree_with_optional_beehive_feature',
            'minecraft:select_oak_tree_feature',
            'minecraft:oak_tree_with_beehive_feature',
        ]},
    },
    # Case 14 (taiga, snowy taiga): ten trees; the selector (`0x51eb4d0`) gives the pine when `nextInt(3)` is 0,
    # otherwise the spruce.
    'minecraft:legacy:taiga_tree_feature': {
        'legacy_trees': {'count': 10.0, 'selector': 'one_in_three', 'trees': [
            'minecraft:pine_tree_feature',
            'minecraft:select_spruce_tree_feature',
        ]},
    },
    # Case 15 (old growth pine taiga): ten trees; the selector (`0x51eb5f0`) gives, when `nextInt(3)` is 0, the mega
    # spruce when `nextInt(13)` is 0, otherwise the mega pine; otherwise the pine when `nextInt(3)` is 0, otherwise the
    # spruce.
    'minecraft:legacy:mega_taiga_tree_feature': {
        'legacy_trees': {'count': 10.0, 'selector': 'mega_taiga', 'trees': [
            'minecraft:mega_spruce_tree_feature',
            'minecraft:mega_pine_tree_feature',
            'minecraft:pine_tree_feature',
            'minecraft:select_spruce_tree_feature',
        ]},
    },
    # Case 16 (old growth spruce taiga): ten trees; the selector (`0x51eb750`) gives the mega spruce when `nextInt(3)`
    # is 0, otherwise the pine when `nextInt(3)` is 0, otherwise the spruce.
    'minecraft:legacy:redwood_taiga_mutated_tree_feature': {
        'legacy_trees': {'count': 10.0, 'selector': 'redwood_taiga', 'trees': [
            'minecraft:mega_spruce_tree_feature',
            'minecraft:pine_tree_feature',
            'minecraft:select_spruce_tree_feature',
        ]},
    },
    # Case 0xd (windswept savanna): two trees, with the selector of the savanna (`0x51eb3b0`, the same code as
    # `0x51eb290`).
    'minecraft:legacy:savanna_mutated_tree_feature': {
        'legacy_trees': {'count': 2.0, 'selector': 'four_in_five', 'trees': [
            'minecraft:savanna_tree_feature',
            'minecraft:select_oak_tree_feature',
        ]},
    },
    # Case 12 (savanna): one tree; the selector (`0x51eb290`) gives the acacia when `nextInt(5)` is above 0, otherwise
    # the oak.
    'minecraft:legacy:savanna_tree_feature': {
        'legacy_trees': {'count': 1.0, 'selector': 'four_in_five', 'trees': [
            'minecraft:savanna_tree_feature',
            'minecraft:select_oak_tree_feature',
        ]},
    },
    # Case 8 (jungle): fifty trees; the selector (`0x51eae00`) gives the fancy oak when `nextInt(10)` is 0, otherwise
    # the bush when `nextInt(2)` is 0, otherwise the mega tree when `nextInt(3)` is 0, otherwise the jungle tree.
    'minecraft:legacy:jungle_tree_feature': {
        'legacy_trees': {'count': 50.0, 'selector': 'jungle', 'trees': [
            'minecraft:fancy_oak_tree_feature',
            'minecraft:jungle_bush_feature',
            'minecraft:mega_jungle_tree_feature',
            'minecraft:select_jungle_tree_feature',
        ]},
    },
    # Case 9 (jungle edge): two trees; the selector (`0x51eaf50`) gives the fancy oak when `nextInt(10)` is 0,
    # otherwise the bush when `nextInt(2)` is 0, otherwise the jungle tree.
    'minecraft:legacy:jungle_edge_tree_feature': {
        'legacy_trees': {'count': 2.0, 'selector': 'jungle_edge', 'trees': [
            'minecraft:fancy_oak_tree_with_optional_beehive_feature',
            'minecraft:jungle_bush_feature',
            'minecraft:select_jungle_tree_feature',
        ]},
    },
    # Case 0 (bamboo jungle): thirty trees; the selector (`0x51ea500`) gives the fancy oak when `nextInt(20)` is 0,
    # otherwise the bush when `nextInt(20)` is below 3, otherwise the mega tree when `nextInt(10)` is below 7,
    # otherwise the grass around a tree.
    'minecraft:legacy:bamboo_jungle_tree_feature': {
        'legacy_trees': {'count': 30.0, 'selector': 'bamboo_jungle', 'trees': [
            'minecraft:fancy_oak_tree_feature',
            'minecraft:jungle_bush_feature',
            'minecraft:mega_jungle_tree_feature',
            'minecraft:scatter_tall_grass_around_tree_feature',
        ]},
    },
    # `BambooFeature` (`0x49856c0`). Its ground is four blocks of the code: podzol, grass and dirt, the ones
    # `PodzolAreaFeature` reads too, and a fourth one, sand under 6 of the 2144 stalks of a BDS 1.26.70.3 bamboo jungle.
    'minecraft:bamboo_feature': {'bamboo': {
        'block': 'minecraft:bamboo',
        'ground': ['minecraft:grass_block', 'minecraft:podzol', 'minecraft:dirt', 'minecraft:sand'],
    }},
    # `PodzolAreaFeature` (`0x49c0ea0`).
    'minecraft:podzol_area_feature': {'podzol_area': {
        'block': 'minecraft:podzol',
        'replaces': ['minecraft:grass_block', 'minecraft:dirt'],
    }},
    # `LegacySwampFoliageFeature` (`0x51d39d0`): `int(2 * nextFloat())` trees when `nextInt(10)` is 0, otherwise
    # `max(7, nextInt(10)) - 5`; ten seagrass tries at `nextInt(16)` in x then z, 54 blocks above the origin; then the
    # tree loop of `LegacyTreeFeature` (`0x51d3d30`), whose selector (`0x51ea2f0`) gives the huge mushroom when
    # `nextInt(20)` is 0, otherwise the swamp tree. The grass around each tree the constructor (`0x51d3480`) also
    # sets is not placed on BDS 1.26.70.3: the grass of a swamp is not denser near its trunks (233 columns of 756
    # within three blocks of a trunk, which cover 1946 of the 6563 columns).
    'minecraft:legacy:swamp_foliage_feature': {
        'swamp_foliage': {'seagrass': 'minecraft:seagrass_feature', 'trees': [
            'minecraft:huge_mushroom_feature',
            'minecraft:swamp_tree_feature',
        ]},
    },
    # `SeagrassFeature` (`0x49c2550`) with the one iteration of 1.26.70.3: the first tree of every swamp chunk of
    # BDS comes after 62 draws, six per seagrass try. On the ground under water, `nextFloat()` gives the seagrass at
    # `chance` (`+0x24`, 0.6) or more, otherwise the tall seagrass where two blocks of water stand.
    'minecraft:seagrass_feature': {'seagrass': {'block': 'minecraft:seagrass', 'chance': 0.6}},
    # `SweetBerryBushFeature` (`0x498f7d0`): where the position is air over a grass block, a bush of growth
    # `nextInt(8)` (growths 0 to 6 in a BDS 1.26.70.3 taiga), then the next offset, x, z and y, from the origin. The
    # registry (`0x4e2bb50`) gives it the try count of the two mushroom features, 64 or 1 by a flag of the level:
    # one, like the mushrooms.
    'minecraft:sweet_berry_bush_feature': {'berry_bush': {'block': 'minecraft:sweet_berry_bush', 'tries': 1}},
    # `MelonFeature` (`0x51d8410`), 64 tries.
    'minecraft:melon_feature': {'melon': {'block': 'minecraft:melon_block', 'tries': 64}},
    # `LegacyForestRockFeature` (`0x51d2470`) around `ForestRockFeature` (`0x4987380`), radius 0 (`+0x28` of its
    # constructor in `0x4e2bb50`).
    'minecraft:legacy:forest_rock_feature': {'forest_rock': {'block': 'minecraft:mossy_cobblestone', 'radius': 0}},
    # `VinesFeature` (`0x49eb9f0`): a walk up from y 64 through the column (see `Feature::Vines`).
    'minecraft:vines_feature': {'vines': {'block': 'minecraft:vine'}},
    # `DeadBushFeature` (`0x499c930`), four tries (unrolled in the 1.26.52.3 code).
    'minecraft:dead_bush_feature': {'dead_bush': {'block': 'minecraft:deadbush', 'tries': 4}},
    # `HugeMushroomFeature` (`0xd2e7e20`), ported in `mushrooms.rs`.
    'minecraft:huge_mushroom_feature': {'huge_mushroom': {}},
    # Case 7 (snowy plains and mountains): a tenth of a tree, the spruce of its one-tree list without a draw
    # (`0x51ead10`).
    'minecraft:legacy:ice_tree_feature': {
        'legacy_trees': {'count': 0.1, 'selector': 'first', 'trees': ['minecraft:select_spruce_tree_feature']},
    },
    # `FlowerBedFeature` like the wildflowers (BDS forest: growth 0 to 3, four directions).
    'minecraft:leaf_litter_feature': {'flower_bed': {'block': 'minecraft:leaf_litter'}},
    # `MushroomFeature` (`0x49b9020`), one try.
    'minecraft:brown_mushroom_feature': {'mushroom': {'block': 'minecraft:brown_mushroom'}},
    'minecraft:red_mushroom_feature': {'mushroom': {'block': 'minecraft:red_mushroom'}},
}

HEIGHTMAP = 'query.heightmap(variable.worldx, variable.worldz)'
# The grove reads `query.above_top_solid`, which mc-rs takes as the heightmap: the snow layers of mc-rs come after the
# decoration, so the top block is solid.
# shortcut: on a BDS 1.26.70.3 grove, 35 of the 89 trunks mc-rs grows where BDS has none stand where BDS has a snow
# layer, which may be there before the trees; to revisit when the snow layers of the cold biomes are placed in the
# order of BDS.
ABOVE_TOP_SOLID = 'query.above_top_solid(variable.worldx, variable.worldz)'
MATH_RANDOM = re.compile(r'^Math\.Random\((\d+), (\d+)\)$')
NOISE_ITERATIONS = re.compile(
    r'^\(query\.noise\(\(variable\.originx \+ (-?\d+)\) / ([\d.]+), \(variable\.originz \+ (-?\d+)\) / ([\d.]+)\)'
    r' < (-?[\d.]+)\) \? (\d+) : (\d+)$')
NOISE_COUNT = re.compile(
    r'^math\.ceil\(\(query\.noise\(variable\.originx / ([\d.]+), variable\.originz / ([\d.]+)\) \+ ([\d.]+)\)'
    r' \* ([\d.]+)\)$')


def iterations(value, ident):
    """Iterations of a rule: a constant, or a threshold on `query.noise` at the chunk corner."""
    if isinstance(value, int):
        return {'constant': value}
    # `variable.is_legacy` is 0 in a new world.
    if value in ('variable.is_legacy == 0.0 ? 1 : 0', 'variable.is_legacy ? 0 : 1'):
        return {'constant': 1}
    # shortcut: `Math.Random(low, high)` (grove spruces, 10 to 11) is taken as `low`; with 11, mc-rs grows 8 more trunk
    # columns in a BDS 1.26.70.3 grove, 2 of them at a BDS trunk; to revisit with the draw BDS makes for it.
    m = MATH_RANDOM.match(value)
    if m:
        return {'constant': int(m.group(1))}
    m = NOISE_ITERATIONS.match(value)
    if m and m.group(1) == m.group(3) and m.group(2) == m.group(4):
        return {'noise': {'offset': int(m.group(1)), 'scale': float(m.group(2)), 'threshold': float(m.group(5)),
                          'below': int(m.group(6)), 'otherwise': int(m.group(7))}}
    m = NOISE_COUNT.match(value)
    if m and m.group(1) == m.group(2):
        return {'noise_count': {'scale': float(m.group(1)), 'add': float(m.group(3)), 'factor': float(m.group(4))}}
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


class Molang:
    """Evaluator of the biome expressions of the scatter chances: numbers, `query.has_biome_tag('…')`, `||`, `? :`
    and parentheses."""

    TOKEN = re.compile(r"\s*(query\.has_biome_tag\('([a-z_]+)'\)|\d+(?:\.\d+)?|\|\||[?:()])")

    def __init__(self, text):
        self.tokens = []
        pos = 0
        while pos < len(text.rstrip()):
            m = self.TOKEN.match(text, pos)
            if not m:
                raise ValueError(f'unsupported Molang: {text!r}')
            self.tokens.append(('tag', m.group(2)) if m.group(2) else ('op', m.group(1)))
            pos = m.end()

    def evaluate(self, tags):
        self.tags, self.pos = tags, 0
        value = self.ternary()
        if self.pos != len(self.tokens):
            raise ValueError('trailing Molang tokens')
        return value

    def peek(self):
        return self.tokens[self.pos] if self.pos < len(self.tokens) else (None, None)

    def take(self, op):
        if self.peek() != ('op', op):
            raise ValueError(f'expected {op!r} in Molang')
        self.pos += 1

    def ternary(self):
        cond = self.disjunction()
        if self.peek() == ('op', '?'):
            self.pos += 1
            yes = self.ternary()
            self.take(':')
            no = self.ternary()
            return yes if cond else no
        return cond

    def disjunction(self):
        value = self.atom()
        while self.peek() == ('op', '||'):
            self.pos += 1
            rhs = self.atom()
            value = 1.0 if (value or rhs) else 0.0
        return value

    def atom(self):
        kind, text = self.peek()
        self.pos += 1
        if kind == 'tag':
            return 1.0 if text in self.tags else 0.0
        if text == '(':
            value = self.ternary()
            self.take(')')
            return value
        return float(text)


def feature_chance(value, ident, java_tags):
    """Chance of a scatter feature: `None` (no draw), a ratio, or a percentage per Java biome."""
    if value is None or value in (100, 100.0):
        return None
    if isinstance(value, dict):
        return {'ratio': [value['numerator'], value['denominator']]}
    if isinstance(value, (int, float)):
        return {'percent': {'default': float(value), 'biomes': {}}}
    if isinstance(value, str):
        expr = Molang(value)
        by_biome = {j: expr.evaluate(t) for j, t in java_tags.items()}
        return {'percent': {'default': expr.evaluate(set()),
                            'biomes': {j: v for j, v in sorted(by_biome.items()) if v != expr.evaluate(set())}}}
    raise ValueError(f'{ident}: unsupported scatter_chance: {value!r}')


def coordinate(value, ident):
    """A coordinate of a scatter: a constant is a uniform distribution of a single value, which draws nothing."""
    if isinstance(value, int):
        return ['uniform', value, value]
    if value == HEIGHTMAP:
        return ['heightmap', 0, 0]
    if isinstance(value, dict) and value['distribution'] == 'fixed_grid':
        if set(value) - {'distribution', 'extent', 'step_size', 'grid_offset'}:
            raise ValueError(f'{ident}: unsupported grid: {value!r}')
        return ['fixed_grid', *value['extent'], value.get('step_size', 1), value.get('grid_offset', 0)]
    if isinstance(value, dict) and value['distribution'] == 'gaussian':
        # `gaussian` follows the formula of `triangle` (`ore_features::triangle`, measured on the Nether roots).
        return ['triangle', *value['extent']]
    try:
        return bup.coordinate(value)
    except ValueError:
        raise ValueError(f'{ident}: unsupported coordinate: {value!r}')


def block_ref(value):
    """Name of a block without states (the blocks these rules place have none)."""
    if isinstance(value, str):
        return value
    if value.get('states'):
        raise ValueError(f'unsupported states: {value}')
    return value['name']


UPGRADE_SCHEMAS = os.path.join(bup.ROOT, '.reference', 'PocketMine-MP', 'vendor', 'pocketmine',
                               'bedrock-block-upgrade-schema', 'nbt_upgrade_schema')


def flattened():
    """`flattenedProperties` of the block upgrade schemas: old name to (prefix, property, suffix)."""
    out = {}
    for name in sorted(os.listdir(UPGRADE_SCHEMAS)):
        schema = json.load(open(os.path.join(UPGRADE_SCHEMAS, name), encoding='utf-8'))
        for old, rule in schema.get('flattenedProperties', {}).items():
            out[old] = (rule['prefix'], rule['flattenedProperty'], rule['suffix'])
    return out


FLATTENED = flattened()


def modern_name(value):
    """Name of an old block reference (`minecraft:leaves` with `old_leaf_type`) after the upgrade schemas."""
    if isinstance(value, str):
        return value
    states = dict(value.get('states', {}))
    name = value['name']
    if name in FLATTENED:
        prefix, prop, suffix = FLATTENED[name]
        name = prefix + states.pop(prop) + suffix
    if states:
        raise ValueError(f'unsupported states: {value}')
    return name


TAG = re.compile(r"^query\.any_tag\('([a-z_:]+)'\)$")


def block_list(values, tags):
    """Blocks of a list of references, with the block tags resolved."""
    out = []
    for value in values if isinstance(values, list) else [values]:
        if isinstance(value, dict) and 'tags' in value:
            m = TAG.match(value['tags'])
            if not m:
                raise ValueError(f'unsupported block tag: {value}')
            tag = m.group(1) if ':' in m.group(1) else 'minecraft:' + m.group(1)
            out.extend(sorted(tags[tag]))
        elif isinstance(value, dict) and value.get('states'):
            # The lists match blocks by name: an old name goes through the upgrade schemas, and the states left (the
            # eight moistures of the farmland of the spruce with vines) are dropped.
            try:
                out.append(modern_name(value))
            except ValueError:
                out.append(value['name'])
        else:
            out.append(block_ref(value))
    return list(dict.fromkeys(out))


def int_range(value, ident):
    if isinstance(value, int):
        return [value, value]
    if isinstance(value, dict):
        return [value['range_min'], value['range_max']]
    raise ValueError(f'{ident}: unsupported range: {value!r}')


def decoration(value, ident):
    """`trunk_decoration` of a trunk: the block put beside each log, and its percentage chance per side."""
    if value is None:
        return None
    if set(value) - {'decoration_block', 'decoration_chance', 'num_steps', 'step_direction'}:
        raise ValueError(f'{ident}: unsupported trunk decoration {value}')
    if value.get('step_direction', 'down') != 'down':
        raise ValueError(f'{ident}: unsupported step direction {value}')
    chance = value['decoration_chance']
    return {'block': block_ref(value['decoration_block']),
            'chance': {'ratio': [chance['numerator'], chance['denominator']]} if isinstance(chance, dict)
            else {'percent': float(chance)},
            'steps': int_range(value.get('num_steps', 1), ident)}


def tree(ident, body, tags, pack, out, java_tags):
    """A `tree_feature` with a simple, fallen, acacia or fancy trunk and a simple, pine, spruce, acacia or fancy
    canopy."""
    allowed = {'description', 'trunk', 'fallen_trunk', 'acacia_trunk', 'mega_trunk', 'fancy_trunk', 'canopy',
               'pine_canopy', 'spruce_canopy', 'acacia_canopy', 'mega_canopy', 'mega_pine_canopy', 'fancy_canopy',
               'may_grow_on', 'base_block', 'base_cluster', 'may_grow_through', 'may_replace'}
    if set(body) - allowed:
        raise ValueError(f'{ident}: unsupported tree fields {set(body) - allowed}')
    result = {
        'may_grow_on': block_list(body.get('may_grow_on', []), tags),
        'may_replace': block_list(body.get('may_replace', []), tags),
        'base_block': block_list(body.get('base_block', []), tags),
        'may_grow_through': block_list(body.get('may_grow_through', []), tags),
        'base_cluster': None,
    }
    if 'base_cluster' in body:
        cluster = body['base_cluster']
        if set(cluster) - {'may_replace', 'num_clusters', 'cluster_radius'}:
            raise ValueError(f'{ident}: unsupported base cluster {cluster}')
        result['base_cluster'] = {'may_replace': block_list(cluster['may_replace'], tags),
                                  'count': cluster['num_clusters'], 'radius': cluster['cluster_radius']}
    if 'fancy_trunk' in body:
        trunk, canopy = body['fancy_trunk'], body['fancy_canopy']
        if set(trunk) - {'trunk_height', 'trunk_width', 'trunk_block', 'branches', 'width_scale',
                         'foliage_altitude_factor'} or set(canopy) - {'height', 'radius', 'leaf_block'}:
            raise ValueError(f'{ident}: unsupported fancy tree fields')
        height, branches = trunk['trunk_height'], trunk['branches']
        result['trunk'] = {'fancy': {
            'base': height['base'], 'variance': height['variance'], 'scale': height['scale'],
            'width': trunk['trunk_width'], 'block': block_ref(trunk['trunk_block']),
            'slope': branches['slope'], 'density': branches['density'],
            'min_altitude': branches['min_altitude_factor'], 'width_scale': trunk['width_scale'],
            'foliage_altitude': trunk['foliage_altitude_factor'],
        }}
        result['canopy'] = {'fancy': {'height': canopy['height'], 'radius': canopy['radius'],
                                      'leaf': block_ref(canopy['leaf_block'])}}
    elif 'mega_trunk' in body:
        trunk = body['mega_trunk']
        height, branches = trunk['trunk_height'], trunk.get('branches')
        if (set(trunk) - {'trunk_width', 'trunk_height', 'trunk_block', 'trunk_decoration', 'branches'}
                or set(height) - {'base', 'intervals'}
                or branches is not None and (
                    set(branches) - {'branch_length', 'branch_slope', 'branch_interval', 'branch_altitude_factor',
                                     'branch_canopy'}
                    or set(branches['branch_canopy']) != {'mega_canopy'})):
            raise ValueError(f'{ident}: unsupported mega trunk {trunk}')
        def mega_canopy(c):
            if set(c) - {'canopy_height', 'base_radius', 'core_width', 'simplify_canopy', 'leaf_block'}:
                raise ValueError(f'{ident}: unsupported mega canopy {c}')
            return {'height': int_range(c['canopy_height'], ident), 'base_radius': c['base_radius'],
                    'core_width': c.get('core_width'), 'simplify': bool(c.get('simplify_canopy', False)),
                    'leaf': block_ref(c['leaf_block'])}
        if branches is not None:
            altitude = branches['branch_altitude_factor']
            branches = {
                'length': branches['branch_length'], 'slope': float(branches['branch_slope']),
                'interval': int_range(branches['branch_interval'], ident),
                'altitude': [float(altitude['min']), float(altitude['max'])],
                'canopy': mega_canopy(branches['branch_canopy']['mega_canopy']),
            }
        result['trunk'] = {'mega': {
            'width': trunk['trunk_width'], 'base': height['base'], 'intervals': height['intervals'],
            'block': block_ref(trunk['trunk_block']),
            'decoration': decoration(trunk.get('trunk_decoration'), ident),
            'branches': branches,
        }}
        if 'mega_pine_canopy' in body:
            canopy = body['mega_pine_canopy']
            if set(canopy) - {'canopy_height', 'base_radius', 'radius_step_modifier', 'core_width', 'leaf_block'}:
                raise ValueError(f'{ident}: unsupported mega pine canopy {canopy}')
            result['canopy'] = {'mega_pine': {
                'height': int_range(canopy['canopy_height'], ident), 'base_radius': canopy['base_radius'],
                'step': float(canopy['radius_step_modifier']), 'core_width': canopy.get('core_width'),
                'leaf': block_ref(canopy['leaf_block']),
            }}
        else:
            result['canopy'] = {'mega': mega_canopy(body['mega_canopy'])}
    elif 'acacia_trunk' in body:
        trunk, canopy = body['acacia_trunk'], body['acacia_canopy']
        lean, branches = trunk['trunk_lean'], trunk['branches']
        height = trunk['trunk_height']
        # The lean length, the height under which no log holds the canopy and the decoration keep their defaults, as
        # for every acacia of the pack; the branch chance is a percentage.
        if (set(trunk) - {'trunk_width', 'trunk_height', 'trunk_block', 'trunk_lean', 'branches'}
                or trunk['trunk_width'] != 1 or set(height) - {'base', 'intervals'}
                or set(lean) - {'allow_diagonal_growth', 'lean_height', 'lean_steps'}
                or not lean['allow_diagonal_growth']
                or set(branches) - {'branch_chance', 'branch_length', 'branch_position', 'branch_canopy'}
                or not isinstance(branches['branch_chance'], (int, float))
                or set(branches['branch_canopy']) != {'acacia_canopy'}):
            raise ValueError(f'{ident}: unsupported acacia trunk {trunk}')
        def acacia_canopy(c):
            if set(c) - {'canopy_size', 'leaf_block', 'simplify_canopy'}:
                raise ValueError(f'{ident}: unsupported acacia canopy {c}')
            return {'size': c['canopy_size'], 'leaf': block_ref(c['leaf_block']),
                    'simplify': bool(c.get('simplify_canopy', False))}
        result['trunk'] = {'acacia': {
            'base': height['base'], 'intervals': height['intervals'], 'block': block_ref(trunk['trunk_block']),
            'lean_height': int_range(lean['lean_height'], ident), 'lean_steps': int_range(lean['lean_steps'], ident),
            'branch_chance': float(branches['branch_chance']),
            'branch_length': int_range(branches['branch_length'], ident),
            'branch_position': int_range(branches['branch_position'], ident),
            'branch_canopy': acacia_canopy(branches['branch_canopy']['acacia_canopy']),
        }}
        result['canopy'] = {'acacia': acacia_canopy(canopy)}
    elif 'trunk' in body:
        trunk = body['trunk']
        # `can_be_submerged` (the swamp tree) lets the trunk start under water: not kept, see `Proxy::grows_on`.
        if set(trunk) - {'trunk_height', 'height_modifier', 'trunk_block', 'trunk_decoration', 'can_be_submerged'}:
            raise ValueError(f'{ident}: unsupported trunk fields {set(trunk)}')
        modifier = trunk.get('height_modifier')
        result['trunk'] = {'simple': {'height': int_range(trunk['trunk_height'], ident),
                                      'modifier': int_range(modifier, ident) if modifier else None,
                                      'block': block_ref(trunk['trunk_block']),
                                      'decoration': decoration(trunk.get('trunk_decoration'), ident)}}
        if 'canopy' in body:
            canopy = body['canopy']
            if set(canopy) - {'canopy_offset', 'variation_chance', 'leaf_block', 'min_width', 'canopy_slope',
                              'canopy_decoration'}:
                raise ValueError(f'{ident}: unsupported canopy fields {set(canopy)}')
            offset = [canopy['canopy_offset']['min'], canopy['canopy_offset']['max']]
            variation = canopy['variation_chance']
            # A single chance holds for every layer.
            if isinstance(variation, dict):
                variation = [variation] * (offset[1] - offset[0] + 1)
            # Without a slope, the layers of the birch of BDS (rise 1, run 2).
            slope = canopy.get('canopy_slope', {'rise': 1, 'run': 2})
            result['canopy'] = {'simple': {
                'offset': offset,
                'variation': [[v['numerator'], v['denominator']] for v in variation],
                'leaf': block_ref(canopy['leaf_block']),
                'min_width': canopy.get('min_width', 1),
                'slope': [slope['rise'], slope['run']],
                'decoration': decoration(canopy.get('canopy_decoration'), ident),
            }}
        elif 'pine_canopy' in body:
            canopy = body['pine_canopy']
            if set(canopy) - {'base_radius', 'canopy_height', 'leaf_block'}:
                raise ValueError(f'{ident}: unsupported pine canopy fields {set(canopy)}')
            result['canopy'] = {'pine': {'height': int_range(canopy['canopy_height'], ident),
                                         'base_radius': canopy['base_radius'],
                                         'leaf': block_ref(canopy['leaf_block'])}}
        else:
            canopy = body['spruce_canopy']
            if set(canopy) - {'lower_offset', 'upper_offset', 'max_radius', 'leaf_block'}:
                raise ValueError(f'{ident}: unsupported spruce canopy fields {set(canopy)}')
            result['canopy'] = {'spruce': {'lower': int_range(canopy['lower_offset'], ident),
                                           'upper': int_range(canopy['upper_offset'], ident),
                                           'radius': int_range(canopy['max_radius'], ident),
                                           'leaf': block_ref(canopy['leaf_block'])}}
    else:
        trunk = body['fallen_trunk']
        if set(trunk) - {'log_length', 'trunk_block', 'log_decoration_feature', 'trunk_decoration'}:
            raise ValueError(f'{ident}: unsupported fallen trunk fields {set(trunk)}')
        log_decoration = trunk.get('log_decoration_feature')
        result['trunk'] = {'fallen': {'length': int_range(trunk['log_length'], ident),
                                      'block': block_ref(trunk['trunk_block']), 'log_decoration': log_decoration,
                                      'decoration': decoration(trunk.get('trunk_decoration'), ident)}}
        if log_decoration:
            feature_tree(log_decoration, pack, out, tags, java_tags)
    return result


def feature_tree(ident, pack, out, tags, java_tags):
    """Adds feature `ident` and the features it places to `out`."""
    if ident in out:
        return
    if ident in NATIVE:
        out[ident] = NATIVE[ident]
        for child in NATIVE[ident].get('legacy_trees', {}).get('trees', []):
            feature_tree(child, pack, out, tags, java_tags)
        swamp = NATIVE[ident].get('swamp_foliage')
        if swamp:
            for child in [swamp['seagrass']] + swamp['trees']:
                feature_tree(child, pack, out, tags, java_tags)
        return
    kind, body = pack[ident]
    if kind == 'minecraft:scatter_feature':
        # Format 1.21.60 nests the distribution, format 1.13.0 keeps it in the feature.
        dist = body.get('distribution', body)
        if body.get('project_input_to_floor'):
            raise ValueError(f'{ident}: unsupported scatter')
        if not isinstance(dist['iterations'], int):
            raise ValueError(f'{ident}: iterations are not constant')
        out[ident] = {'scatter': {
            'iterations': dist['iterations'],
            'chance': feature_chance(dist.get('scatter_chance'), ident, java_tags),
            'order': dist.get('coordinate_eval_order', 'xyz'),
            'x': coordinate(dist['x'], ident),
            'y': coordinate(dist['y'], ident),
            'z': coordinate(dist['z'], ident),
            'feature': body['places_feature'],
        }}
        feature_tree(body['places_feature'], pack, out, tags, java_tags)
    elif kind == 'minecraft:single_block_feature':
        # Without the survival rules, only a block hung by `may_attach_to` (the cocoa).
        if not body.get('enforce_survivability_rules') and not body.get('may_attach_to'):
            raise ValueError(f'{ident}: unsupported single_block')
        replace = body.get('may_replace', [])
        placed = body['places_block']
        states = placed.get('states', {}) if isinstance(placed, dict) else {}
        attach = body.get('may_attach_to')
        refused = body.get('may_not_attach_to', {})
        if set(refused) - {'bottom'}:
            raise ValueError(f'{ident}: unsupported may_not_attach_to {refused}')
        not_on = refused.get('bottom', [])
        if attach:
            if attach.get('auto_rotate') or set(attach) - {'auto_rotate', 'min_sides_must_attach', 'top', 'bottom',
                                                            'north', 'south', 'east', 'west', 'sides', 'diagonal'}:
                raise ValueError(f'{ident}: unsupported may_attach_to {attach}')
            sides = {side: [modern_name(b) for b in (v if isinstance(v, list) else [v])]
                     for side, v in attach.items() if side in ('top', 'bottom', 'north', 'south', 'east', 'west')}
            # `sides` stands for the four horizontal sides.
            if 'sides' in attach:
                for side in ('north', 'south', 'west', 'east'):
                    sides.setdefault(side, [modern_name(b) for b in (attach['sides'] if isinstance(attach['sides'], list)
                                                                      else [attach['sides']])])
            attach = {'min_sides': attach.get('min_sides_must_attach', 1), 'sides': sides}
        out[ident] = {'single_block': {
            'block': placed if isinstance(placed, str) else placed['name'],
            'states': states,
            'may_replace': [block_ref(b) for b in (replace if isinstance(replace, list) else [replace])],
            'not_on': [modern_name(b) for b in (not_on if isinstance(not_on, list) else [not_on])],
            'attach': attach,
        }}
    elif kind == 'minecraft:search_feature':
        volume, axis = body['search_volume'], body['search_axis']
        if axis != '+y' or volume['min'][0] != volume['max'][0] or volume['min'][2] != volume['max'][2]:
            raise ValueError(f'{ident}: unsupported search {volume} {axis}')
        out[ident] = {'search': {'from': volume['min'], 'to': volume['max'],
                                 'required': body.get('required_successes', 1), 'feature': body['places_feature']}}
        feature_tree(body['places_feature'], pack, out, tags, java_tags)
    elif kind == 'minecraft:weighted_random_feature':
        out[ident] = {'weighted': {'features': body['features']}}
        for child, _ in body['features']:
            feature_tree(child, pack, out, tags, java_tags)
    elif kind == 'minecraft:aggregate_feature':
        out[ident] = {'aggregate': {'early_out': body.get('early_out', 'none'), 'features': body['features']}}
        for child in body['features']:
            feature_tree(child, pack, out, tags, java_tags)
    elif kind == 'minecraft:sequence_feature':
        out[ident] = {'sequence': {'features': body['features']}}
        for child in body['features']:
            feature_tree(child, pack, out, tags, java_tags)
    elif kind == 'minecraft:tree_feature':
        out[ident] = {'tree': tree(ident, body, tags, pack, out, java_tags)}
    else:
        raise ValueError(f'{ident}: unsupported feature {kind}')


def definitions(packs):
    """Features of `<BDS>/definitions/features`, which describe the ones BDS builds in C++ (comments removed)."""
    folder = os.path.join(os.path.dirname(os.path.abspath(packs)), 'definitions', 'features')
    out = {}
    for name in sorted(os.listdir(folder)):
        text = open(os.path.join(folder, name), encoding='utf-8').read()
        obj = json.loads(re.sub(r'//[^\n]*', '', text))
        for kind, body in obj.items():
            if kind.startswith('minecraft:') and isinstance(body, dict) and 'description' in body:
                out[body['description']['identifier']] = (kind, body)
    return out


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
    block_tags = json.load(open(BLOCK_TAGS))

    pack = definitions(packs)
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
        if dist.get('y') not in (HEIGHTMAP, ABOVE_TOP_SOLID):
            raise ValueError(f'{ident}: unsupported position')
        # The height reads the heightmap without a draw: only x and z have an order.
        order = dist.get('coordinate_eval_order', 'xyz').replace('y', '')
        feature = rule['description']['places_feature']
        feature_tree(feature, pack, features, block_tags, java_tags)
        filt = rule['conditions'].get('minecraft:biome_filter', [])
        out_rules.append({
            'id': ident,
            'pass': rule['conditions']['placement_pass'],
            'iterations': iterations(dist['iterations'], ident),
            'scatter_chance': scatter_chance(dist.get('scatter_chance'), ident),
            'x': coordinate(dist['x'], ident),
            'z': coordinate(dist['z'], ident),
            'z_first': order == 'zx',
            'feature': feature,
            'biomes': sorted(j for j, t in java_tags.items() if bup.biome_filter_accepts(filt, t)),
        })
    os.makedirs(os.path.dirname(OUT), exist_ok=True)
    with open(OUT, 'w', newline='\n') as f:
        json.dump({'rules': out_rules, 'features': dict(sorted(features.items()))}, f, indent=1)
        f.write('\n')
    print(f'{len(out_rules)} rules and {len(features)} features written to {os.path.relpath(OUT, bup.ROOT)}')


if __name__ == '__main__':
    main(sys.argv[1])
