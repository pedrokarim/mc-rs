package main

import (
	"flag"
	"fmt"
	"time"

	"github.com/go-gl/mathgl/mgl32"
	"github.com/sandertv/gophertunnel/minecraft/protocol"
)

// blocks joue un scénario de pose et d'interaction de blocs sur un serveur et écrit chaque UpdateBlock,
// LevelSoundEvent et AddActor reçu, étiqueté par étape, en JSON. Le script scripts/dev/check_block_scenario.py
// traduit les runtime IDs et vérifie les états.
//
// Sur mc-rs (RakNet, hors ligne), le bot doit être opérateur et lance les commandes lui-même. Avec -bds, l'outil
// lance BDS (copie à part : il y crée son monde), se connecte en NetherNet avec le jeton Microsoft, passe les
// commandes par la console (cible @a) et prépare d'abord un terrain plat autour du joueur.
func blocks(args []string) {
	fs := flag.NewFlagSet("blocks", flag.ExitOnError)
	addr := fs.String("addr", "127.0.0.1:19141", "adresse RakNet du serveur")
	name := fs.String("name", "blockbot", "nom du joueur (opérateur du serveur : /give, /setblock, /gamerule)")
	out := fs.String("out", "blocks.jsonl", "fichier JSON produit (une ligne par événement)")
	growth := fs.Duration("growth", 15*time.Second, "attente de la pousse du blé")
	exe := fs.String("bds", "", "chemin de bedrock_server.exe : BDS est lancé, joué en NetherNet et arrêté par l'outil")
	tokenPath := fs.String("token", defaultTokenPath(), "jeton Microsoft enregistré (hors du dépôt), avec -bds")
	fs.Parse(args)

	s := openBlockSession(*addr, *name, *out, *exe, *tokenPath)
	defer s.close()
	server, target, command, click, setStep := s.server, s.target, s.command, s.click, s.setStep
	x0, z0, feet, ground := s.origin()
	top := mgl32.Vec3{0.5, 1, 0.5}
	const empty = 8

	setStep("setup")
	if server != nil {
		// Terrain plat autour du joueur : air au-dessus, herbe au niveau du sol, terre en dessous.
		command("/gamerule doMobSpawning false")
		command(fmt.Sprintf("/fill %d %d %d %d %d %d air", x0-8, feet, z0-9, x0+12, feet+8, z0+9))
		command(fmt.Sprintf("/fill %d %d %d %d %d %d grass_block", x0-8, ground, z0-9, x0+12, ground, z0+9))
		command(fmt.Sprintf("/fill %d %d %d %d %d %d dirt", x0-8, ground-4, z0-9, x0+12, ground-1, z0+9))
		time.Sleep(time.Second)
	}
	command("/time set day")
	command("/gamerule randomTickSpeed 1")
	command("/clear " + target)
	command(fmt.Sprintf("/give %s wooden_door 2", target))
	command(fmt.Sprintf("/give %s wheat_seeds 4", target))
	command(fmt.Sprintf("/give %s stone_button 1", target))
	command(fmt.Sprintf("/give %s flint_and_steel 1", target))
	command(fmt.Sprintf("/give %s lever 1", target))
	time.Sleep(time.Second)

	// Porte posée en regardant vers l'est (le joueur est trois blocs à l'ouest), puis ouverte à main nue par la
	// moitié haute.
	setStep("door_place")
	click(protocol.BlockPos{x0, ground, z0}, 1, top, 0)
	setStep("door_open")
	click(protocol.BlockPos{x0, feet + 1, z0}, 3, mgl32.Vec3{0.5, 0.5, 1}, empty)
	setStep("door_close")
	click(protocol.BlockPos{x0, feet, z0}, 3, mgl32.Vec3{0.5, 0.5, 1}, empty)

	// Bouton de pierre contre un bloc de pierre, relâché 20 ticks (1 s) plus tard.
	setStep("button_setup")
	command(fmt.Sprintf("/setblock %d %d %d stone", x0+2, feet, z0))
	setStep("button_place")
	click(protocol.BlockPos{x0 + 2, feet, z0}, 4, mgl32.Vec3{0, 0.5, 0.5}, 2)
	setStep("button_press")
	click(protocol.BlockPos{x0 + 1, feet, z0}, 4, mgl32.Vec3{0.5, 0.5, 0.5}, empty)
	time.Sleep(1500 * time.Millisecond)

	// Levier posé sur le bloc de pierre, abaissé puis relevé.
	setStep("lever_place")
	click(protocol.BlockPos{x0 + 2, feet, z0}, 1, top, 4)
	setStep("lever_on")
	click(protocol.BlockPos{x0 + 2, feet + 1, z0}, 1, mgl32.Vec3{0.5, 0.5, 0.5}, empty)
	setStep("lever_off")
	click(protocol.BlockPos{x0 + 2, feet + 1, z0}, 1, mgl32.Vec3{0.5, 0.5, 0.5}, empty)

	// Blé semé sur de la terre labourée près de l'eau (sans eau, elle sèche et redevient de la terre), ticks
	// aléatoires accélérés.
	setStep("wheat_setup")
	command(fmt.Sprintf("/setblock %d %d %d water", x0+1, ground, z0+3))
	command(fmt.Sprintf("/setblock %d %d %d farmland", x0, ground, z0+3))
	setStep("wheat_plant")
	click(protocol.BlockPos{x0, ground, z0 + 3}, 1, top, 1)
	setStep("wheat_grow")
	command("/gamerule randomTickSpeed 1000")
	time.Sleep(*growth)
	command("/gamerule randomTickSpeed 1")

	// Sable lâché de quatre blocs de haut : il tombe et se pose sur le sol.
	setStep("sand_fall")
	command(fmt.Sprintf("/setblock %d %d %d sand", x0+6, feet+4, z0-3))
	time.Sleep(2 * time.Second)

	// Bloc de notes sur un bloc d'or (cloche), un clic à main nue : note 1.
	setStep("note_setup")
	command(fmt.Sprintf("/setblock %d %d %d gold_block", x0+4, ground, z0+3))
	command(fmt.Sprintf("/setblock %d %d %d noteblock", x0+4, feet, z0+3))
	setStep("note_play")
	click(protocol.BlockPos{x0 + 4, feet, z0 + 3}, 1, top, empty)

	// En créatif (on y mange sans faim, la portée est de 13 blocs) : une part de gâteau, puis une TNT allumée au
	// briquet, qui explose 80 ticks plus tard.
	command("/gamemode creative " + target)
	setStep("cake_setup")
	command(fmt.Sprintf("/setblock %d %d %d cake", x0+1, feet, z0-3))
	setStep("cake_eat")
	click(protocol.BlockPos{x0 + 1, feet, z0 - 3}, 1, top, empty)
	setStep("tnt_setup")
	command(fmt.Sprintf("/setblock %d %d %d tnt", x0+5, feet, z0-5))
	setStep("tnt_light")
	click(protocol.BlockPos{x0 + 5, feet, z0 - 5}, 1, top, 3)
	setStep("tnt_explode")
	time.Sleep(6 * time.Second)
	command("/gamemode survival " + target)

	setStep("done")
	time.Sleep(500 * time.Millisecond)
}
