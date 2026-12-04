package main

import (
	"encoding/json"
	"flag"
	"fmt"
	"log"
	"math"
	"net"
	"os"
	"strings"
	"sync"
	"time"

	"github.com/go-gl/mathgl/mgl32"
	"github.com/sandertv/gophertunnel/minecraft"
	"github.com/sandertv/gophertunnel/minecraft/protocol"
	"github.com/sandertv/gophertunnel/minecraft/protocol/packet"
)

// scenarioStep est une étape d'un scénario. Un seul champ est rempli par étape.
//
//	{"cmd": "summon boat 0 -60 3"}            commande de console (BDS ou mc-rs, lancés par l'outil)
//	{"wait": 1.5}                             attente, en secondes
//	{"mark": "monte dans le bateau"}           repère écrit dans <out>_marks.txt avec l'instant
//	{"hold": 2}                               sélectionne l'emplacement 2 de la barre (MobEquipment)
//	{"use_on": "minecraft:boat"}              clic droit (UseItemOnEntity, interact) sur l'entité la plus proche de ce type
//	{"attack": "minecraft:boat"}              clic gauche (UseItemOnEntity, attack)
//	{"interact": {"type": "minecraft:boat", "action": 3}}   paquet Interact (3 sortie de véhicule, 4 survol)
//	{"move": [dx, dy, dz]}                    déplace la position envoyée dans PlayerAuthInput
//	{"input": {"move": [x, z], "flags": [45], "seconds": 1}}   entrées de mouvement pendant une durée
//	{"vehicle": "minecraft:boat"}             le véhicule prédit (ClientPredictedVehicle), "" pour aucun
type scenarioStep struct {
	Cmd      string          `json:"cmd,omitempty"`
	Wait     float64         `json:"wait,omitempty"`
	Mark     string          `json:"mark,omitempty"`
	Hold     *int            `json:"hold,omitempty"`
	UseOn    string          `json:"use_on,omitempty"`
	Attack   string          `json:"attack,omitempty"`
	Interact *scenarioAction `json:"interact,omitempty"`
	Move     []float32       `json:"move,omitempty"`
	Input    *scenarioInput  `json:"input,omitempty"`
	Vehicle  *string         `json:"vehicle,omitempty"`
}

type scenarioAction struct {
	Type   string `json:"type"`
	Action uint8  `json:"action"`
}

type scenarioInput struct {
	Move    []float32 `json:"move"`
	Flags   []int32   `json:"flags"`
	Seconds float64   `json:"seconds"`
}

// scenarioState suit ce que le bot sait du monde : entités ajoutées, inventaire, position.
type scenarioState struct {
	mu        sync.Mutex
	entities  map[uint64]trackedEntity
	inventory map[uint32]protocol.ItemInstance
	position  mgl32.Vec3
	yaw       float32
	pitch     float32
	held      int
	moveVec   mgl32.Vec2
	flags     []int32
	vehicle   int64
	tick      uint64
	// Téléportation (MovePlayer) à acquitter par InputFlagHandledTeleport au PlayerAuthInput suivant :
	// tant qu'elle ne l'est pas, BDS ignore les actions du joueur.
	teleportAck bool
}

type trackedEntity struct {
	uniqueID int64
	kind     string
	position mgl32.Vec3
}

func (s *scenarioState) nearest(kind string) (uint64, trackedEntity, bool) {
	best, bestDist := uint64(0), float32(math.MaxFloat32)
	var found trackedEntity
	for rid, e := range s.entities {
		if e.kind != kind {
			continue
		}
		if d := e.position.Sub(s.position).Len(); d < bestDist {
			best, bestDist, found = rid, d, e
		}
	}
	return best, found, bestDist < math.MaxFloat32
}

func scenario(args []string) {
	fs := flag.NewFlagSet("scenario", flag.ExitOnError)
	exe := fs.String("exe", "", "serveur à lancer (bedrock_server.exe ou mc-rs-server.exe), piloté par sa console")
	dir := fs.String("dir", "", "dossier de travail du serveur (par défaut : celui de l'exécutable)")
	network := fs.String("network", "nethernet", "réseau : nethernet (BDS 1.26.52+) ou raknet (mc-rs)")
	addr := fs.String("addr", "http://127.0.0.1:19160", "adresse du serveur (URL de signalisation en NetherNet)")
	scriptPath := fs.String("script", "", "scénario : fichier JSON, liste d'étapes")
	out := fs.String("out", "scenario", "préfixe des fichiers produits")
	tokenPath := fs.String("token", defaultTokenPath(), "jeton Microsoft enregistré (hors du dépôt)")
	offline := fs.Bool("offline", false, "connexion sans compte Microsoft (mc-rs)")
	fs.Parse(args)

	raw, err := os.ReadFile(*scriptPath)
	if err != nil {
		log.Fatalf("scénario : %v", err)
	}
	var steps []scenarioStep
	if err := json.Unmarshal(raw, &steps); err != nil {
		log.Fatalf("scénario : %v", err)
	}

	var server *bds
	if *exe != "" {
		server, err = startServer(*exe, *dir, *out+".server.log")
		if err != nil {
			log.Fatalf("serveur : %v", err)
		}
		defer server.stop()
		select {
		case <-server.started:
		case <-time.After(3 * time.Minute):
			log.Print("le serveur n'a pas démarré en 3 minutes")
			return
		}
		log.Print("serveur démarré")
	}

	start := time.Now()
	var mu sync.Mutex
	var seen []observed
	dialer := minecraft.Dialer{
		PacketFunc: func(h packet.Header, payload []byte, from, _ net.Addr) {
			mu.Lock()
			defer mu.Unlock()
			seen = append(seen, observed{
				record: record{ms: uint64(time.Since(start).Milliseconds()), id: h.PacketID, payload: append([]byte(nil), payload...)},
				src:    from.String(),
			})
		},
	}
	if !*offline {
		src, err := tokenSource(*tokenPath)
		if err != nil {
			log.Printf("authentification : %v", err)
			return
		}
		dialer.TokenSource = src
	} else {
		dialer.IdentityData.DisplayName = "mcrs_bot"
	}
	var conn *minecraft.Conn
	for attempt := 1; attempt <= 3; attempt++ {
		if conn, err = dialer.DialTimeout(*network, *addr, time.Minute); err == nil {
			break
		}
		log.Printf("connexion, essai %d : %v", attempt, err)
	}
	if err != nil {
		log.Print("connexion impossible")
		return
	}
	remote := conn.RemoteAddr().String()
	if err := conn.DoSpawn(); err != nil {
		log.Printf("spawn : %v", err)
		return
	}
	// Fin de l'écran de chargement, comme le client réel : tant que BDS le croit en chargement, il ignore
	// ses clics sur les entités.
	_ = conn.WritePacket(&packet.ServerBoundLoadingScreen{Type: packet.LoadingScreenTypeStart})
	_ = conn.WritePacket(&packet.ServerBoundLoadingScreen{Type: packet.LoadingScreenTypeEnd})
	gd := conn.GameData()
	log.Printf("en jeu : rid=%d uid=%d pos=%v", gd.EntityRuntimeID, gd.EntityUniqueID, gd.PlayerPosition)

	st := &scenarioState{
		entities:  map[uint64]trackedEntity{},
		inventory: map[uint32]protocol.ItemInstance{},
		position:  gd.PlayerPosition,
		yaw:       gd.Yaw,
	}
	done := make(chan struct{})
	go func() {
		for {
			pk, err := conn.ReadPacket()
			if err != nil {
				close(done)
				return
			}
			st.mu.Lock()
			switch p := pk.(type) {
			case *packet.AddActor:
				st.entities[p.EntityRuntimeID] = trackedEntity{uniqueID: p.EntityUniqueID, kind: p.EntityType, position: p.Position}
			case *packet.RemoveActor:
				for rid, e := range st.entities {
					if e.uniqueID == p.EntityUniqueID {
						delete(st.entities, rid)
					}
				}
			case *packet.MoveActorAbsolute:
				if e, ok := st.entities[p.EntityRuntimeID]; ok {
					e.position = p.Position
					st.entities[p.EntityRuntimeID] = e
				}
			case *packet.MovePlayer:
				if p.EntityRuntimeID == gd.EntityRuntimeID {
					st.position = p.Position
					st.teleportAck = true
				}
			case *packet.InventoryContent:
				if p.WindowID == protocol.WindowIDInventory {
					for i, it := range p.Content {
						st.inventory[uint32(i)] = it
					}
				}
			case *packet.InventorySlot:
				if p.WindowID == protocol.WindowIDInventory {
					st.inventory[p.Slot] = p.NewItem
				}
			case *packet.Text:
				log.Printf("texte : %s %v", p.Message, p.Parameters)
			}
			st.mu.Unlock()
		}
	}()

	// PlayerAuthInput à 20 Hz, comme un client : sans lui, BDS ne fait pas avancer le joueur.
	stopInput := make(chan struct{})
	go func() {
		ticker := time.NewTicker(50 * time.Millisecond)
		defer ticker.Stop()
		for {
			select {
			case <-stopInput:
				return
			case <-ticker.C:
			}
			st.mu.Lock()
			st.tick++
			flags := st.flags
			if st.teleportAck {
				flags = append(append([]int32(nil), flags...), packet.InputFlagHandledTeleport)
				st.teleportAck = false
			}
			pk := &packet.PlayerAuthInput{
				Pitch: st.pitch, Yaw: st.yaw, HeadYaw: st.yaw, InteractPitch: st.pitch, InteractYaw: st.yaw, Position: st.position, MoveVector: st.moveVec,
				InputData: protocol.NewInputFlagsFromIDs(packet.InputFlagCount, flags),
				InputMode: packet.InputModeMouse, PlayMode: packet.PlayModeNormal,
				InteractionModel: packet.InteractionModelCrosshair, Tick: st.tick,
				RawMoveVector: st.moveVec, AnalogueMoveVector: st.moveVec,
			}
			if st.vehicle != 0 {
				pk.VehicleRotation = protocol.Option(mgl32.Vec2{0, st.yaw})
				pk.ClientPredictedVehicle = protocol.Option(st.vehicle)
			}
			st.mu.Unlock()
			_ = conn.WritePacket(pk)
		}
	}()

	marks, _ := os.Create(*out + "_marks.txt")
	defer marks.Close()
	run := func(command string) {
		if server != nil {
			server.run(command)
			return
		}
		_ = conn.WritePacket(&packet.CommandRequest{
			CommandLine:   "/" + command,
			CommandOrigin: protocol.CommandOrigin{Origin: protocol.CommandOriginPlayer, PlayerUniqueID: gd.EntityUniqueID},
			Version:       "latest",
		})
	}
	useOn := func(kind string, action uint32) {
		st.mu.Lock()
		rid, e, ok := st.nearest(kind)
		held := st.inventory[uint32(st.held)]
		slot := st.held
		pos := st.position
		st.mu.Unlock()
		if !ok {
			log.Printf("aucune entité %s connue", kind)
			return
		}
		// BDS refuse une interaction hors du regard (player-movement-action-direction-threshold) : le bot
		// se tourne vers le centre de l'entité et laisse partir quelques PlayerAuthInput avant de cliquer.
		d := e.position.Add(mgl32.Vec3{0, 0.5, 0}).Sub(pos)
		st.mu.Lock()
		st.yaw = float32(math.Atan2(float64(-d.X()), float64(d.Z())) * 180 / math.Pi)
		st.pitch = float32(-math.Atan2(float64(d.Y()), math.Hypot(float64(d.X()), float64(d.Z()))) * 180 / math.Pi)
		st.mu.Unlock()
		time.Sleep(200 * time.Millisecond)
		// Survol de l'entité, comme le client réel avant tout clic (Interact « mouse over »).
		_ = conn.WritePacket(&packet.Interact{ActionType: packet.InteractActionMouseOverEntity, TargetEntityRuntimeID: rid, Position: protocol.Option(mgl32.Vec3{0, 0.5, 0})})
		time.Sleep(100 * time.Millisecond)
		log.Printf("clic (%d) sur %s rid=%d uid=%d à %v", action, kind, rid, e.uniqueID, e.position)
		_ = conn.WritePacket(&packet.InventoryTransaction{TransactionData: &protocol.UseItemOnEntityTransactionData{
			TargetEntityRuntimeID: rid, ActionType: int32(action), HotBarSlot: int32(slot),
			HeldItem: held, Position: pos, ClickedPosition: e.position.Add(mgl32.Vec3{0, 0.5, 0}),
		}})
	}

	for i, step := range steps {
		switch {
		case step.Cmd != "":
			run(step.Cmd)
		case step.Wait > 0:
			time.Sleep(time.Duration(step.Wait * float64(time.Second)))
		case step.Mark != "":
			fmt.Fprintf(marks, "%d\t%s\n", time.Since(start).Milliseconds(), step.Mark)
			log.Printf("--- %s", step.Mark)
		case step.Hold != nil:
			st.mu.Lock()
			st.held = *step.Hold
			item := st.inventory[uint32(st.held)]
			st.mu.Unlock()
			_ = conn.WritePacket(&packet.MobEquipment{
				EntityRuntimeID: gd.EntityRuntimeID, NewItem: item,
				InventorySlot: byte(*step.Hold), HotBarSlot: byte(*step.Hold), WindowID: protocol.WindowIDInventory,
			})
		case step.UseOn != "":
			useOn(step.UseOn, protocol.UseItemOnEntityActionInteract)
		case step.Attack != "":
			useOn(step.Attack, protocol.UseItemOnEntityActionAttack)
		case step.Interact != nil:
			st.mu.Lock()
			rid, _, _ := st.nearest(step.Interact.Type)
			pos := st.position
			st.mu.Unlock()
			_ = conn.WritePacket(&packet.Interact{ActionType: step.Interact.Action, TargetEntityRuntimeID: rid, Position: protocol.Option(pos)})
		case step.Move != nil:
			st.mu.Lock()
			st.position = st.position.Add(mgl32.Vec3{step.Move[0], step.Move[1], step.Move[2]})
			st.mu.Unlock()
		case step.Input != nil:
			st.mu.Lock()
			st.moveVec = mgl32.Vec2{step.Input.Move[0], step.Input.Move[1]}
			st.flags = step.Input.Flags
			st.mu.Unlock()
			time.Sleep(time.Duration(step.Input.Seconds * float64(time.Second)))
			st.mu.Lock()
			st.moveVec = mgl32.Vec2{}
			st.flags = nil
			st.mu.Unlock()
		case step.Vehicle != nil:
			st.mu.Lock()
			st.vehicle = 0
			if *step.Vehicle != "" {
				if _, e, ok := st.nearest(*step.Vehicle); ok {
					st.vehicle = e.uniqueID
				}
			}
			st.mu.Unlock()
		default:
			log.Printf("étape %d vide ou inconnue", i)
		}
	}
	close(stopInput)
	conn.Close()
	<-done

	mu.Lock()
	defer mu.Unlock()
	var s2c, c2s []record
	for _, o := range seen {
		if o.src == remote {
			s2c = append(s2c, o.record)
		} else {
			c2s = append(c2s, o.record)
		}
	}
	if err := writeRecords(*out+"_s2c.bin", s2c); err != nil {
		log.Print(err)
	}
	if err := writeRecords(*out+"_c2s.bin", c2s); err != nil {
		log.Print(err)
	}
	log.Printf("paquets : %d serveur → client, %d client → serveur", len(s2c), len(c2s))
}

// startServer lance BDS ou mc-rs avec sa console sur l'entrée standard (voir startBDS). mc-rs annonce
// son démarrage par « Server listening on », BDS par « Server started. ».
func startServer(exe, dir, logPath string) (*bds, error) {
	b, err := startBDSIn(exe, dir, logPath, func(line string) bool {
		return strings.Contains(line, "Server started.") || strings.Contains(line, "waiting for connections")
	})
	return b, err
}
