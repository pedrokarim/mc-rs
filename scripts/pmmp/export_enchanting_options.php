<?php

/**
 * Options de la table d'enchantement calculées par PocketMine-MP, pour vérifier le portage de mc-rs
 * (`station::enchanting`, test `matches_pmmp_options`).
 *
 * `EnchantingHelper::generateOptions` lit les bibliothèques dans le monde : le script reprend ses quatre lignes
 * de calcul du niveau de base avec un nombre de bibliothèques donné, puis appelle la vraie méthode privée
 * `createOption` de PMMP (même aléatoire `Random`, mêmes enchantements, même tirage pondéré).
 *
 * Usage : .reference/PocketMine-MP/bin/php/php.exe scripts/pmmp/export_enchanting_options.php
 * Sortie (stdout) : une ligne par cas, `objet|bibliothèques|graine|niveau:nom:id.niv,id.niv;...`.
 */

declare(strict_types=1);

$root = dirname(__DIR__, 2);
$reference = getenv('MCRS_REFERENCE') ?: $root . '/.reference';
require $reference . '/PocketMine-MP/vendor/autoload.php';

use pocketmine\data\bedrock\EnchantmentIdMap;
use pocketmine\item\enchantment\EnchantingHelper;
use pocketmine\item\enchantment\EnchantingOption;
use pocketmine\item\Item;
use pocketmine\item\VanillaItems;
use pocketmine\utils\Random;

$createOption = Closure::bind(
	fn(Random $random, Item $item, int $level) : EnchantingOption => EnchantingHelper::createOption($random, $item, $level),
	null,
	EnchantingHelper::class
);

$items = [
	'minecraft:diamond_pickaxe' => VanillaItems::DIAMOND_PICKAXE(),
	'minecraft:iron_pickaxe' => VanillaItems::IRON_PICKAXE(),
	'minecraft:golden_shovel' => VanillaItems::GOLDEN_SHOVEL(),
	'minecraft:bow' => VanillaItems::BOW(),
	'minecraft:iron_helmet' => VanillaItems::IRON_HELMET(),
	'minecraft:diamond_chestplate' => VanillaItems::DIAMOND_CHESTPLATE(),
	'minecraft:golden_leggings' => VanillaItems::GOLDEN_LEGGINGS(),
];
$seeds = [0, 1, 42, -7, 123456789, -2000000000, 2147483647];
$shelves = [0, 1, 7, 15];

foreach($items as $name => $item){
	foreach($shelves as $bookshelfCount){
		foreach($seeds as $seed){
			$random = new Random($seed);
			$base = $random->nextRange(1, 8) + ($bookshelfCount >> 1) + $random->nextRange(0, $bookshelfCount);
			$levels = [
				(int) floor(max($base / 3, 1)),
				(int) floor($base * 2 / 3 + 1),
				max($base, $bookshelfCount * 2),
			];
			$parts = [];
			foreach($levels as $level){
				$option = $createOption($random, $item, $level);
				$enchants = array_map(
					fn($e) => EnchantmentIdMap::getInstance()->toId($e->getType()) . '.' . $e->getLevel(),
					$option->getEnchantments()
				);
				$parts[] = $option->getRequiredXpLevel() . ':' . $option->getDisplayName() . ':' . implode(',', $enchants);
			}
			echo "$name|$bookshelfCount|$seed|" . implode(';', $parts) . "\n";
		}
	}
}
