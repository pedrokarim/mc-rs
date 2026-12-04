package main

import (
	"bufio"
	"encoding/json"
	"flag"
	"fmt"
	"log"
	"math"
	"os"
	"strings"
	"sync"
	"time"

	"github.com/go-gl/mathgl/mgl32"
	"github.com/google/uuid"
	"github.com/sandertv/gophertunnel/minecraft"
	"github.com/sandertv/gophertunnel/minecraft/protocol"
	"github.com/sandertv/gophertunnel/minecraft/protocol/login"
	"github.com/sandertv/gophertunnel/minecraft/protocol/packet"
)

// blockEvent est un changement de bloc, un son, un événement de niveau ou une entité apparue pendant une étape
// du scénario.
type blockEvent struct {
	Step      string `json:"step"`
	Kind      string `json:"kind"`
	X         int32  `json:"x"`
	Y         int32  `json:"y"`
	Z         int32  `json:"z"`
	RuntimeID uint32 `json:"runtime_id,omitempty"`
	Layer     uint32 `json:"layer,omitempty"`
	Sound     string `json:"sound,omitempty"`
	Data      int32  `json:"data,omitempty"`
	Entity    string `json:"entity,omitempty"`
	// Millisecondes depuis l'arrivée en jeu.
	Time int64 `json:"t"`
}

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

	var server *bds
	var conn *minecraft.Conn
	var err error
	target := *name
	if *exe != "" {
		target = "@a"
		if server, err = startBDS(*exe, *out+".bds.log"); err != nil {
			log.Fatalf("BDS : %v", err)
		}
		defer server.stop()
		select {
		case <-server.started:
		case <-time.After(3 * time.Minute):
			log.Fatal("BDS n'a pas démarré en 3 minutes")
		}
		src, err := tokenSource(*tokenPath)
		if err != nil {
			log.Fatalf("authentification : %v", err)
		}
		for attempt := 1; attempt <= 3; attempt++ {
			if conn, err = (minecraft.Dialer{TokenSource: src}).DialTimeout("nethernet", *addr, time.Minute); err == nil {
				break
			}
			log.Printf("connexion, essai %d : %v", attempt, err)
		}
	} else {
		conn, err = minecraft.Dialer{IdentityData: login.IdentityData{DisplayName: *name}}.Dial("raknet", *addr)
	}
	if err != nil {
		log.Fatalf("connexion : %v", err)
	}
	defer conn.Close()
	if err := conn.DoSpawn(); err != nil {
		log.Fatalf("spawn : %v", err)
	}
	// Fin de l'écran de chargement, comme le vrai client : tant que BDS le croit en chargement, il ignore ses
	// clics.
	_ = conn.WritePacket(&packet.ServerBoundLoadingScreen{Type: packet.LoadingScreenTypeStart})
	_ = conn.WritePacket(&packet.ServerBoundLoadingScreen{Type: packet.LoadingScreenTypeEnd})
	data := conn.GameData()
	eyes := data.PlayerPosition
	log.Printf("en jeu en %v", eyes)

	file, err := os.Create(*out)
	if err != nil {
		log.Fatal(err)
	}
	defer file.Close()
	writer := bufio.NewWriter(file)
	defer writer.Flush()

	var mu sync.Mutex
	start := time.Now()
	step := "spawn"
	var messages []string
	// Inventaire du joueur (fenêtre 0) et dernier état connu de chaque bloc, pour remplir les clics comme le
	// vrai client : objet tenu et bloc visé.
	var inventory [36]protocol.ItemInstance
	known := map[protocol.BlockPos]uint32{}
	record := func(ev blockEvent) {
		mu.Lock()
		defer mu.Unlock()
		ev.Step = step
		ev.Time = time.Since(start).Milliseconds()
		line, _ := json.Marshal(ev)
		writer.Write(append(line, '\n'))
	}
	go func() {
		for {
			pk, err := conn.ReadPacket()
			if err != nil {
				return
			}
			if os.Getenv("BLOCKS_DEBUG") != "" {
				switch pk.(type) {
				case *packet.LevelChunk, *packet.SubChunk, *packet.MoveActorDelta, *packet.SetActorMotion, *packet.NetworkChunkPublisherUpdate, *packet.SetTime:
				default:
					log.Printf("debug %T %+v", pk, pk)
				}
			}
			switch p := pk.(type) {
			case *packet.InventoryContent:
				if p.WindowID == protocol.WindowIDInventory {
					mu.Lock()
					copy(inventory[:], p.Content)
					mu.Unlock()
				}
			case *packet.InventorySlot:
				if p.WindowID == protocol.WindowIDInventory && p.Slot < uint32(len(inventory)) {
					mu.Lock()
					inventory[p.Slot] = p.NewItem
					mu.Unlock()
				}
			case *packet.InventoryTransaction:
				// BDS annonce les objets de /give par une transaction, pas par InventorySlot.
				mu.Lock()
				for _, a := range p.Actions {
					window, ok := a.WindowID.Value()
					if a.SourceType == protocol.InventoryActionSourceContainer && ok && window == 0 && a.InventorySlot < uint32(len(inventory)) {
						inventory[a.InventorySlot] = a.NewItem
					}
				}
				mu.Unlock()
			case *packet.UpdateSubChunkBlocks:
				// BDS regroupe une partie des changements de blocs d'un sous-chunk (ticks aléatoires, /fill).
				for layer, entries := range [][]protocol.BlockChangeEntry{p.Blocks, p.Extra} {
					for _, e := range entries {
						if layer == 0 {
							mu.Lock()
							known[e.BlockPos] = e.BlockRuntimeID
							mu.Unlock()
						}
						record(blockEvent{Kind: "block", X: e.BlockPos.X(), Y: e.BlockPos.Y(), Z: e.BlockPos.Z(), RuntimeID: e.BlockRuntimeID, Layer: uint32(layer)})
					}
				}
			case *packet.UpdateBlock:
				if p.Layer == 0 {
					mu.Lock()
					known[p.Position] = p.NewBlockRuntimeID
					mu.Unlock()
				}
				record(blockEvent{Kind: "block", X: p.Position.X(), Y: p.Position.Y(), Z: p.Position.Z(), RuntimeID: p.NewBlockRuntimeID, Layer: p.Layer})
			case *packet.LevelSoundEvent:
				record(blockEvent{Kind: "sound", X: int32(math.Floor(float64(p.Position.X()))), Y: int32(math.Floor(float64(p.Position.Y()))), Z: int32(math.Floor(float64(p.Position.Z()))), Sound: p.SoundType, Data: p.ExtraData})
			case *packet.AddActor:
				record(blockEvent{Kind: "entity", X: int32(math.Floor(float64(p.Position.X()))), Y: int32(math.Floor(float64(p.Position.Y()))), Z: int32(math.Floor(float64(p.Position.Z()))), Entity: p.EntityType})
			case *packet.Respawn:
				// Le vrai client répond « prêt » à l'annonce de BDS (RespawnStateSearchingForSpawn), sans quoi le
				// joueur reste en attente de réapparition.
				if p.State == packet.RespawnStateSearchingForSpawn {
					conn.WritePacket(&packet.Respawn{Position: p.Position, State: packet.RespawnStateClientReadyToSpawn, EntityRuntimeID: data.EntityRuntimeID})
				}
			case *packet.UpdateBlockSynced:
				// BDS annonce ainsi les blocs liés à une entité (bloc qui tombe : départ puis arrivée).
				record(blockEvent{Kind: "block", X: p.Position.X(), Y: p.Position.Y(), Z: p.Position.Z(), RuntimeID: p.NewBlockRuntimeID, Layer: p.Layer})
			case *packet.LevelChunk:
				// Chunk renvoyé entier (BDS après une explosion, par exemple) : position du chunk, en blocs.
				record(blockEvent{Kind: "chunk", X: p.Position.X() * 16, Z: p.Position.Z() * 16})
			case *packet.CorrectPlayerMovePrediction:
				// BDS calcule lui-même la position (mouvement côté serveur) et corrige le client qui s'en écarte ;
				// les clics suivants partent de la position corrigée.
				if p.PredictionType == packet.PredictionTypePlayer {
					mu.Lock()
					eyes = p.Position
					mu.Unlock()
				}
			case *packet.MovePlayer:
				// BDS annonce dans StartGame une hauteur provisoire (32767) et place le joueur ensuite.
				if p.EntityRuntimeID == data.EntityRuntimeID {
					mu.Lock()
					eyes = p.Position
					mu.Unlock()
				}
			case *packet.Text:
				mu.Lock()
				messages = append(messages, p.Message)
				mu.Unlock()
			}
		}
	}()

	setStep := func(s string) {
		mu.Lock()
		step = s
		mu.Unlock()
		log.Printf("étape %s", s)
	}
	command := func(line string) {
		if server != nil {
			server.run(strings.TrimPrefix(line, "/"))
			time.Sleep(300 * time.Millisecond)
			return
		}
		conn.WritePacket(&packet.CommandRequest{
			CommandLine:   line,
			CommandOrigin: protocol.CommandOrigin{Origin: protocol.CommandOriginPlayer, UUID: uuid.New()},
		})
		time.Sleep(300 * time.Millisecond)
	}
	// PlayerAuthInput à 20 par seconde, comme le vrai client, la tête tournée vers le point du dernier clic.
	var yaw, pitch float32
	done := make(chan struct{})
	defer close(done)
	go func() {
		ticker := time.NewTicker(50 * time.Millisecond)
		defer ticker.Stop()
		var tick uint64
		for {
			select {
			case <-done:
				return
			case <-ticker.C:
			}
			tick++
			mu.Lock()
			yawRad, pitchRad := float64(yaw)*math.Pi/180, float64(pitch)*math.Pi/180
			pk := &packet.PlayerAuthInput{
				Yaw: yaw, HeadYaw: yaw, Pitch: pitch, InteractYaw: yaw, InteractPitch: pitch,
				Position: eyes, Tick: tick,
				CameraOrientation: mgl32.Vec3{
					float32(-math.Sin(yawRad) * math.Cos(pitchRad)),
					float32(-math.Sin(pitchRad)),
					float32(math.Cos(yawRad) * math.Cos(pitchRad)),
				},
				InputData:        protocol.NewInputFlags(packet.InputFlagCount),
				InputMode:        packet.InputModeMouse,
				PlayMode:         packet.PlayModeNormal,
				InteractionModel: packet.InteractionModelCrosshair,
			}
			mu.Unlock()
			conn.WritePacket(pk)
		}
	}()
	click := func(pos protocol.BlockPos, face int32, at mgl32.Vec3, slot int32) {
		mu.Lock()
		held := inventory[slot]
		d := mgl32.Vec3{float32(pos.X()) + at.X(), float32(pos.Y()) + at.Y(), float32(pos.Z()) + at.Z()}.Sub(eyes)
		yaw = float32(math.Atan2(float64(-d.X()), float64(d.Z())) * 180 / math.Pi)
		pitch = float32(-math.Atan2(float64(d.Y()), math.Hypot(float64(d.X()), float64(d.Z()))) * 180 / math.Pi)
		mu.Unlock()
		time.Sleep(150 * time.Millisecond)
		conn.WritePacket(&packet.MobEquipment{
			EntityRuntimeID: data.EntityRuntimeID,
			NewItem:         held,
			InventorySlot:   byte(slot),
			HotBarSlot:      byte(slot),
			WindowID:        protocol.WindowIDInventory,
		})
		time.Sleep(100 * time.Millisecond)
		mu.Lock()
		tx := &protocol.UseItemTransactionData{
			ActionType:       protocol.UseItemActionClickBlock,
			TriggerType:      protocol.TriggerTypePlayerInput,
			BlockPosition:    pos,
			BlockFace:        face,
			HotBarSlot:       slot,
			HeldItem:         held,
			Position:         eyes,
			ClickedPosition:  at,
			BlockRuntimeID:   known[pos],
			ClientPrediction: protocol.ClientPredictionSuccess,
		}
		if os.Getenv("BLOCKS_DEBUG") != "" {
			log.Printf("clic %+v yaw %v pitch %v", *tx, yaw, pitch)
		}
		mu.Unlock()
		conn.WritePacket(&packet.InventoryTransaction{TransactionData: tx})
		time.Sleep(400 * time.Millisecond)
	}

	for wait := 0; wait < 50; wait++ {
		mu.Lock()
		placed := eyes.Y() < 1000
		mu.Unlock()
		if placed {
			break
		}
		time.Sleep(200 * time.Millisecond)
	}
	mu.Lock()
	log.Printf("position du joueur : %v", eyes)
	mu.Unlock()
	feet := int32(math.Floor(float64(eyes.Y() - 1.62)))
	ground := feet - 1
	x0 := int32(math.Floor(float64(eyes.X()))) + 3
	z0 := int32(math.Floor(float64(eyes.Z())))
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
	mu.Lock()
	log.Printf("messages : %s", strings.Join(messages, " | "))
	mu.Unlock()
}
