package main

import (
	"encoding/json"
	"flag"
	"fmt"
	"log"
	"log/slog"
	"math"
	"net"
	"os"
	"strings"
	"sync"
	"time"

	"github.com/go-gl/mathgl/mgl32"
	"github.com/sandertv/gophertunnel/minecraft"
	"github.com/sandertv/gophertunnel/minecraft/nbt"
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
//	{"fall": {"from": [0.5, 210, 0.5], "floor": 200, "attack": "minecraft:zombie", "ticks": 12}}
//	                                          téléportation des pieds en from (commande tp), puis chute avec la
//	                                          gravité du client jusqu'au sol (hauteur des pieds), dès le MovePlayer
//	                                          de la téléportation, comme le client ; coup sur l'entité la plus proche
//	                                          de ce type après ce nombre de ticks de chute, regard tourné vers elle
//	{"input": {"move": [x, z], "flags": [45], "seconds": 1}}   entrées de mouvement pendant une durée
//	{"vehicle": "minecraft:boat"}             le véhicule prédit (ClientPredictedVehicle), "" pour aucun
//	{"look": [tangage, lacet]}                oriente le regard envoyé dans PlayerAuthInput (degrés)
//	{"use_air": true}                         clic dans le vide avec l'objet tenu, dans le PlayerAuthInput
//	                                          suivant (PerformItemInteraction, StartUsingItem), comme le client
//	{"release": true}                         relâchement de l'objet en usage (arc, trident ; ReleaseItem)
//	{"consume": true}                         fin de consommation (ReleaseItem, action consume)
//	{"break": [dx, dy, dz, face, ticks]}       casse le bloc décalé de (dx, dy, dz) depuis celui des pieds du bot :
//	                                          StartBreak, CrackBreak pendant ticks, PredictDestroyBlock et StopBreak,
//	                                          une action par PlayerAuthInput, regard tourné vers la face (bot de parité)
//	{"credits_end": true}                     fin du générique (ShowCredits, état 1), comme le client après la
//	                                          sortie de l'End
//	{"toggle_crafter": [dx, dy, dz, 4, 1]}    case 4 du crafteur décalé des pieds du bot désactivée (1) ou
//	                                          activée (0) : PlayerToggleCrafterSlotRequest
//	{"stack_request": [{"type": "place", "count": 10, "src": [28, 0], "dst": [47, 4]}]}
//	                                          ItemStackRequest dans le PlayerAuthInput suivant ; actions place,
//	                                          take, consume (src), craft_recipe (recipe, ou trade = indice de l'offre
//	                                          reçue par UpdateTrade), craft_results ; identifiants de pile repris de
//	                                          l'inventaire et des réponses du serveur ; postes : craft_optional
//	                                          (recipe, text), craft_grindstone (recipe), craft_loom (text = motif,
//	                                          times), beacon_payment (primary, secondary), destroy (src)
type scenarioStep struct {
	Cmd   string  `json:"cmd,omitempty"`
	Wait  float64 `json:"wait,omitempty"`
	Mark  string  `json:"mark,omitempty"`
	Hold  *int    `json:"hold,omitempty"`
	UseOn string  `json:"use_on,omitempty"`
	// ClickY : hauteur du clic de use_on au-dessus des pieds de l'entité (porte-armure : l'emplacement visé dépend de
	// cette hauteur), envoyée en coordonnées du monde : BDS 1.26.66.1 lit ClickedPosition ainsi (un clic relatif
	// { 0, y, 0 } lui fait toujours viser la tête). Absent : position de l'entité + 0,5.
	ClickY   *float32        `json:"click_y,omitempty"`
	Attack   string          `json:"attack,omitempty"`
	Interact *scenarioAction `json:"interact,omitempty"`
	Move     []float32       `json:"move,omitempty"`
	Fall     *scenarioFall   `json:"fall,omitempty"`
	Input    *scenarioInput  `json:"input,omitempty"`
	Vehicle  *string         `json:"vehicle,omitempty"`
	Stack    []stackAction   `json:"stack_request,omitempty"`
	Look     []float32       `json:"look,omitempty"`
	UseAir   bool            `json:"use_air,omitempty"`
	Release  bool            `json:"release,omitempty"`
	Consume  bool            `json:"consume,omitempty"`
	UseBlock []int32         `json:"use_block,omitempty"`
	// BlockRID : identifiant réseau du bloc cliqué par use_block, que BDS compare au sien avant d'accepter le clic.
	BlockRID uint32  `json:"block_rid,omitempty"`
	Action   *int32  `json:"player_action,omitempty"`
	Crafter  []int32 `json:"toggle_crafter,omitempty"`
	Credits  bool    `json:"credits_end,omitempty"`
	// Close : fenêtre et type de conteneur fermés par le joueur (ContainerClose du client).
	Close []int32 `json:"close_container,omitempty"`
	// Break : bloc décalé des pieds du bot, face et nombre de CrackBreak.
	Break []int32 `json:"break,omitempty"`
	// FeedUntil : clics « interagir » répétés sur l'entité de ce type la plus proche, objet tenu, jusqu'à
	// l'ActorEvent 7 (apprivoisement réussi) ou au dernier essai.
	FeedUntil *scenarioFeed `json:"feed_until_tamed,omitempty"`
}

type stackAction struct {
	Type   string `json:"type"`
	Count  byte   `json:"count"`
	Src    []byte `json:"src"`
	Dst    []byte `json:"dst"`
	Recipe uint32 `json:"recipe"`
	// Trade : rang d'une offre reçue, remplace Recipe dans craft_recipe : échange du dernier UpdateTrade
	// (scénario) ou option du dernier PlayerEnchantOptions (banc de parité).
	Trade *int   `json:"trade"`
	Times byte   `json:"times"`
	Stack *int32 `json:"stack"`
	// DstStack : identifiant de pile attendu dans la destination, quand elle a changé plus tôt dans la même
	// demande (0 : case vidée par un consume, comme la table d'enchantement).
	DstStack *int32 `json:"dst_stack"`
	// Result : objet attendu pour craft_results (BDS exige au moins un élément).
	Result string `json:"result"`
	// RecipeName : recette désignée par son nom (CraftingData), traduite en identifiant réseau par le serveur
	// joué (banc de parité) ; remplace Recipe.
	RecipeName string `json:"recipe_name"`
	// Text : nom saisi (craft_optional, enclume) ou motif (craft_loom).
	Text string `json:"text"`
	// Cost : coût de réparation envoyé avec craft_grindstone.
	Cost int32 `json:"cost"`
	// Creative : identifiant réseau d'une entrée de CreativeContent (craft_creative).
	Creative uint32 `json:"creative"`
	// Primary, Secondary : effets payés à la balise (beacon_payment).
	Primary   int32 `json:"primary"`
	Secondary int32 `json:"secondary"`
	// SrcBundle, DstBundle: [container, slot] of a bundle held by the player. The source (or destination) then
	// lies inside that bundle: container 63 (DynamicContainer) with the bundle's bundle_id, slot taken from Src (or
	// Dst).
	SrcBundle []byte `json:"src_bundle"`
	DstBundle []byte `json:"dst_bundle"`
}

// scenarioFeed : étape feed_until_tamed, essais au plus et pause entre deux clics (secondes).
type scenarioFeed struct {
	Type     string  `json:"type"`
	Tries    int     `json:"tries"`
	Interval float64 `json:"interval"`
}

type scenarioAction struct {
	Type   string `json:"type"`
	Action uint8  `json:"action"`
}

// scenarioFall : chute jusqu'au sol, avec un coup facultatif pendant la chute.
type scenarioFall struct {
	From   []float32 `json:"from"`
	Floor  float32   `json:"floor"`
	Attack string    `json:"attack"`
	Ticks  uint64    `json:"ticks"`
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
	// Chute en cours (étape fall) : vitesse verticale, hauteur du sol sous les pieds, entité regardée.
	falling   bool
	vy        float32
	floor     float32
	lookAtRID uint64
	// tamed : entité du dernier ActorEvent 7 (apprivoisement réussi), 0 avant.
	tamed uint64
	// fallOnTeleport : la chute commence au MovePlayer de la téléportation attendue ; fallStart : son tick.
	fallOnTeleport bool
	fallStart      uint64
	// landed : posé après une chute. Le bot envoie alors VerticalCollision, comme le vrai client : mc-rs en
	// tire l'appui au sol (et les dégâts de chute), BDS le calcule lui-même.
	landed bool
	// Téléportation (MovePlayer) à acquitter par InputFlagHandledTeleport au PlayerAuthInput suivant :
	// tant qu'elle ne l'est pas, BDS ignore les actions du joueur.
	teleportAck bool
	// stacks : identifiant de pile connu par (conteneur, emplacement), d'après l'inventaire et les réponses.
	stacks map[[2]byte]int32
	// window : piles de la dernière fenêtre ouverte, par case.
	window map[byte]int32
	// offers : identifiants réseau des offres du dernier UpdateTrade, dans l'ordre.
	offers    []int32
	request   *protocol.ItemStackRequest
	requestID int32
	// useAir : clic dans le vide à joindre au PlayerAuthInput suivant.
	useAir *protocol.UseItemTransactionData
	// useBlock : clic sur un bloc à joindre au PlayerAuthInput suivant.
	useBlock *protocol.UseItemTransactionData
	// blockActions : actions de cassage, une par PlayerAuthInput.
	blockActions []protocol.PlayerBlockAction
}

type trackedEntity struct {
	uniqueID int64
	kind     string
	position mgl32.Vec3
}

// noteInventoryStack retient l'identifiant de pile d'un emplacement de l'inventaire, sous les deux noms
// que le client emploie dans ses demandes : barre (28) ou inventaire (29), et inventaire combiné (12).
func (s *scenarioState) noteInventoryStack(slot uint32, id int32) {
	if slot < 9 {
		s.stacks[[2]byte{protocol.ContainerHotBar, byte(slot)}] = id
	} else {
		s.stacks[[2]byte{protocol.ContainerInventory, byte(slot)}] = id
	}
	s.stacks[[2]byte{protocol.ContainerCombinedHotBarAndInventory, byte(slot)}] = id
}

// fallTick fait tomber le bot d'un tick (gravityTick) et tourne le regard vers l'entité visée ; appelé sous s.mu à
// chaque PlayerAuthInput.
func (s *scenarioState) fallTick() {
	if !s.falling {
		return
	}
	s.gravityTick()
	if e, ok := s.entities[s.lookAtRID]; ok {
		d := e.position.Add(mgl32.Vec3{0, 0.9, 0}).Sub(s.position)
		s.yaw = float32(math.Atan2(float64(-d.X()), float64(d.Z())) * 180 / math.Pi)
		s.pitch = float32(-math.Atan2(float64(d.Y()), math.Hypot(float64(d.X()), float64(d.Z()))) * 180 / math.Pi)
	}
}

// gravityTick fait tomber le bot d'un tick, jusqu'au sol : déplacement de la vitesse, puis vitesse - 0,08 et
// × 0,98, comme le bot du banc de parité (parity_survival.go). Dans l'autre ordre, BDS 1.26.66.1 corrige le bot en
// pleine chute ; dans celui-ci, jamais.
func (s *scenarioState) gravityTick() {
	next := s.position.Y() - 1.62 + s.vy
	if next <= s.floor {
		s.position[1] = s.floor + 1.62
		s.falling, s.vy, s.landed = false, 0, true
		return
	}
	s.position[1] = next + 1.62
	s.vy = (s.vy - 0.08) * 0.98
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
	name := fs.String("name", "mcrs_bot", "nom du joueur hors ligne : deux bots ont besoin de deux noms")
	subChunks := fs.Bool("subchunks", false, "demander les sous-chunks de chaque LevelChunk en mode requête, comme le vrai client (blocs et block entities des chunks)")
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
		// Erreurs de décodage côté client : sans ce journal, la connexion se ferme sans raison visible.
		ErrorLog: slog.Default(),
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
		dialer.IdentityData.DisplayName = *name
	}
	var conn *minecraft.Conn
	for attempt := 1; attempt <= 3; attempt++ {
		if conn, err = dialXBL(dialer, *network, *addr, time.Minute); err == nil {
			break
		}
		log.Printf("connexion, essai %d : %v", attempt, err)
		if xblRefused() {
			break
		}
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
		stacks:    map[[2]byte]int32{},
	}
	done := make(chan struct{})
	go func() {
		for {
			pk, err := conn.ReadPacket()
			if err != nil {
				log.Printf("connexion fermée : %v", err)
				close(done)
				return
			}
			st.mu.Lock()
			switch p := pk.(type) {
			case *packet.LevelChunk:
				if _, limited := p.SubChunkLimit.Value(); *subChunks && p.Dimension == 0 && (p.SubChunkCount == 0 || limited) {
					offsets := make([]protocol.SubChunkOffset, 0, 24)
					for y := overworldMinSub; y < overworldMinSub+24; y++ {
						offsets = append(offsets, protocol.SubChunkOffset{0, int8(y), 0})
					}
					_ = conn.WritePacket(&packet.SubChunkRequest{
						Dimension: 0,
						Position:  protocol.SubChunkPos{p.Position[0], 0, p.Position[1]},
						Offsets:   offsets,
					})
				}
			case *packet.AddActor:
				st.entities[p.EntityRuntimeID] = trackedEntity{uniqueID: p.EntityUniqueID, kind: p.EntityType, position: p.Position}
			case *packet.AddPainting:
				// Les peintures ont leur propre paquet d'apparition.
				st.entities[p.EntityRuntimeID] = trackedEntity{uniqueID: p.EntityUniqueID, kind: "minecraft:painting", position: p.Position}
			case *packet.AddPlayer:
				// Un autre joueur, visé par "minecraft:player" dans use_on et attack.
				st.entities[p.EntityRuntimeID] = trackedEntity{uniqueID: p.AbilityData.EntityUniqueID, kind: "minecraft:player", position: p.Position}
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
			case *packet.MoveActorDelta:
				// Seuls les champs présents ont changé (BDS envoie les mobs par ce paquet).
				if e, ok := st.entities[p.EntityRuntimeID]; ok {
					if v, set := p.PositionX.Value(); set {
						e.position[0] = v
					}
					if v, set := p.PositionY.Value(); set {
						e.position[1] = v
					}
					if v, set := p.PositionZ.Value(); set {
						e.position[2] = v
					}
					st.entities[p.EntityRuntimeID] = e
				}
			case *packet.SetActorMotion:
				// Le vrai client applique la vitesse que le serveur lui impose (coup écrasant, Charge venteuse).
				if p.EntityRuntimeID == gd.EntityRuntimeID && st.falling {
					st.vy = p.Velocity.Y()
				}
			case *packet.MovePlayer:
				if p.EntityRuntimeID == gd.EntityRuntimeID {
					st.position = p.Position
					st.teleportAck = true
					if st.fallOnTeleport {
						st.fallOnTeleport = false
						st.falling, st.vy, st.fallStart = true, 0, st.tick
					}
				} else if e, ok := st.entities[p.EntityRuntimeID]; ok {
					e.position = p.Position
					st.entities[p.EntityRuntimeID] = e
				}
			case *packet.CorrectPlayerMovePrediction:
				// Pendant une chute, le serveur corrige la position et la vitesse : le bot repart de là, comme le client.
				// La correction vaut pour le tick p.Tick : comme le client, le bot repart de cet état et rejoue la
				// gravité des ticks déjà envoyés depuis, sans quoi il tombe en retard sur le serveur.
				if st.falling && p.PredictionType == packet.PredictionTypePlayer {
					st.position = p.Position
					st.vy = p.Delta.Y()
					replayed := 0
					for t := p.Tick; t < st.tick && st.falling; t++ {
						st.gravityTick()
						replayed++
					}
					log.Printf("chute corrigée : %v, vitesse %.4f au tick %d, %d tick(s) rejoué(s)", p.Position, p.Delta.Y(), p.Tick, replayed)
				}
			case *packet.ChangeDimension:
				// Position d'arrivée : mc-rs n'envoie pas de MovePlayer après le changement de dimension.
				st.position = p.Position
			case *packet.InventoryContent:
				if p.WindowID == protocol.WindowIDInventory {
					for i, it := range p.Content {
						st.inventory[uint32(i)] = it
						st.noteInventoryStack(uint32(i), it.StackNetworkID)
					}
				} else if p.WindowID < protocol.WindowIDArmour {
					// Fenêtre ouverte (inventaire d'une monture, UpdateEquip) : ses piles servent aux conteneurs
					// sans identifiant connu (cases du cheval, 27, et de son coffre).
					st.window = map[byte]int32{}
					for i, it := range p.Content {
						st.window[byte(i)] = it.StackNetworkID
					}
				}
			case *packet.InventoryTransaction:
				// BDS annonce les objets de /give et ceux ramassés par une transaction, pas par InventorySlot.
				for _, a := range p.Actions {
					if window, ok := a.WindowID.Value(); ok && window == 0 && a.SourceType == protocol.InventoryActionSourceContainer {
						st.inventory[a.InventorySlot] = a.NewItem
						st.noteInventoryStack(a.InventorySlot, a.NewItem.StackNetworkID)
					}
				}
			case *packet.InventorySlot:
				if p.WindowID == protocol.WindowIDInventory {
					st.inventory[p.Slot] = p.NewItem
					st.noteInventoryStack(p.Slot, p.NewItem.StackNetworkID)
				}
			case *packet.ItemStackResponse:
				for _, r := range p.Responses {
					log.Printf("réponse de pile %d : statut %d", r.RequestID, r.Status)
					for _, c := range r.ContainerInfo {
						for _, sl := range c.SlotInfo {
							log.Printf("   conteneur %d emplacement %d : %d objet(s), pile %d", c.Container.ContainerID, sl.Slot, sl.Count, sl.StackNetworkID)
							st.stacks[[2]byte{c.Container.ContainerID, sl.Slot}] = sl.StackNetworkID
						}
					}
				}
			case *packet.UpdateTrade:
				var offers map[string]any
				if err := nbt.UnmarshalEncoding(p.SerialisedOffers, &offers, nbt.NetworkLittleEndian); err != nil {
					log.Printf("offres illisibles : %v", err)
				}
				st.offers = st.offers[:0]
				recipes, _ := offers["Recipes"].([]any)
				for _, r := range recipes {
					if m, ok := r.(map[string]any); ok {
						id, _ := m["netId"].(int32)
						st.offers = append(st.offers, id)
					}
				}
				log.Printf("commerce : fenêtre %d, offres %v", p.WindowID, st.offers)
			case *packet.Text:
				log.Printf("texte : %s %v", p.Message, p.Parameters)
			case *packet.ActorEvent:
				// 7 : apprivoisement réussi (cœurs), 6 : essai raté (fumée).
				if p.EventType == 7 {
					st.tamed = p.EntityRuntimeID
				}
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
			st.fallTick()
			flags := st.flags
			if st.landed && !st.falling {
				flags = append(append([]int32(nil), flags...), packet.InputFlagVerticalCollision)
			}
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
			if st.request != nil {
				pk.ItemStackRequest = protocol.Option(*st.request)
				pk.InputData = protocol.NewInputFlagsFromIDs(packet.InputFlagCount, append(append([]int32(nil), flags...), packet.InputFlagPerformItemStackRequest))
				st.request = nil
			}
			if st.useAir != nil {
				pk.ItemInteractionData = protocol.Option(*st.useAir)
				pk.InputData = protocol.NewInputFlagsFromIDs(packet.InputFlagCount, append(append([]int32(nil), flags...),
					packet.InputFlagPerformItemInteraction, packet.InputFlagStartUsingItem))
				st.useAir = nil
			} else if st.useBlock != nil {
				pk.ItemInteractionData = protocol.Option(*st.useBlock)
				pk.InputData = protocol.NewInputFlagsFromIDs(packet.InputFlagCount, append(append([]int32(nil), flags...),
					packet.InputFlagPerformItemInteraction))
				st.useBlock = nil
			}
			if len(st.blockActions) > 0 {
				pk.BlockActions = protocol.Option(st.blockActions[:1])
				pk.InputData = protocol.NewInputFlagsFromIDs(packet.InputFlagCount, append(append([]int32(nil), flags...),
					packet.InputFlagPerformBlockActions))
				st.blockActions = st.blockActions[1:]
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
	useOn := func(kind string, action uint32, clickY *float32) {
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
		clicked := e.position.Add(mgl32.Vec3{0, 0.5, 0})
		if clickY != nil {
			clicked = e.position.Add(mgl32.Vec3{0, *clickY, 0})
		}
		_ = conn.WritePacket(&packet.InventoryTransaction{TransactionData: &protocol.UseItemOnEntityTransactionData{
			TargetEntityRuntimeID: rid, ActionType: int32(action), HotBarSlot: int32(slot),
			HeldItem: held, Position: pos, ClickedPosition: clicked,
		}})
	}

	// fall : chute jusqu'au sol ; le coup part juste après le PlayerAuthInput du tick de chute demandé.
	fall := func(f *scenarioFall) {
		st.mu.Lock()
		var rid uint64
		var target trackedEntity
		if f.Attack != "" {
			// L'entité de ce type apparue en dernier : celle de l'essai précédent, tuée juste avant, reste connue
			// jusqu'à son RemoveActor, envoyé après l'animation de mort.
			for id, e := range st.entities {
				if e.kind == f.Attack && id > rid {
					rid, target = id, e
				}
			}
			if rid == 0 {
				log.Printf("chute : aucune entité %s connue", f.Attack)
			}
		}
		st.lookAtRID = rid
		st.floor, st.vy = f.Floor, 0
		if len(f.From) == 3 {
			st.fallOnTeleport = true
			st.mu.Unlock()
			// Le joueur de BDS porte le nom de son compte Xbox : `@a` le désigne, le bot y est seul.
			who := "@a[name=Steve]"
			if !*offline {
				who = "@a"
			}
			run(fmt.Sprintf("tp %s %g %g %g", who, f.From[0], f.From[1], f.From[2]))
			for deadline := time.Now().Add(5 * time.Second); time.Now().Before(deadline); time.Sleep(2 * time.Millisecond) {
				st.mu.Lock()
				started := st.falling
				st.mu.Unlock()
				if started {
					break
				}
			}
			st.mu.Lock()
		} else {
			st.falling, st.fallStart = true, st.tick
		}
		from := st.position.Y() - 1.62
		startTick := st.fallStart
		st.mu.Unlock()
		if rid != 0 {
			_ = conn.WritePacket(&packet.Interact{ActionType: packet.InteractActionMouseOverEntity, TargetEntityRuntimeID: rid, Position: protocol.Option(mgl32.Vec3{0, 0.9, 0})})
		}
		attacked := rid == 0
		for deadline := time.Now().Add(10 * time.Second); time.Now().Before(deadline); time.Sleep(2 * time.Millisecond) {
			st.mu.Lock()
			falling, elapsed := st.falling, st.tick-startTick
			if !attacked && (elapsed >= f.Ticks || !falling) {
				attacked = true
				if e, ok := st.entities[rid]; ok {
					target = e
				}
				held, slot, pos := st.inventory[uint32(st.held)], st.held, st.position
				st.mu.Unlock()
				log.Printf("chute : coup sur %s au tick %d, pieds à %.4f (chute de %.4f depuis %.4f), en chute : %v",
					f.Attack, elapsed, pos.Y()-1.62, from-(pos.Y()-1.62), from, falling)
				_ = conn.WritePacket(&packet.InventoryTransaction{TransactionData: &protocol.UseItemOnEntityTransactionData{
					TargetEntityRuntimeID: rid, ActionType: protocol.UseItemOnEntityActionAttack, HotBarSlot: int32(slot),
					HeldItem: held, Position: pos, ClickedPosition: target.position.Add(mgl32.Vec3{0, 0.9, 0}),
				}})
				continue
			}
			st.mu.Unlock()
			if !falling && attacked {
				break
			}
		}
		st.mu.Lock()
		st.falling, st.vy, st.lookAtRID = false, 0, 0
		st.mu.Unlock()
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
			useOn(step.UseOn, protocol.UseItemOnEntityActionInteract, step.ClickY)
		case step.Attack != "":
			useOn(step.Attack, protocol.UseItemOnEntityActionAttack, step.ClickY)
		case step.FeedUntil != nil:
			st.mu.Lock()
			st.tamed = 0
			st.mu.Unlock()
			for try := 1; try <= step.FeedUntil.Tries; try++ {
				useOn(step.FeedUntil.Type, protocol.UseItemOnEntityActionInteract, nil)
				time.Sleep(time.Duration(step.FeedUntil.Interval * float64(time.Second)))
				st.mu.Lock()
				tamed := st.tamed
				st.mu.Unlock()
				if tamed != 0 {
					log.Printf("apprivoisé (rid=%d) au clic %d", tamed, try)
					break
				}
				if try == step.FeedUntil.Tries {
					log.Printf("pas apprivoisé après %d clics", try)
				}
			}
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
		case step.Fall != nil:
			fall(step.Fall)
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
		case step.Stack != nil:
			st.mu.Lock()
			// Le client numérote ses demandes -1, -3, -5… : BDS refuse un identifiant pair.
			if st.requestID == 0 {
				st.requestID = 1
			}
			st.requestID -= 2
			stackOf := func(container, slot byte) int32 {
				if id, ok := st.stacks[[2]byte{container, slot}]; ok {
					return id
				}
				return st.window[slot]
			}
			req := buildStackRequest(st.requestID, step.Stack, stackOf, st.offers, nil, nil)
			st.request = &req
			st.mu.Unlock()
			log.Printf("demande de pile %d : %d action(s)", req.RequestID, len(req.Actions))
		case step.Look != nil:
			st.mu.Lock()
			st.pitch, st.yaw = step.Look[0], step.Look[1]
			st.mu.Unlock()
		case step.UseAir:
			st.mu.Lock()
			st.useAir = &protocol.UseItemTransactionData{
				ActionType: protocol.UseItemActionClickAir, TriggerType: protocol.TriggerTypePlayerInput,
				HotBarSlot: int32(st.held), HeldItem: st.inventory[uint32(st.held)], Position: st.position,
				BlockFace: -1, ClientPrediction: protocol.ClientPredictionSuccess,
			}
			st.mu.Unlock()
		case len(step.UseBlock) == 4:
			// Bloc décalé de (dx, dy, dz) depuis celui des pieds du bot, cliqué sur la face donnée.
			st.mu.Lock()
			feet := st.position.Sub(mgl32.Vec3{0, 1.62, 0})
			pos := protocol.BlockPos{
				int32(math.Floor(float64(feet[0]))) + step.UseBlock[0],
				int32(math.Floor(float64(feet[1]))) + step.UseBlock[1],
				int32(math.Floor(float64(feet[2]))) + step.UseBlock[2],
			}
			st.useBlock = &protocol.UseItemTransactionData{
				ActionType: protocol.UseItemActionClickBlock, TriggerType: protocol.TriggerTypePlayerInput,
				BlockPosition: pos, BlockFace: step.UseBlock[3], HotBarSlot: int32(st.held),
				HeldItem: st.inventory[uint32(st.held)], Position: st.position, ClickedPosition: mgl32.Vec3{0.5, 0.5, 0.5},
				ClientPrediction: protocol.ClientPredictionSuccess, BlockRuntimeID: step.BlockRID,
			}
			st.mu.Unlock()
		case len(step.Break) == 5:
			st.mu.Lock()
			feet := st.position.Sub(mgl32.Vec3{0, 1.62, 0})
			pos := protocol.BlockPos{
				int32(math.Floor(float64(feet[0]))) + step.Break[0],
				int32(math.Floor(float64(feet[1]))) + step.Break[1],
				int32(math.Floor(float64(feet[2]))) + step.Break[2],
			}
			d := faceCenter(pos, step.Break[3]).Sub(st.position)
			st.yaw = float32(math.Atan2(float64(-d.X()), float64(d.Z())) * 180 / math.Pi)
			st.pitch = float32(-math.Atan2(float64(d.Y()), math.Hypot(float64(d.X()), float64(d.Z()))) * 180 / math.Pi)
			face := step.Break[3]
			st.blockActions = append(st.blockActions, protocol.PlayerBlockAction{Action: protocol.PlayerActionStartBreak, BlockPos: pos, Face: face})
			for range step.Break[4] {
				st.blockActions = append(st.blockActions, protocol.PlayerBlockAction{Action: protocol.PlayerActionCrackBreak, BlockPos: pos, Face: face})
			}
			st.blockActions = append(st.blockActions,
				protocol.PlayerBlockAction{Action: protocol.PlayerActionPredictDestroyBlock, BlockPos: pos, Face: face},
				protocol.PlayerBlockAction{Action: protocol.PlayerActionStopBreak, BlockPos: pos, Face: face})
			st.mu.Unlock()
			log.Printf("cassage de %v (face %d, %d ticks)", pos, face, step.Break[4])
		case step.Action != nil:
			_ = conn.WritePacket(&packet.PlayerAction{EntityRuntimeID: conn.GameData().EntityRuntimeID, ActionType: *step.Action})
		case len(step.Close) == 2:
			_ = conn.WritePacket(&packet.ContainerClose{WindowID: byte(step.Close[0]), ContainerType: byte(step.Close[1])})
		case step.Credits:
			_ = conn.WritePacket(&packet.ShowCredits{PlayerRuntimeID: conn.GameData().EntityRuntimeID, StatusType: packet.ShowCreditsStatusEnd})
		case len(step.Crafter) == 5:
			// Case d'un crafteur décalé de (dx, dy, dz) depuis les pieds du bot : case, 1 pour la désactiver.
			st.mu.Lock()
			feet := st.position.Sub(mgl32.Vec3{0, 1.62, 0})
			st.mu.Unlock()
			_ = conn.WritePacket(&packet.PlayerToggleCrafterSlotRequest{
				PosX:     int32(math.Floor(float64(feet[0]))) + step.Crafter[0],
				PosY:     int32(math.Floor(float64(feet[1]))) + step.Crafter[1],
				PosZ:     int32(math.Floor(float64(feet[2]))) + step.Crafter[2],
				Slot:     byte(step.Crafter[3]),
				Disabled: step.Crafter[4] != 0,
			})
		case step.Release || step.Consume:
			action := int32(protocol.ReleaseItemActionRelease)
			if step.Consume {
				action = protocol.ReleaseItemActionConsume
			}
			st.mu.Lock()
			data := &protocol.ReleaseItemTransactionData{
				ActionType: action, HotBarSlot: int32(st.held), HeldItem: st.inventory[uint32(st.held)], HeadPosition: st.position,
			}
			st.mu.Unlock()
			_ = conn.WritePacket(&packet.InventoryTransaction{TransactionData: data})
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
	// go-raknet n'envoie la notification de déconnexion (comme le client réel en quittant) qu'une seconde
	// après Close, une fois ses paquets acquittés : sans cette attente, le processus se termine avant et le
	// serveur ne voit partir le joueur qu'à l'expiration de la session (10 s).
	time.Sleep(1500 * time.Millisecond)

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

// bundleLookup finds a bundle held by the player: id gives the bundle_id of the bundle at (container, slot), stack
// the stack network ID of a slot inside a bundle.
type bundleLookup struct {
	id    func(container, slot byte) (uint32, bool)
	stack func(bundleID uint32, slot byte) int32
}

// buildStackRequest compose une demande de pile (ItemStackRequest) à partir des actions d'un scénario ou d'un
// harnais. stackOf donne l'identifiant de pile connu d'un emplacement (conteneur, case) ; offers les offres du
// dernier UpdateTrade (craft_recipe avec trade).
//
// bundles resolves src_bundle and dst_bundle (nil: no bundle known).
func buildStackRequest(id int32, actions []stackAction, stackOf func(container, slot byte) int32, offers []int32, recipeOf func(name string) uint32, bundles *bundleLookup) protocol.ItemStackRequest {
	req := protocol.ItemStackRequest{RequestID: id}
	recipeID := func(a stackAction) uint32 {
		if a.RecipeName != "" && recipeOf != nil {
			return recipeOf(a.RecipeName)
		}
		return a.Recipe
	}
	slot := func(sl []byte) protocol.StackRequestSlotInfo {
		return protocol.StackRequestSlotInfo{Container: protocol.FullContainerName{ContainerID: sl[0]}, Slot: sl[1], StackNetworkID: stackOf(sl[0], sl[1])}
	}
	// inBundle: a slot inside the bundle held at bundle ([container, slot]); slot unchanged without a bundle.
	inBundle := func(info protocol.StackRequestSlotInfo, bundle []byte) protocol.StackRequestSlotInfo {
		if len(bundle) != 2 || bundles == nil {
			return info
		}
		bundleID, ok := bundles.id(bundle[0], bundle[1])
		if !ok {
			log.Printf("sac introuvable en %v", bundle)
		}
		info.Container = protocol.FullContainerName{ContainerID: protocol.ContainerDynamic, DynamicContainerID: protocol.Option(bundleID)}
		info.StackNetworkID = bundles.stack(bundleID, info.Slot)
		return info
	}
	for _, a := range actions {
		switch a.Type {
		case "place", "take":
			src := inBundle(slot(a.Src), a.SrcBundle)
			if a.Stack != nil {
				src.StackNetworkID = *a.Stack
				// -1 : l'objet créé par cette même demande, désigné par l'identifiant de la demande.
				if *a.Stack == -1 {
					src.StackNetworkID = id
				}
			}
			dst := inBundle(slot(a.Dst), a.DstBundle)
			if a.DstStack != nil {
				dst.StackNetworkID = *a.DstStack
			}
			if a.Type == "place" {
				act := &protocol.PlaceStackRequestAction{}
				act.Count, act.Source, act.Destination = a.Count, src, dst
				req.Actions = append(req.Actions, act)
			} else {
				act := &protocol.TakeStackRequestAction{}
				act.Count, act.Source, act.Destination = a.Count, src, dst
				req.Actions = append(req.Actions, act)
			}
		case "swap":
			req.Actions = append(req.Actions, &protocol.SwapStackRequestAction{Source: slot(a.Src), Destination: slot(a.Dst)})
		case "craft_creative":
			req.Actions = append(req.Actions, &protocol.CraftCreativeStackRequestAction{CreativeItemNetworkID: a.Creative, NumberOfCrafts: a.Times})
		case "consume":
			act := &protocol.ConsumeStackRequestAction{}
			act.Count, act.Source = a.Count, slot(a.Src)
			req.Actions = append(req.Actions, act)
		case "craft_recipe":
			recipe := recipeID(a)
			if a.Trade != nil && *a.Trade < len(offers) {
				recipe = uint32(offers[*a.Trade])
			}
			req.Actions = append(req.Actions, &protocol.CraftRecipeStackRequestAction{RecipeNetworkID: recipe, NumberOfCrafts: a.Times})
		case "craft_optional":
			// Enclume, table de cartographie : nom saisi dans la liste des textes de la demande.
			index := int32(-1)
			if a.Text != "" {
				index = int32(len(req.FilterStrings))
				req.FilterStrings = append(req.FilterStrings, a.Text)
				req.FilterCause = protocol.FilterCauseAnvilText
			}
			req.Actions = append(req.Actions, &protocol.CraftRecipeOptionalStackRequestAction{RecipeNetworkID: recipeID(a), FilterStringIndex: index})
		case "craft_grindstone":
			req.Actions = append(req.Actions, &protocol.CraftGrindstoneRecipeStackRequestAction{RecipeNetworkID: recipeID(a), NumberOfCrafts: a.Times, Cost: a.Cost})
		case "craft_loom":
			req.Actions = append(req.Actions, &protocol.CraftLoomRecipeStackRequestAction{Pattern: a.Text, TimesCrafted: a.Times})
		case "beacon_payment":
			req.Actions = append(req.Actions, &protocol.BeaconPaymentStackRequestAction{PrimaryEffect: a.Primary, SecondaryEffect: a.Secondary})
		case "drop":
			// Objet jeté au sol (touche de lâcher, ou glissé hors de l'écran d'inventaire).
			req.Actions = append(req.Actions, &protocol.DropStackRequestAction{Count: a.Count, Source: slot(a.Src)})
		case "destroy":
			act := &protocol.DestroyStackRequestAction{}
			act.Count, act.Source = a.Count, slot(a.Src)
			req.Actions = append(req.Actions, act)
		case "craft_results":
			act := &protocol.CraftResultsDeprecatedStackRequestAction{TimesCrafted: a.Times}
			if a.Result != "" {
				act.ResultItems = []protocol.StackRequestItem{{Identifier: a.Result, Count: uint16(a.Count)}}
			}
			req.Actions = append(req.Actions, act)
		default:
			log.Printf("action de pile inconnue : %s", a.Type)
		}
	}
	return req
}
