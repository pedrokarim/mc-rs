<?php

/**
 * Exporte depuis PocketMine-MP les états de la palette de mc-rs qui étouffent une entité dont les yeux sont
 * dedans (`Entity::isInsideOfSolid` : `isSolid() && !isTransparent()` et une boîte de collision).
 *
 * Chaque état de `canonical_block_states.nbt` (indice = runtime ID) est désérialisé par PMMP lui-même. Pour
 * les blocs inconnus de PMMP (ajoutés après le protocole 1001), le relevé de BDS (`bds_dump.php`) décide : solide,
 * collision d'un cube entier et opaque à la lumière (`lightDampening` 15). Sur les blocs que PMMP connaît,
 * ce critère donne le même résultat que PMMP sauf pour la pierre lumineuse (transparente chez PMMP), les
 * boîtes de Shulker, le sable des âmes et la boue (cube entier chez PMMP, forme réduite chez BDS).
 *
 * Usage (PHP fourni avec PMMP) :
 *   .reference/PocketMine-MP/bin/php/php.exe -d memory_limit=2G scripts/pmmp/export_suffocation_data.php \
 *       [palette_du_dump_bds.nbt]
 *
 * `palette_du_dump_bds.nbt` : palette dans l'ordre de laquelle est rangé le dump de BDS d'Allay, quand ce dump
 * date d'une version antérieure à la palette de mc-rs (défaut : la palette de mc-rs). Appariement et second
 * recours (CloudburstData `blocks.json`) : `bds_dump.php`. Le dossier des références se change avec la variable
 * d'environnement `MCRS_REFERENCE`.
 *
 * Sortie : crates/mc-rs-server/data/block_suffocates.json, intervalles `[premier, dernier]` de runtime IDs.
 * À relancer après tout changement de palette, comme `export_block_break_data.php`.
 */

declare(strict_types=1);

$root = dirname(__DIR__, 2);
$references = getenv('MCRS_REFERENCE') ?: $root . '/.reference';
require $references . '/PocketMine-MP/vendor/autoload.php';
require __DIR__ . '/bds_dump.php';

use pocketmine\block\Block;
use pocketmine\data\bedrock\block\BlockStateData;
use pocketmine\network\mcpe\protocol\serializer\NetworkNbtSerializer;
use pocketmine\world\format\io\GlobalBlockStateHandlers;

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

/** Critère de BDS pour un bloc que PMMP ne connaît pas. */
function bdsSuffocates(array $state) : bool{
	return $state['isSolid'] && $state['collisionShape'] === [[0.0, 0.0, 0.0, 1.0, 1.0, 1.0]] && $state['lightDampening'] === 15;
}

$palette = [];
foreach((new NetworkNbtSerializer())->readMultiple(file_get_contents($palettePath)) as $runtimeId => $tag){
	$palette[$runtimeId] = BlockStateData::fromNbt($tag->mustGetCompoundTag());
}
$bdsDump = loadBdsDump($references, $palette, $argv[1] ?? $palettePath);
$bdsStates = $bdsDump['states'];

$deserializer = GlobalBlockStateHandlers::getDeserializer();
$suffocates = [];
$unknown = [];
$absent = [];
$count = 0;
foreach($palette as $runtimeId => $data){
	$count++;
	$known = array_diff_key($data->getStates(), IGNORED_PROPERTIES);
	try{
		$block = $deserializer->deserializeBlock(BlockStateData::current($data->getName(), $known));
	}catch(\Throwable){
		$unknown[$data->getName()] = true;
		$dumpIndex = $bdsDump['index'][$runtimeId];
		if($dumpIndex === null){
			// Bloc absent de PMMP et des deux relevés de BDS (aucun en 1.26.70) : compté non étouffant.
			$absent[$data->getName()] = true;
			continue;
		}
		if(bdsSuffocates($bdsStates[$dumpIndex])){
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
	'source' => 'PocketMine-MP ' . \pocketmine\VersionInfo::VERSION()->getFullVersion() . ", blocs inconnus de PMMP : dump de BDS d'Allay complété par CloudburstData blocks.json",
	'palette_states' => $count,
	'suffocating_ranges' => $ranges,
]) . "\n");
fwrite(STDERR, count($suffocates) . " états étouffants sur $count, " . count($unknown) . " blocs inconnus de PMMP (critère de BDS) :\n");
fwrite(STDERR, implode(', ', array_keys($unknown)) . "\n");
if(count($absent) > 0){
	fwrite(STDERR, "absents du dump de BDS, non étouffants : " . implode(', ', array_keys($absent)) . "\n");
}
