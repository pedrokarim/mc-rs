<?php

/**
 * Relevé de BDS commun aux exports de PMMP (`export_block_break_data.php`, `export_suffocation_data.php`).
 *
 * Source première : le dump de BDS d'Allay (`Allay/data/resources/block_states.json` et `block_types.json`),
 * rangé dans l'ordre d'une palette donnée (`palette_du_dump_bds.nbt`, celle de la version du dump). Chaque état
 * de la palette de mc-rs y est apparié par nom et propriétés, sans celles de IGNORED_PROPERTIES.
 *
 * Un état que le dump d'Allay ne connaît pas (bloc ou propriété plus récents) prend l'entrée de même indice du
 * relevé de BDS de CloudburstData (`CloudburstData/blocks.json`, rangé dans l'ordre de `block_palette.nbt`, donc
 * de notre palette), comme `scripts/dev/bds_palette.py`. Les tags d'un bloc absent de `block_types.json` sont
 * ceux de sa définition data-driven (`blockTags` de `data/data_driven_blocks.nbt`).
 */

declare(strict_types=1);

use pocketmine\data\bedrock\block\BlockStateData;
use pocketmine\nbt\LittleEndianNbtSerializer;
use pocketmine\nbt\tag\CompoundTag;
use pocketmine\nbt\tag\ListTag;
use pocketmine\nbt\tag\StringTag;
use pocketmine\network\mcpe\protocol\serializer\NetworkNbtSerializer;

/**
 * Propriétés d'états de voisinage inconnues de PMMP (1.26.30), qui ne changent ni la dureté ni les drops.
 * Retirées avant la désérialisation par PMMP et l'appariement avec le dump, puis remises à leur valeur par
 * défaut sur les items blocs que PMMP renvoie comme drops.
 */
const IGNORED_PROPERTIES = [
	// 1.26.50 (worldupgrader v1.0.22, `0351_1.26.40_to_1.26.50.27.json`, `addedProperties`) : forme d'escalier,
	// connexions de clôture et de vitre.
	'minecraft:corner' => 'none',
	'minecraft:connection_north' => 0,
	'minecraft:connection_east' => 0,
	'minecraft:connection_south' => 0,
	'minecraft:connection_west' => 0,
	// 1.26.60 (developer_notes r26u5/us_1636001, r26u6/us_1614728), sans schéma d'upgrade : connexions du feu
	// et de la plante de chorus, branches de la poudre de redstone. Valeurs du premier état de chaque bloc.
	'minecraft:connection_up' => 0,
	'minecraft:connection_down' => 0,
	'redstone_north' => 'none',
	'redstone_east' => 'none',
	'redstone_south' => 'none',
	'redstone_west' => 'none',
	// 1.26.70, sans schéma d'upgrade : répéteur verrouillé par un voisin, échafaudage sans appui dessous.
	'locked' => 0,
	'bottom' => 0,
];

/** Clé d'appariement avec le dump de BDS : nom et propriétés triées, sans celles de IGNORED_PROPERTIES. */
function dumpKey(BlockStateData $data) : string{
	$states = [];
	foreach(array_diff_key($data->getStates(), IGNORED_PROPERTIES) as $k => $tag){
		$states[$k] = $tag->getValue();
	}
	ksort($states);
	return $data->getName() . json_encode($states);
}

/**
 * Relevé de BDS de chaque état de la palette de mc-rs.
 *
 * @param array<int, BlockStateData> $palette palette de mc-rs, par runtime ID
 * @return array{states: list<array<string, mixed>>, index: array<int, ?int>, cloudburst: int}
 *         `states` : entrées au format du dump d'Allay ; `index` : runtime ID → indice dans `states` (null si
 *         absent des deux relevés) ; `cloudburst` : nombre d'états pris dans CloudburstData.
 */
function loadBdsDump(string $reference, array $palette, string $dumpPalettePath) : array{
	$states = json_decode(file_get_contents($reference . '/Allay/data/resources/block_states.json'), true, flags: JSON_THROW_ON_ERROR);
	$indexByKey = [];
	$count = 0;
	foreach((new NetworkNbtSerializer())->readMultiple(file_get_contents($dumpPalettePath)) as $i => $tag){
		$indexByKey[dumpKey(BlockStateData::fromNbt($tag->mustGetCompoundTag()))] ??= $i;
		$count++;
	}
	if(count($states) !== $count){
		fwrite(STDERR, "dump de BDS : " . count($states) . " états, palette du dump : $count\n");
		exit(1);
	}

	$cloudburstPath = $reference . '/CloudburstData/blocks.json';
	$cloudburst = is_file($cloudburstPath) ? json_decode(file_get_contents($cloudburstPath), true, flags: JSON_THROW_ON_ERROR) : [];
	$index = [];
	$fromCloudburst = 0;
	foreach($palette as $runtimeId => $data){
		$found = $indexByKey[dumpKey($data)] ?? null;
		if($found === null && isset($cloudburst[$runtimeId])){
			$entry = $cloudburst[$runtimeId];
			if($entry['name'] !== $data->getName()){
				fwrite(STDERR, "CloudburstData blocks.json désaligné au runtime ID $runtimeId\n");
				exit(1);
			}
			$entry['collisionShape'] = $entry['geometry']['collision']['boxes'];
			$entry['shape'] = $entry['geometry']['outline']['box'];
			unset($entry['geometry']);
			$found = count($states);
			$states[] = $entry;
			$fromCloudburst++;
		}
		$index[$runtimeId] = $found;
	}
	return ['states' => $states, 'index' => $index, 'cloudburst' => $fromCloudburst];
}

/**
 * Tags de BDS par nom de bloc : `block_types.json` d'Allay, complété par les `blockTags` des définitions
 * data-driven envoyées par mc-rs (`data/data_driven_blocks.nbt`) pour les blocs qu'Allay ne connaît pas.
 *
 * @return array<string, list<string>>
 */
function loadBdsTags(string $reference, string $root) : array{
	$tags = [];
	$types = json_decode(file_get_contents($reference . '/Allay/data/resources/block_types.json'), true, flags: JSON_THROW_ON_ERROR);
	foreach($types as $name => $type){
		$tags[$name] = $type['tags'] ?? [];
	}
	$dataDriven = (new LittleEndianNbtSerializer())->read(file_get_contents($root . '/crates/mc-rs-server/data/data_driven_blocks.nbt'));
	foreach($dataDriven->mustGetCompoundTag()->getListTag('blocks') ?? new ListTag() as $block){
		if(!$block instanceof CompoundTag){
			continue;
		}
		$name = $block->getString('name');
		if(isset($tags[$name])){
			continue;
		}
		$list = $block->getCompoundTag('components')?->getListTag('blockTags');
		$tags[$name] = $list === null ? [] : array_map(fn(StringTag $t) => $t->getValue(), $list->getValue());
	}
	return $tags;
}
