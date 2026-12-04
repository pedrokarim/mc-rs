<?php

/**
 * Exporte depuis PocketMine-MP les états de la palette de mc-rs qui étouffent une entité dont les yeux sont
 * dedans (`Entity::isInsideOfSolid` : `isSolid() && !isTransparent()` et une boîte de collision).
 *
 * Chaque état de `canonical_block_states.nbt` (indice = runtime ID) est désérialisé par PMMP lui-même. Pour
 * les blocs inconnus de PMMP (ajoutés après le protocole 1001), le dump de BDS d'Allay décide : solide,
 * collision d'un cube entier et opaque à la lumière (`lightDampening` 15). Sur les blocs que PMMP connaît,
 * ce critère donne le même résultat que PMMP sauf pour la pierre lumineuse (transparente chez PMMP), les
 * boîtes de Shulker, le sable des âmes et la boue (cube entier chez PMMP, forme réduite chez BDS).
 *
 * Usage (PHP fourni avec PMMP) :
 *   .reference/PocketMine-MP/bin/php/php.exe -d memory_limit=2G scripts/pmmp/export_suffocation_data.php
 *
 * Sortie : crates/mc-rs-server/data/block_suffocates.json, intervalles `[premier, dernier]` de runtime IDs.
 * À relancer après tout changement de palette, comme `export_block_break_data.php`.
 */

declare(strict_types=1);

$root = dirname(__DIR__, 2);
$references = $root . '/.reference';
if(!is_dir($references)){
	// Worktree d'agent (`.claude/worktrees/<nom>`) : les références sont dans le dépôt principal.
	$references = dirname($root, 3) . '/.reference';
}
require $references . '/PocketMine-MP/vendor/autoload.php';

use pocketmine\block\Block;
use pocketmine\data\bedrock\block\BlockStateData;
use pocketmine\network\mcpe\protocol\serializer\NetworkNbtSerializer;
use pocketmine\world\format\io\GlobalBlockStateHandlers;

/** Propriétés de 1.26.50 inconnues de PMMP (voir `export_block_break_data.php`). */
const IGNORED_PROPERTIES = [
	'minecraft:corner' => 'none',
	'minecraft:connection_north' => 0,
	'minecraft:connection_east' => 0,
	'minecraft:connection_south' => 0,
	'minecraft:connection_west' => 0,
];

$palettePath = $root . '/crates/mc-rs-server/data/canonical_block_states.nbt';
$outputPath = $root . '/crates/mc-rs-server/data/block_suffocates.json';

/**
 * Le bloc a-t-il une boîte de collision ? `getCollisionBoxes` exige une position dans un monde : on appelle
 * `recalculateCollisionBoxes`, qui ne lit le monde que pour les blocs reliés à leurs voisins (barrières,
 * vitres), tous transparents donc écartés avant.
 */
function hasCollision(Block $block) : bool{
	$boxes = (fn() => $this->recalculateCollisionBoxes())->call($block);
	return count($boxes) > 0;
}

$bdsStates = json_decode(file_get_contents($references . '/Allay/data/resources/block_states.json'), true, flags: JSON_THROW_ON_ERROR);

/** Critère de BDS pour un bloc que PMMP ne connaît pas. */
function bdsSuffocates(array $state) : bool{
	return $state['isSolid'] && $state['collisionShape'] === [[0.0, 0.0, 0.0, 1.0, 1.0, 1.0]] && $state['lightDampening'] === 15;
}

$deserializer = GlobalBlockStateHandlers::getDeserializer();
$suffocates = [];
$unknown = [];
$count = 0;
foreach((new NetworkNbtSerializer())->readMultiple(file_get_contents($palettePath)) as $runtimeId => $tag){
	$count++;
	$data = BlockStateData::fromNbt($tag->mustGetCompoundTag());
	if($bdsStates[$runtimeId]['name'] !== $data->getName()){
		fwrite(STDERR, "dump de BDS désaligné au runtime ID $runtimeId\n");
		exit(1);
	}
	$known = array_diff_key($data->getStates(), IGNORED_PROPERTIES);
	try{
		$block = $deserializer->deserializeBlock(BlockStateData::current($data->getName(), $known));
	}catch(\Throwable){
		$unknown[$data->getName()] = true;
		if(bdsSuffocates($bdsStates[$runtimeId])){
			$suffocates[] = $runtimeId;
		}
		continue;
	}
	if($block->isSolid() && !$block->isTransparent() && hasCollision($block)){
		$suffocates[] = $runtimeId;
	}
}

$ranges = [];
foreach($suffocates as $id){
	$last = count($ranges) - 1;
	if($last >= 0 && $ranges[$last][1] === $id - 1){
		$ranges[$last][1] = $id;
	}else{
		$ranges[] = [$id, $id];
	}
}

file_put_contents($outputPath, json_encode([
	'source' => 'PocketMine-MP ' . \pocketmine\VersionInfo::VERSION()->getFullVersion() . ", blocs inconnus de PMMP : dump de BDS d'Allay",
	'palette_states' => $count,
	'suffocating_ranges' => $ranges,
]) . "\n");
fwrite(STDERR, count($suffocates) . " états étouffants sur $count, " . count($unknown) . " blocs inconnus de PMMP (critère de BDS) :\n");
fwrite(STDERR, implode(', ', array_keys($unknown)) . "\n");
