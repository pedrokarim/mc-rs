package main

import (
	"flag"
	"time"

	"github.com/go-gl/mathgl/mgl32"
	"github.com/sandertv/gophertunnel/minecraft/protocol"
)

// connections joue un scénario des connexions entre blocs voisins (clôtures, murs, vitres et barreaux,
// escaliers, feu, plante de chorus) et enregistre les blocs reçus, comme blocks. Les blocs testés sont posés au
// clic quand la pose compte (clôture à côté d'un mur, escalier qui forme un angle), et par /setblock pour le
// décor et les changements de voisins. Le script scripts/dev/check_connections.py lit l'état final de chaque
// position et le compare aux états attendus (ou à un autre enregistrement).
func connections(args []string) {
	fs := flag.NewFlagSet("connections", flag.ExitOnError)
	addr := fs.String("addr", "127.0.0.1:19141", "adresse RakNet du serveur (URL de signalisation NetherNet avec -bds)")
	name := fs.String("name", "blockbot", "nom du joueur (opérateur du serveur : /give, /setblock, /gamerule)")
	out := fs.String("out", "connections.jsonl", "fichier JSON produit (une ligne par événement)")
	exe := fs.String("bds", "", "chemin de bedrock_server.exe : BDS est lancé, joué en NetherNet et arrêté par l'outil")
	tokenPath := fs.String("token", defaultTokenPath(), "jeton Microsoft enregistré (hors du dépôt), avec -bds")
	fs.Parse(args)

	s := openBlockSession(*addr, *name, *out, *exe, *tokenPath)
	defer s.close()
	x0, z0, feet, ground := s.origin()
	top := mgl32.Vec3{0.5, 1, 0.5}
	at := func(x, y, z int32) protocol.BlockPos { return protocol.BlockPos{x, y, z} }
	set := func(x, y, z int32, block string) {
		s.commandf("/setblock %d %d %d %s", x, y, z, block)
	}
	// Pose au clic sur le sol de la colonne (x, z), avec l'objet de l'emplacement slot. Le sol est d'abord
	// remplacé par de la pierre : BDS refuse un clic dont l'état du bloc cliqué ne correspond pas au sien, et le
	// bot ne connaît que les états reçus par UpdateBlock.
	placeOnGround := func(x, z int32, slot int32) {
		set(x, ground, z, "stone")
		s.click(at(x, ground, z), 1, top, slot)
	}
	// Joueur déplacé près des blocs à poser : BDS refuse un clic trop loin, même en créatif.
	stand := func(x, z int32) {
		s.commandf("/tp %s %d %d %d", s.target, x, feet, z)
		time.Sleep(700 * time.Millisecond)
	}

	s.setStep("setup")
	// Origine du scénario, pour comparer des enregistrements faits à des positions différentes.
	s.record(blockEvent{Kind: "origin", X: x0, Y: feet, Z: z0})
	// Terrain plat : air au-dessus, herbe au niveau du sol, terre en dessous.
	s.commandf("/fill %d %d %d %d %d %d air", x0-4, feet, z0-9, x0+12, feet+6, z0+12)
	s.commandf("/fill %d %d %d %d %d %d grass_block", x0-4, ground, z0-9, x0+12, ground, z0+12)
	s.commandf("/fill %d %d %d %d %d %d dirt", x0-4, ground-2, z0-9, x0+12, ground-1, z0+12)
	s.command("/gamerule doMobSpawning false")
	s.command("/gamerule doFireTick false")
	s.command("/time set day")
	s.command("/gamemode survival " + s.target)
	s.command("/clear " + s.target)
	for _, item := range []string{"oak_fence", "spruce_fence", "nether_brick_fence", "cobblestone_wall", "glass_pane", "iron_bars", "oak_stairs"} {
		s.commandf("/give %s %s 16", s.target, item)
	}
	time.Sleep(time.Second)
	const (
		oakFence = iota
		spruceFence
		netherFence
		wall
		pane
		bars
		stairs
	)

	// Clôtures, rangée z0-6 : mur, puis clôtures de chêne, d'épicéa et de briques du Nether posées au clic à
	// l'est du mur, puis bloc plein, verre, portillons et dalle autour.
	z := z0 - 6
	s.setStep("fence_wall")
	set(x0, feet, z, "cobblestone_wall")
	s.setStep("fence_place")
	stand(x0+2, z0-4)
	placeOnGround(x0+1, z, oakFence)
	placeOnGround(x0+2, z, spruceFence)
	placeOnGround(x0+3, z, netherFence)
	s.setStep("fence_neighbours")
	set(x0+4, feet, z, "stone")
	set(x0+1, feet, z+1, "glass")
	set(x0+1, feet, z-1, `oak_slab ["minecraft:vertical_half"="bottom"]`)
	set(x0+2, feet, z+1, `fence_gate ["minecraft:cardinal_direction"="east"]`)
	set(x0+3, feet, z-1, `fence_gate ["minecraft:cardinal_direction"="north"]`)
	s.setStep("fence_remove")
	set(x0+4, feet, z, "air")

	// Murs, rangée z0-2 : trois murs posés au clic, pierre au-dessus du deuxième (bras hauts), torche sur le
	// troisième, vitre à côté, mur posé sur le premier, clôture posée au clic au sud du premier.
	z = z0 - 2
	s.setStep("wall_place")
	stand(x0+1, z0-4)
	placeOnGround(x0, z, wall)
	placeOnGround(x0+1, z, wall)
	placeOnGround(x0+2, z, wall)
	s.setStep("wall_above")
	set(x0+1, feet+1, z, "stone")
	set(x0+2, feet+1, z, `torch ["torch_facing_direction"="top"]`)
	set(x0, feet+1, z, "cobblestone_wall")
	s.setStep("wall_pane")
	set(x0+3, feet, z, "glass_pane")
	s.setStep("wall_fence")
	placeOnGround(x0, z+1, oakFence)
	s.setStep("wall_gate")
	set(x0+2, feet, z+1, `fence_gate ["minecraft:cardinal_direction"="east"]`)
	set(x0+1, feet, z-1, `fence_gate ["minecraft:cardinal_direction"="east"]`)
	s.setStep("wall_remove")
	set(x0+1, feet+1, z, "air")

	// Vitres et barreaux, rangée z0+2.
	z = z0 + 2
	s.setStep("pane_place")
	stand(x0+1, z0+4)
	placeOnGround(x0, z, pane)
	placeOnGround(x0+1, z, pane)
	placeOnGround(x0+2, z, bars)
	s.setStep("pane_neighbours")
	set(x0+3, feet, z, "stone")
	set(x0+1, feet, z+1, "oak_fence")
	set(x0, feet, z+1, "red_stained_glass_pane")
	set(x0+2, feet, z+1, "cobblestone_wall")
	set(x0+2, feet, z-1, `oak_stairs ["weirdo_direction"=3]`)

	// Escaliers, rangée z0+5 et z0+7 : angles formés par /setblock (escalier puis voisin devant ou derrière),
	// puis un escalier posé au clic, tourné vers l'est, devant un escalier tourné vers le nord.
	z = z0 + 5
	s.setStep("stairs_outer_left")
	set(x0, feet, z, `oak_stairs ["weirdo_direction"=0]`)
	set(x0+1, feet, z, `oak_stairs ["weirdo_direction"=3]`)
	s.setStep("stairs_inner_left")
	set(x0+4, feet, z, `oak_stairs ["weirdo_direction"=0]`)
	set(x0+3, feet, z, `oak_stairs ["weirdo_direction"=3]`)
	s.setStep("stairs_outer_right")
	set(x0, feet, z+2, `oak_stairs ["weirdo_direction"=0]`)
	set(x0+1, feet, z+2, `oak_stairs ["weirdo_direction"=2]`)
	s.setStep("stairs_inner_right")
	set(x0+4, feet, z+2, `oak_stairs ["weirdo_direction"=0]`)
	set(x0+3, feet, z+2, `oak_stairs ["weirdo_direction"=2]`)
	s.setStep("stairs_mixed")
	// Escalier de pierre devant un escalier de chêne, et un escalier renversé devant un escalier droit.
	set(x0+6, feet, z+2, `oak_stairs ["weirdo_direction"=0]`)
	set(x0+7, feet, z+2, `stone_stairs ["weirdo_direction"=3]`)
	set(x0+9, feet, z+2, `oak_stairs ["weirdo_direction"=0]`)
	set(x0+10, feet, z+2, `oak_stairs ["weirdo_direction"=3,"upside_down_bit"=true]`)
	s.setStep("stairs_place")
	set(x0+8, feet, z, `oak_stairs ["weirdo_direction"=3]`)
	stand(x0+5, z)
	placeOnGround(x0+7, z, stairs)
	s.setStep("stairs_continued")
	// Escalier tourné vers l'est entre un escalier devant (vers le nord) et un escalier à sa droite tourné
	// comme lui : l'angle extérieur gauche est bloqué.
	set(x0+11, feet, z, `oak_stairs ["weirdo_direction"=0]`)
	set(x0+11, feet, z+1, `oak_stairs ["weirdo_direction"=0]`)
	set(x0+12, feet, z, `oak_stairs ["weirdo_direction"=3]`)

	// Feu et chorus, rangée z0+10.
	z = z0 + 10
	s.setStep("fire_ground")
	set(x0, feet, z, "fire")
	s.setStep("fire_side")
	set(x0+2, feet+1, z, "oak_planks")
	set(x0+1, feet+1, z, "fire")
	set(x0+1, feet+2, z, "oak_planks")
	set(x0+1, feet+1, z+1, "oak_planks")
	s.setStep("fire_on_planks")
	set(x0+4, feet, z, "oak_planks")
	set(x0+5, feet+1, z, "oak_planks")
	set(x0+4, feet+1, z, "fire")
	s.setStep("fire_on_stone")
	set(x0+6, feet+1, z, "stone")
	set(x0+7, feet+2, z, "oak_planks")
	set(x0+6, feet+3, z, "oak_planks")
	set(x0+6, feet+2, z, "fire")
	s.setStep("chorus")
	set(x0+9, feet, z, "end_stone")
	set(x0+9, feet+1, z, "chorus_plant")
	set(x0+9, feet+2, z, "chorus_plant")
	set(x0+10, feet+2, z, "chorus_plant")
	set(x0+9, feet+3, z, "chorus_flower")
	set(x0+11, feet, z, "chorus_plant")

	s.setStep("done")
	time.Sleep(2 * time.Second)
}
