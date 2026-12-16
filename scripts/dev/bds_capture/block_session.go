package main

import (
	"bufio"
	"encoding/json"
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

// blockSession est un joueur connecté à mc-rs ou à BDS qui joue un scénario de blocs : commandes, clics comme
// le vrai client, et enregistrement de chaque bloc changé, son et entité reçus, étiquetés par étape.
//
// Sur mc-rs (RakNet, hors ligne), le bot doit être opérateur et lance les commandes lui-même. Avec un exécutable
// de BDS, la session lance BDS (copie à part : il y crée son monde), se connecte en NetherNet avec le jeton
// Microsoft et passe les commandes par la console (cible @a).
type blockSession struct {
	conn   *minecraft.Conn
	server *bds
	data   minecraft.GameData
	// Cible des commandes : le nom du joueur, ou @a sur BDS.
	target string

	file   *os.File
	writer *bufio.Writer
	start  time.Time

	mu       sync.Mutex
	step     string
	messages []string
	// Inventaire du joueur (fenêtre 0) et dernier état connu de chaque bloc, pour remplir les clics comme le vrai
	// client : objet tenu et bloc visé.
	inventory  [36]protocol.ItemInstance
	known      map[protocol.BlockPos]uint32
	eyes       mgl32.Vec3
	yaw, pitch float32
	done       chan struct{}
}

// openBlockSession se connecte (en lançant BDS si exe n'est pas vide), attend le placement du joueur et
// commence à enregistrer dans out.
func openBlockSession(addr, name, out, exe, tokenPath string) *blockSession {
	s := &blockSession{target: name, known: map[protocol.BlockPos]uint32{}, done: make(chan struct{}), step: "spawn"}
	var err error
	if exe != "" {
		s.target = "@a"
		if s.server, err = startBDS(exe, out+".bds.log"); err != nil {
			log.Fatalf("BDS : %v", err)
		}
		select {
		case <-s.server.started:
		case <-time.After(3 * time.Minute):
			s.server.stop()
			log.Fatal("BDS n'a pas démarré en 3 minutes")
		}
		src, err := tokenSource(tokenPath)
		if err != nil {
			s.server.stop()
			log.Fatalf("authentification : %v", err)
		}
		for attempt := 1; attempt <= 3; attempt++ {
			if s.conn, err = dialXBL(minecraft.Dialer{TokenSource: src}, "nethernet", addr, time.Minute); err == nil {
				break
			}
			log.Printf("connexion, essai %d : %v", attempt, err)
			if xblDeviceRefused() {
				break
			}
		}
	} else {
		s.conn, err = dialXBL(minecraft.Dialer{IdentityData: login.IdentityData{DisplayName: name}}, "raknet", addr, 30*time.Second)
	}
	if err != nil {
		s.stopServer()
		log.Fatalf("connexion : %v", err)
	}
	if err := s.conn.DoSpawn(); err != nil {
		s.stopServer()
		log.Fatalf("spawn : %v", err)
	}
	// Fin de l'écran de chargement, comme le vrai client : tant que BDS le croit en chargement, il ignore ses
	// clics.
	_ = s.conn.WritePacket(&packet.ServerBoundLoadingScreen{Type: packet.LoadingScreenTypeStart})
	_ = s.conn.WritePacket(&packet.ServerBoundLoadingScreen{Type: packet.LoadingScreenTypeEnd})
	s.data = s.conn.GameData()
	s.eyes = s.data.PlayerPosition
	log.Printf("en jeu en %v", s.eyes)

	if s.file, err = os.Create(out); err != nil {
		log.Fatal(err)
	}
	s.writer = bufio.NewWriter(s.file)
	s.start = time.Now()
	go s.read()
	go s.input()

	for wait := 0; wait < 50; wait++ {
		s.mu.Lock()
		placed := s.eyes.Y() < 1000
		s.mu.Unlock()
		if placed {
			break
		}
		time.Sleep(200 * time.Millisecond)
	}
	s.mu.Lock()
	log.Printf("position du joueur : %v", s.eyes)
	s.mu.Unlock()
	return s
}

func (s *blockSession) stopServer() {
	if s.server != nil {
		s.server.stop()
	}
}

// close arrête l'envoi des entrées, écrit l'enregistrement, ferme la connexion et arrête BDS.
func (s *blockSession) close() {
	close(s.done)
	s.mu.Lock()
	log.Printf("messages : %s", strings.Join(s.messages, " | "))
	s.writer.Flush()
	s.mu.Unlock()
	s.file.Close()
	s.conn.Close()
	s.stopServer()
}

func (s *blockSession) record(ev blockEvent) {
	s.mu.Lock()
	defer s.mu.Unlock()
	ev.Step = s.step
	ev.Time = time.Since(s.start).Milliseconds()
	line, _ := json.Marshal(ev)
	s.writer.Write(append(line, '\n'))
}

// read enregistre les paquets reçus et suit l'inventaire, les blocs connus et la position du joueur.
func (s *blockSession) read() {
	for {
		pk, err := s.conn.ReadPacket()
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
				s.mu.Lock()
				copy(s.inventory[:], p.Content)
				s.mu.Unlock()
			}
		case *packet.InventorySlot:
			if p.WindowID == protocol.WindowIDInventory && p.Slot < uint32(len(s.inventory)) {
				s.mu.Lock()
				s.inventory[p.Slot] = p.NewItem
				s.mu.Unlock()
			}
		case *packet.InventoryTransaction:
			// BDS annonce les objets de /give par une transaction, pas par InventorySlot.
			s.mu.Lock()
			for _, a := range p.Actions {
				window, ok := a.WindowID.Value()
				if a.SourceType == protocol.InventoryActionSourceContainer && ok && window == 0 && a.InventorySlot < uint32(len(s.inventory)) {
					s.inventory[a.InventorySlot] = a.NewItem
				}
			}
			s.mu.Unlock()
		case *packet.UpdateSubChunkBlocks:
			// BDS regroupe une partie des changements de blocs d'un sous-chunk (ticks aléatoires, /fill).
			for layer, entries := range [][]protocol.BlockChangeEntry{p.Blocks, p.Extra} {
				for _, e := range entries {
					if layer == 0 {
						s.mu.Lock()
						s.known[e.BlockPos] = e.BlockRuntimeID
						s.mu.Unlock()
					}
					s.record(blockEvent{Kind: "block", X: e.BlockPos.X(), Y: e.BlockPos.Y(), Z: e.BlockPos.Z(), RuntimeID: e.BlockRuntimeID, Layer: uint32(layer)})
				}
			}
		case *packet.UpdateBlock:
			if p.Layer == 0 {
				s.mu.Lock()
				s.known[p.Position] = p.NewBlockRuntimeID
				s.mu.Unlock()
			}
			s.record(blockEvent{Kind: "block", X: p.Position.X(), Y: p.Position.Y(), Z: p.Position.Z(), RuntimeID: p.NewBlockRuntimeID, Layer: p.Layer})
		case *packet.LevelSoundEvent:
			s.record(blockEvent{Kind: "sound", X: int32(math.Floor(float64(p.Position.X()))), Y: int32(math.Floor(float64(p.Position.Y()))), Z: int32(math.Floor(float64(p.Position.Z()))), Sound: p.SoundType, Data: p.ExtraData})
		case *packet.AddActor:
			s.record(blockEvent{Kind: "entity", X: int32(math.Floor(float64(p.Position.X()))), Y: int32(math.Floor(float64(p.Position.Y()))), Z: int32(math.Floor(float64(p.Position.Z()))), Entity: p.EntityType})
		case *packet.Respawn:
			// Le vrai client répond « prêt » à l'annonce de BDS (RespawnStateSearchingForSpawn), sans quoi le
			// joueur reste en attente de réapparition.
			if p.State == packet.RespawnStateSearchingForSpawn {
				s.conn.WritePacket(&packet.Respawn{Position: p.Position, State: packet.RespawnStateClientReadyToSpawn, EntityRuntimeID: s.data.EntityRuntimeID})
			}
		case *packet.UpdateBlockSynced:
			// BDS annonce ainsi les blocs liés à une entité (bloc qui tombe : départ puis arrivée).
			s.record(blockEvent{Kind: "block", X: p.Position.X(), Y: p.Position.Y(), Z: p.Position.Z(), RuntimeID: p.NewBlockRuntimeID, Layer: p.Layer})
		case *packet.LevelChunk:
			// Chunk renvoyé entier (BDS après une explosion, par exemple) : position du chunk, en blocs.
			s.record(blockEvent{Kind: "chunk", X: p.Position.X() * 16, Z: p.Position.Z() * 16})
		case *packet.CorrectPlayerMovePrediction:
			// BDS calcule lui-même la position (mouvement côté serveur) et corrige le client qui s'en écarte ;
			// les clics suivants partent de la position corrigée.
			if p.PredictionType == packet.PredictionTypePlayer {
				s.mu.Lock()
				s.eyes = p.Position
				s.mu.Unlock()
			}
		case *packet.MovePlayer:
			// BDS annonce dans StartGame une hauteur provisoire (32767) et place le joueur ensuite.
			if p.EntityRuntimeID == s.data.EntityRuntimeID {
				s.mu.Lock()
				s.eyes = p.Position
				s.mu.Unlock()
			}
		case *packet.Text:
			s.mu.Lock()
			s.messages = append(s.messages, p.Message)
			s.mu.Unlock()
		}
	}
}

// input envoie PlayerAuthInput à 20 par seconde, comme le vrai client, la tête tournée vers le point du dernier
// clic.
func (s *blockSession) input() {
	ticker := time.NewTicker(50 * time.Millisecond)
	defer ticker.Stop()
	var tick uint64
	for {
		select {
		case <-s.done:
			return
		case <-ticker.C:
		}
		tick++
		s.mu.Lock()
		yawRad, pitchRad := float64(s.yaw)*math.Pi/180, float64(s.pitch)*math.Pi/180
		pk := &packet.PlayerAuthInput{
			Yaw: s.yaw, HeadYaw: s.yaw, Pitch: s.pitch, InteractYaw: s.yaw, InteractPitch: s.pitch,
			Position: s.eyes, Tick: tick,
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
		s.mu.Unlock()
		s.conn.WritePacket(pk)
	}
}

func (s *blockSession) setStep(step string) {
	s.mu.Lock()
	s.step = step
	s.mu.Unlock()
	log.Printf("étape %s", step)
}

// command lance une commande : par la console de BDS, ou par le joueur (opérateur) sur mc-rs.
func (s *blockSession) command(line string) {
	if s.server != nil {
		s.server.run(strings.TrimPrefix(line, "/"))
		time.Sleep(300 * time.Millisecond)
		return
	}
	s.conn.WritePacket(&packet.CommandRequest{
		CommandLine:   line,
		CommandOrigin: protocol.CommandOrigin{Origin: protocol.CommandOriginPlayer, UUID: uuid.New()},
	})
	time.Sleep(300 * time.Millisecond)
}

// commandf est command avec un format.
func (s *blockSession) commandf(format string, args ...any) {
	s.command(fmt.Sprintf(format, args...))
}

// click fait un clic droit sur la face face du bloc pos, au point at (relatif au bloc), avec l'objet de
// l'emplacement slot de la barre rapide : tête tournée vers le point, objet annoncé, puis transaction UseItem.
func (s *blockSession) click(pos protocol.BlockPos, face int32, at mgl32.Vec3, slot int32) {
	s.mu.Lock()
	held := s.inventory[slot]
	d := mgl32.Vec3{float32(pos.X()) + at.X(), float32(pos.Y()) + at.Y(), float32(pos.Z()) + at.Z()}.Sub(s.eyes)
	s.yaw = float32(math.Atan2(float64(-d.X()), float64(d.Z())) * 180 / math.Pi)
	s.pitch = float32(-math.Atan2(float64(d.Y()), math.Hypot(float64(d.X()), float64(d.Z()))) * 180 / math.Pi)
	s.mu.Unlock()
	time.Sleep(150 * time.Millisecond)
	s.conn.WritePacket(&packet.MobEquipment{
		EntityRuntimeID: s.data.EntityRuntimeID,
		NewItem:         held,
		InventorySlot:   byte(slot),
		HotBarSlot:      byte(slot),
		WindowID:        protocol.WindowIDInventory,
	})
	time.Sleep(100 * time.Millisecond)
	s.mu.Lock()
	tx := &protocol.UseItemTransactionData{
		ActionType:       protocol.UseItemActionClickBlock,
		TriggerType:      protocol.TriggerTypePlayerInput,
		BlockPosition:    pos,
		BlockFace:        face,
		HotBarSlot:       slot,
		HeldItem:         held,
		Position:         s.eyes,
		ClickedPosition:  at,
		BlockRuntimeID:   s.known[pos],
		ClientPrediction: protocol.ClientPredictionSuccess,
	}
	if os.Getenv("BLOCKS_DEBUG") != "" {
		log.Printf("clic %+v yaw %v pitch %v", *tx, s.yaw, s.pitch)
	}
	s.mu.Unlock()
	s.conn.WritePacket(&packet.InventoryTransaction{TransactionData: tx})
	time.Sleep(400 * time.Millisecond)
}

// origin rend les coordonnées de travail : pieds du joueur, sol sous ses pieds, et un point trois blocs à l'est.
func (s *blockSession) origin() (x0, z0, feet, ground int32) {
	s.mu.Lock()
	defer s.mu.Unlock()
	feet = int32(math.Floor(float64(s.eyes.Y() - 1.62)))
	ground = feet - 1
	x0 = int32(math.Floor(float64(s.eyes.X()))) + 3
	z0 = int32(math.Floor(float64(s.eyes.Z())))
	return
}
