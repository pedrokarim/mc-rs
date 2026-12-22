package main

import (
	"context"
	"fmt"
	"log"
	"maps"
	"math"
	"net"
	"slices"
	"strings"
	"sync"
	"time"

	"github.com/go-gl/mathgl/mgl32"
	"github.com/google/uuid"
	"github.com/sandertv/gophertunnel/minecraft"
	"github.com/sandertv/gophertunnel/minecraft/protocol"
	"github.com/sandertv/gophertunnel/minecraft/protocol/login"
	"github.com/sandertv/gophertunnel/minecraft/protocol/packet"
	"golang.org/x/oauth2"
)

// Bot du banc de parité : un client gophertunnel qui se comporte comme le vrai client là où les serveurs
// l'exigent (PlayerAuthInput à chaque tick, demande des sous-chunks en mode requête), enregistre tout ce
// qu'il reçoit et tient un modèle du monde, de l'inventaire et des attributs.

// dirRecord : paquet enregistré avec son émetteur (la direction n'est connue qu'après Dial).
type dirRecord struct {
	record
	src string
}

type botSession struct {
	target string // "bds" ou "mcrs"
	conn   *minecraft.Conn
	start  time.Time
	hashes bool // runtime IDs de blocs en hash (BDS)

	// Mobs that appear (parity_spawns.go).
	spawns spawnWatch

	recMu   sync.Mutex
	records []dirRecord
	// Joueurs ajoutés par une étape join restés connectés (parity_join.go), fermés avec la session.
	joined []*minecraft.Conn
	remote string

	// Vue des chunks de chaque dimension (0 Overworld, 1 Nether, 2 End) et dimension du joueur, sous worldMu.
	// LevelChunk et SubChunk vont dans la vue de leur dimension ; UpdateBlock, la chute et les collisions
	// lisent celle du joueur (cur).
	worldMu sync.Mutex
	worlds  map[int32]*worldModel
	dim     int32
	// palette : lecture des blocs du monde, pour savoir si le joueur tient sur un bloc (drapeau
	// VerticalCollision du PlayerAuthInput). Posée par playTarget.
	palette *blockPalette

	selfRuntime uint64
	selfUnique  int64
	name, xuid  string
	identity    string

	mu      sync.Mutex
	pos     mgl32.Vec3 // position des yeux, comme dans MovePlayer et PlayerAuthInput
	yaw     float32
	pitch   float32
	tick    uint64
	actions []protocol.PlayerBlockAction
	// useAir : clic dans le vide à joindre au prochain PlayerAuthInput (arc, objet à consommer).
	useAir *protocol.UseItemTransactionData
	inv    map[[2]uint32]protocol.ItemInstance
	held   int
	attrs  map[string]protocol.Attribute
	health int32
	dead   bool
	// teleportAck : MovePlayer reçu, à acquitter par InputFlagHandledTeleport au PlayerAuthInput suivant.
	// Tant qu'il ne l'est pas, BDS ignore les actions du joueur (même règle que scenario.go).
	teleportAck bool
	// respawnReady : Respawn « prêt à réapparaître » (état 1) reçu du serveur.
	respawnReady bool
	// respawnRequested : Respawn « prêt côté client » (état 2) envoyé, en attente de l'état 1.
	respawnRequested bool
	// loggingIn : fenêtre de connexion, close par endLogin. Le bot y répond seul à l'état 0, comme le
	// vrai client à la connexion ; après, l'état 0 vient d'une mort et attend le bouton (requestRespawn).
	loggingIn bool
	itemNames map[int32]string
	recipes   map[string]uint32 // nom de recette → identifiant réseau (CraftingData)
	creative  map[string]uint32 // nom d'objet → première entrée de CreativeContent qui le donne
	// stackResponses : contenu des réponses de pile, par identifiant de demande.
	stackResponses map[int32]protocol.ItemStackResponse
	// bundleStacks: stack network ID of each slot inside a bundle, by (bundle_id, slot), from the server's
	// InventoryContent, InventorySlot and ItemStackResponse for container 63.
	bundleStacks map[[2]uint32]int32
	// bundleInv: content of each bundle slot, by (bundle_id, slot), as the server sent it (InventoryContent and
	// InventorySlot for container 63).
	bundleInv map[[2]uint32]protocol.ItemInstance
	// itemBlocks : bloc d'un objet d'après l'inventaire créatif, pour les objets créés par une recette.
	itemBlocks map[int32]int32

	responses chan bool // réponse reçue : true pour CommandOutput, false pour Text
	closed    chan struct{}

	// Demandes de pile : identifiants connus par (conteneur, case), fenêtre ouverte et contenu reçu pour elle,
	// demande en attente du prochain PlayerAuthInput, réponses reçues (identifiant de demande).
	stacks       map[[2]byte]int32
	window       *packet.ContainerOpen
	windowStacks map[byte]int32
	requestID    int32
	request      *protocol.ItemStackRequest
	stackReplies chan int32
	// interaction : clic sur un bloc à joindre au prochain PlayerAuthInput.
	interaction *protocol.UseItemTransactionData
	// enchantOptions : identifiants réseau des options du dernier PlayerEnchantOptions, désignées dans un
	// harnais par l'action craft_recipe et son champ trade (rang de l'option).
	enchantOptions []int32
	// surv : état des étapes de survie (parity_survival.go).
	surv survivalState
	// life : morts et connexion perdue (parity_life.go).
	life lifeState
	// feed : paquets reçus, passés à handle dans leur ordre d'arrivée (parity_order.go).
	feed *packetFeed
	// sneaking : joueur baissé ; sneakEdge : changement à signaler au prochain PlayerAuthInput (étape sneak).
	sneaking  bool
	sneakEdge bool
	// actorData : dernière NBT reçue par BlockActorData pour chaque position (sous mu), base du texte de
	// panneau que renvoie le bot (étape sign_text).
	actorData map[protocol.BlockPos]map[string]any
	// walk: walk in progress (demo mode, demo.go), moved a tick at a time by sendInput.
	walk *walkState
	// Vehicle steered by the bot (drive step).
	driving *driveState
	// keysHeld: movement keys held on foot (keys step).
	keysHeld *keysState
	flying   *flyState // flight under way (fly step, parity_terrain.go)
	// stay: the bot does not fall until the end of the harness (step stay).
	stay bool
	// inputs: tick of each PlayerAuthInput sent and when it left (under mu), the reference of the `input_tick`
	// comparisons (parity_input_tick.go).
	inputs []inputMark
}

func (b *botSession) ms() uint64 { return uint64(time.Since(b.start).Milliseconds()) }

// dialBot se connecte, fait le spawn et lance la lecture et l'envoi des PlayerAuthInput.
// offlineName : connexion hors ligne sous ce nom, sans compte Xbox (second joueur, parity_survival.go).
func dialBot(target, network, addr string, src oauth2.TokenSource, hashes bool, offlineName ...string) (*botSession, error) {
	b := &botSession{
		target: target, hashes: hashes, start: time.Now(), worlds: map[int32]*worldModel{},
		inv: map[[2]uint32]protocol.ItemInstance{}, attrs: map[string]protocol.Attribute{},
		responses: make(chan bool, 64), closed: make(chan struct{}), recipes: map[string]uint32{}, creative: map[string]uint32{},
		stacks: map[[2]byte]int32{}, windowStacks: map[byte]int32{}, stackReplies: make(chan int32, 16),
		stackResponses: map[int32]protocol.ItemStackResponse{}, bundleStacks: map[[2]uint32]int32{}, bundleInv: map[[2]uint32]protocol.ItemInstance{}, itemBlocks: map[int32]int32{},
		loggingIn: true, feed: newPacketFeed(),
	}
	dialer := minecraft.Dialer{
		TokenSource: src,
		PacketFunc: func(h packet.Header, payload []byte, from, _ net.Addr) {
			data := append([]byte(nil), payload...)
			b.recMu.Lock()
			b.records = append(b.records, dirRecord{
				record: record{ms: b.ms(), id: h.PacketID, payload: data},
				src:    from.String(),
			})
			b.recMu.Unlock()
			b.feed.push(from.String(), h.PacketID, data)
		},
	}
	if len(offlineName) > 0 {
		dialer.IdentityData = login.IdentityData{DisplayName: offlineName[0]}
	}
	var err error
	// La connexion NetherNet expire parfois : trois essais (comme `drops`).
	for attempt := 1; attempt <= 3; attempt++ {
		if b.conn, err = dialXBL(dialer, network, addr, time.Minute); err == nil {
			break
		}
		log.Printf("[%s] connexion, essai %d : %v", target, attempt, err)
		if xblRefused() {
			break
		}
	}
	if err != nil {
		return nil, err
	}
	b.recMu.Lock()
	b.remote = b.conn.RemoteAddr().String()
	b.recMu.Unlock()
	ctx, cancel := context.WithTimeout(context.Background(), time.Minute)
	defer cancel()
	if err := b.conn.DoSpawnContext(ctx); err != nil {
		b.conn.Close()
		return nil, fmt.Errorf("spawn : %w", err)
	}
	// Fin de l'écran de chargement, comme le vrai client (voir scenario.go) : tant que BDS croit le joueur en
	// chargement, il ignore ses clics sur les blocs et ses demandes de pile.
	b.conn.WritePacket(&packet.ServerBoundLoadingScreen{Type: packet.LoadingScreenTypeStart})
	b.conn.WritePacket(&packet.ServerBoundLoadingScreen{Type: packet.LoadingScreenTypeEnd})
	gd := b.conn.GameData()
	b.selfRuntime, b.selfUnique = gd.EntityRuntimeID, gd.EntityUniqueID
	b.pos = gd.PlayerPosition
	b.yaw, b.pitch = gd.Yaw, gd.Pitch
	b.resetWorlds(gd.Dimension)
	id := b.conn.IdentityData()
	b.name, b.xuid, b.identity = id.DisplayName, id.XUID, id.Identity
	b.itemNames = map[int32]string{}
	for _, e := range gd.Items {
		b.itemNames[int32(e.RuntimeID)] = e.Name
	}
	b.surv.network, b.surv.addr, b.surv.token, b.surv.offline = network, addr, src, len(offlineName) > 0
	b.feed.open(b.remote, shieldID(gd.Items))
	go b.dispatch()
	go b.readLoop()
	go b.tickLoop()
	return b, nil
}

// view : vue de la dimension dim, créée vide à la première demande.
func (b *botSession) view(dim int32) *worldModel {
	b.worldMu.Lock()
	defer b.worldMu.Unlock()
	w := b.worlds[dim]
	if w == nil {
		w = newWorldModel(dim)
		b.worlds[dim] = w
	}
	return w
}

// cur : vue de la dimension où se trouve le joueur.
func (b *botSession) cur() *worldModel {
	b.worldMu.Lock()
	dim := b.dim
	b.worldMu.Unlock()
	return b.view(dim)
}

// resetWorlds oublie toutes les vues (connexion) ; le joueur est dans la dimension dim (StartGame).
func (b *botSession) resetWorlds(dim int32) {
	b.worldMu.Lock()
	b.worlds, b.dim = map[int32]*worldModel{}, dim
	b.worldMu.Unlock()
}

// enterDimension : ChangeDimension. Comme le client, le bot oublie la dimension qu'il quitte (le serveur la
// renverra au retour) ; la vue de la dimension d'arrivée garde les chunks déjà reçus pour elle.
func (b *botSession) enterDimension(dim int32) {
	b.worldMu.Lock()
	if dim != b.dim {
		delete(b.worlds, b.dim)
		b.dim = dim
	}
	b.worldMu.Unlock()
}

// standing : un bloc non vide sous les pieds (appelé sous b.mu).
func (b *botSession) standing() bool {
	if b.palette == nil {
		return false
	}
	feet := b.pos.Sub(mgl32.Vec3{0, 1.62, 0})
	id, ok := b.cur().block(int32(math.Floor(float64(feet.X()))), int32(math.Floor(float64(feet.Y())-0.01)), int32(math.Floor(float64(feet.Z()))))
	return ok && b.palette.blockState(id, b.hashes) != "minecraft:air"
}

// endLogin ferme la fenêtre de connexion : un Respawn à l'état 0 reçu ensuite vient d'une mort.
func (b *botSession) endLogin() {
	b.mu.Lock()
	b.loggingIn = false
	b.mu.Unlock()
}

func (b *botSession) close() {
	b.closeSecond()
	select {
	case <-b.closed:
	default:
		close(b.closed)
	}
	b.feed.close()
	b.recMu.Lock()
	for _, c := range b.joined {
		c.Close()
	}
	b.joined = nil
	b.recMu.Unlock()
	b.conn.Close()
}

// split : paquets reçus (serveur → client) et envoyés.
func (b *botSession) split() (s2c, c2s []record) {
	b.recMu.Lock()
	defer b.recMu.Unlock()
	for _, r := range b.records {
		if r.src == b.remote {
			s2c = append(s2c, r.record)
		} else {
			c2s = append(c2s, r.record)
		}
	}
	return
}

// readLoop vide la file de gophertunnel et repère la perte de la connexion ; handle reçoit les paquets dans
// leur ordre d'arrivée par dispatch (parity_order.go).
func (b *botSession) readLoop() {
	conn := b.conn
	for {
		_, err := conn.ReadPacket()
		if err != nil {
			select {
			case <-b.closed:
			default:
				log.Printf("[%s] lecture : %v", b.target, err)
				b.noteDisconnect(conn, err)
			}
			return
		}
	}
}

func (b *botSession) handle(pk packet.Packet) {
	b.trackEntities(pk)
	b.trackSpawns(pk)
	b.trackLife(pk)
	b.trackTerrain(pk)
	switch p := pk.(type) {
	case *packet.LevelChunk:
		w := b.view(p.Dimension)
		count := int(p.SubChunkCount)
		_, limited := p.SubChunkLimit.Value()
		if err := w.levelChunk(p.Position[0], p.Position[1], count, p.RawPayload); err != nil {
			log.Printf("[%s] LevelChunk %d %v : %v", b.target, p.Dimension, p.Position, err)
		}
		w.announceColumn(p.Position[0], p.Position[1], count == 0 || limited)
		if count == 0 || limited {
			// Mode requête (BDS) : le vrai client demande ensuite chaque sous-chunk de la colonne, dans la dimension du
			// LevelChunk et à leur hauteur absolue (la demande est centrée sur y = 0).
			offsets := make([]protocol.SubChunkOffset, 0, w.subCount)
			for y := w.minSub; y < w.minSub+w.subCount; y++ {
				offsets = append(offsets, protocol.SubChunkOffset{0, int8(y), 0})
			}
			b.conn.WritePacket(&packet.SubChunkRequest{
				Dimension: p.Dimension,
				Position:  protocol.SubChunkPos{p.Position[0], 0, p.Position[1]},
				Offsets:   offsets,
			})
		}
	case *packet.SubChunk:
		w := b.view(p.Dimension)
		for _, e := range p.SubChunkEntries {
			payload, _ := e.RawPayload.Value()
			x := p.Position[0] + int32(e.Offset[0])
			y := p.Position[1] + int32(e.Offset[1])
			z := p.Position[2] + int32(e.Offset[2])
			if err := w.subChunkEntry(x, y, z, e.Result, payload); err != nil {
				log.Printf("[%s] SubChunk %d (%d, %d, %d) : %v", b.target, p.Dimension, x, y, z, err)
			}
		}
	case *packet.UpdateBlock:
		if p.Layer == 0 {
			b.cur().setBlock(p.Position[0], p.Position[1], p.Position[2], p.NewBlockRuntimeID)
		}
	case *packet.UpdateSubChunkBlocks:
		for _, e := range p.Blocks {
			b.cur().setBlock(e.BlockPos[0], e.BlockPos[1], e.BlockPos[2], e.BlockRuntimeID)
		}
	case *packet.MovePlayer:
		if p.EntityRuntimeID == b.selfRuntime {
			b.mu.Lock()
			b.pos, b.yaw, b.pitch = p.Position, p.Yaw, p.Pitch
			b.teleportAck = true
			b.mu.Unlock()
		}
	case *packet.Respawn:
		if p.EntityRuntimeID == b.selfRuntime || p.EntityRuntimeID == 0 {
			b.mu.Lock()
			b.pos = p.Position
			answer := false
			switch p.State {
			case packet.RespawnStateReadyToSpawn:
				b.respawnReady, b.respawnRequested = true, false
			case packet.RespawnStateSearchingForSpawn:
				// À la connexion, le vrai client répond « prêt » à l'annonce du serveur, sans quoi BDS
				// garde le joueur en attente de réapparition (block_session.go).
				answer = b.loggingIn && !b.respawnRequested
				if answer {
					b.respawnRequested = true
				}
			}
			b.mu.Unlock()
			if answer {
				b.conn.WritePacket(&packet.Respawn{Position: p.Position, State: packet.RespawnStateClientReadyToSpawn, EntityRuntimeID: b.selfRuntime})
			}
		}
	case *packet.CorrectPlayerMovePrediction:
		// BDS calcule la position lui-même et corrige le client qui s'en écarte : les entrées suivantes
		// partent de la position corrigée.
		if p.PredictionType == packet.PredictionTypePlayer {
			b.mu.Lock()
			b.pos = p.Position
			b.keysCorrect(p)
			b.mu.Unlock()
		}
	case *packet.InventoryTransaction:
		// BDS annonce les objets de /give et ceux ramassés par une transaction, pas par InventorySlot.
		b.mu.Lock()
		for _, a := range p.Actions {
			if window, ok := a.WindowID.Value(); a.SourceType == protocol.InventoryActionSourceContainer && ok {
				b.inv[[2]uint32{uint32(window), a.InventorySlot}] = a.NewItem
				// Objets ramassés aussi : sans le nouvel identifiant de pile, BDS refuse la demande suivante
				// sur cette case (FailedToValidateSrcSlot).
				b.noteStack(uint32(window), a.InventorySlot, a.NewItem.StackNetworkID)
			}
		}
		b.mu.Unlock()
	case *packet.InventoryContent:
		b.mu.Lock()
		if dyn, ok := p.Container.DynamicContainerID.Value(); p.Container.ContainerID == protocol.ContainerDynamic && ok {
			for k := range b.bundleInv {
				if k[0] == dyn {
					delete(b.bundleInv, k)
				}
			}
			for i, it := range p.Content {
				b.bundleStacks[[2]uint32{dyn, uint32(i)}] = it.StackNetworkID
				b.bundleInv[[2]uint32{dyn, uint32(i)}] = it
			}
			b.mu.Unlock()
			break
		}
		for i, it := range p.Content {
			b.inv[[2]uint32{p.WindowID, uint32(i)}] = it
			b.noteStack(p.WindowID, uint32(i), it.StackNetworkID)
		}
		b.mu.Unlock()
	case *packet.InventorySlot:
		b.mu.Lock()
		if c, ok := p.Container.Value(); ok && c.ContainerID == protocol.ContainerDynamic {
			if dyn, ok := c.DynamicContainerID.Value(); ok {
				b.bundleStacks[[2]uint32{dyn, p.Slot}] = p.NewItem.StackNetworkID
				b.bundleInv[[2]uint32{dyn, p.Slot}] = p.NewItem
				b.mu.Unlock()
				break
			}
		}
		b.inv[[2]uint32{p.WindowID, p.Slot}] = p.NewItem
		b.noteStack(p.WindowID, p.Slot, p.NewItem.StackNetworkID)
		b.mu.Unlock()
	case *packet.ContainerOpen:
		b.mu.Lock()
		b.window = p
		b.windowStacks = map[byte]int32{}
		b.mu.Unlock()
	case *packet.UpdateTrade:
		// L'écran d'échange s'ouvre par UpdateTrade seul, sans ContainerOpen : sans fenêtre suivie, l'étape close ne
		// le fermerait pas, et BDS ignorerait les clics suivants sur un villageois.
		b.mu.Lock()
		b.window = &packet.ContainerOpen{WindowID: p.WindowID, ContainerType: p.WindowType}
		b.windowStacks = map[byte]int32{}
		b.mu.Unlock()
	case *packet.ContainerClose:
		b.mu.Lock()
		if b.window != nil && b.window.WindowID == p.WindowID {
			b.window = nil
		}
		b.mu.Unlock()
	case *packet.PlayerEnchantOptions:
		b.mu.Lock()
		b.enchantOptions = b.enchantOptions[:0]
		for _, o := range p.Options {
			b.enchantOptions = append(b.enchantOptions, int32(o.RecipeNetworkID))
		}
		b.mu.Unlock()
	case *packet.ItemStackResponse:
		b.mu.Lock()
		for _, r := range p.Responses {
			b.stackResponses[r.RequestID] = r
			for _, c := range r.ContainerInfo {
				for _, sl := range c.SlotInfo {
					if dyn, ok := c.Container.DynamicContainerID.Value(); ok {
						b.bundleStacks[[2]uint32{dyn, uint32(sl.Slot)}] = sl.StackNetworkID
						continue
					}
					b.stacks[[2]byte{c.Container.ContainerID, sl.Slot}] = sl.StackNetworkID
				}
			}
		}
		b.mu.Unlock()
		for _, r := range p.Responses {
			select {
			case b.stackReplies <- r.RequestID:
			default:
			}
		}
	case *packet.UpdateAttributes:
		if p.EntityRuntimeID == b.selfRuntime {
			b.mu.Lock()
			for _, a := range p.Attributes {
				b.attrs[a.Name] = a
			}
			if h, ok := b.attrs["minecraft:health"]; ok {
				b.dead = h.Value <= 0
			}
			b.mu.Unlock()
		}
	case *packet.SetHealth:
		b.mu.Lock()
		b.health = p.Health
		b.mu.Unlock()
	case *packet.CreativeContent:
		b.mu.Lock()
		for _, it := range p.Items {
			if name := b.itemNames[it.Item.NetworkID]; name != "" {
				if _, ok := b.creative[name]; !ok {
					b.creative[name] = it.CreativeItemNetworkID
				}
			}
			if _, ok := b.itemBlocks[it.Item.NetworkID]; !ok {
				b.itemBlocks[it.Item.NetworkID] = it.Item.BlockRuntimeID
			}
		}
		b.mu.Unlock()
	case *packet.CraftingData:
		b.mu.Lock()
		for _, r := range p.ShapedRecipes {
			b.recipes[r.RecipeID] = r.RecipeNetworkID
		}
		for _, r := range p.ShapelessRecipes {
			b.recipes[r.RecipeID] = r.RecipeNetworkID
		}
		for _, r := range p.SmithingTransformRecipes {
			b.recipes[r.RecipeID] = r.RecipeNetworkID
		}
		for _, r := range p.SmithingTrimRecipes {
			b.recipes[r.RecipeID] = r.RecipeNetworkID
		}
		// Recettes multiples (sans nom) : désignées par leur UUID, en minuscules.
		for _, r := range p.MultiRecipes {
			b.recipes[r.UUID.String()] = r.RecipeNetworkID
		}
		b.mu.Unlock()
	case *packet.BlockActorData:
		b.mu.Lock()
		if b.actorData == nil {
			b.actorData = map[protocol.BlockPos]map[string]any{}
		}
		b.actorData[p.Position] = p.NBTData
		b.mu.Unlock()
	case *packet.CommandOutput:
		select {
		case b.responses <- true:
		default:
		}
	case *packet.Text:
		select {
		case b.responses <- false:
		default:
		}
	}
}

// tickLoop envoie un PlayerAuthInput par tick de 50 ms, comme le vrai client. BDS fait vivre le joueur
// (effets, faim, chute) au rythme de ces paquets : quand la machine est chargée et que le minuteur saute
// des tops, les ticks en retard partent d'un coup pour garder 20 paquets par seconde en moyenne.
func (b *botSession) tickLoop() {
	t := time.NewTicker(50 * time.Millisecond)
	defer t.Stop()
	start := time.Now()
	var sent uint64
	for {
		select {
		case <-b.closed:
			return
		case <-t.C:
		}
		for due := uint64(time.Since(start) / (50 * time.Millisecond)); sent < due; sent++ {
			if !b.sendInput() {
				return
			}
		}
	}
}

// sendInput envoie le PlayerAuthInput du tick courant ; faux si la connexion est fermée.
func (b *botSession) sendInput() bool {
	b.mu.Lock()
	b.fallTick()
	moving, delta := b.walkTick()
	flags := protocol.NewInputFlags(packet.InputFlagCount)
	pk := &packet.PlayerAuthInput{
		Pitch: b.pitch, Yaw: b.yaw, HeadYaw: b.yaw, InteractPitch: b.pitch, InteractYaw: b.yaw, Position: b.pos,
		InputMode: packet.InputModeMouse, PlayMode: packet.PlayModeNormal, InteractionModel: 1,
		Tick: b.tick,
	}
	yaw, pitch := float64(b.yaw)*math.Pi/180, float64(b.pitch)*math.Pi/180
	pk.CameraOrientation = mgl32.Vec3{
		float32(-math.Sin(yaw) * math.Cos(pitch)), float32(-math.Sin(pitch)), float32(math.Cos(yaw) * math.Cos(pitch)),
	}
	if moving {
		// Forward key held, as the client sends it: BDS moves the player from these inputs.
		pk.MoveVector, pk.RawMoveVector, pk.AnalogueMoveVector = mgl32.Vec2{0, 1}, mgl32.Vec2{0, 1}, mgl32.Vec2{0, 1}
		flags.Set(packet.InputFlagUp)
	}
	if !moving && (b.surv.falling || b.surv.vx != 0 || b.surv.vz != 0) {
		// Velocity at the end of the tick during a fall or a knockback, as the real client sends it ("Pos Delta" in
		// the Mojang schema): BDS compares it with its own simulation.
		delta = mgl32.Vec3{b.surv.vx, b.surv.vy, b.surv.vz}
		if !b.surv.falling {
			delta[1] = 0
		}
	}
	pk.Delta = delta
	b.driveInput(pk, &flags)
	b.keysInput(pk, &flags)
	b.flyInput(pk, &flags)
	if b.teleportAck {
		flags.Set(packet.InputFlagHandledTeleport)
		b.teleportAck = false
	}
	if b.standing() {
		// Le vrai client signale ainsi le contact avec le sol ; mc-rs en tire OnGround, BDS le calcule.
		flags.Set(packet.InputFlagVerticalCollision)
	}
	if len(b.actions) > 0 {
		flags.Set(packet.InputFlagPerformBlockActions)
		pk.BlockActions = protocol.Option(b.actions)
		b.actions = nil
	}
	if b.interaction != nil {
		flags.Set(packet.InputFlagPerformItemInteraction)
		pk.ItemInteractionData = protocol.Option(*b.interaction)
		b.interaction = nil
	}
	if b.request != nil {
		flags.Set(packet.InputFlagPerformItemStackRequest)
		pk.ItemStackRequest = protocol.Option(*b.request)
		b.request = nil
	}
	if b.useAir != nil {
		// Comme le client : l'interaction part dans le PlayerAuthInput, avec le début d'usage de l'objet.
		flags.Set(packet.InputFlagPerformItemInteraction)
		flags.Set(packet.InputFlagStartUsingItem)
		pk.ItemInteractionData = protocol.Option(*b.useAir)
		b.useAir = nil
	}
	if b.sneaking {
		flags.Set(packet.InputFlagSneaking)
		flags.Set(packet.InputFlagSneakDown)
	}
	if b.sneakEdge {
		if b.sneaking {
			flags.Set(packet.InputFlagStartSneaking)
		} else {
			flags.Set(packet.InputFlagStopSneaking)
		}
		b.sneakEdge = false
	}
	pk.InputData = flags
	b.inputs = append(b.inputs, inputMark{Ms: b.ms(), Tick: b.tick})
	b.tick++
	// During a keys step the input leaves at once instead of at the next flush of the connection (every 50 ms, at
	// a phase of its own): the correction then reaches the bot before its next input on both servers.
	flush := b.keysHeld != nil
	b.mu.Unlock()
	if b.conn.WritePacket(pk) != nil {
		return false
	}
	return !flush || b.conn.Flush() == nil
}

// queueActions ajoute des actions de bloc au prochain PlayerAuthInput et attend qu'il soit parti. Au-delà
// de 5 s, la boucle des PlayerAuthInput est arrêtée (connexion perdue, veille de la machine) : le bot
// abandonne au lieu de bloquer le banc, et le harnais échoue sur ce qu'il a reçu.
func (b *botSession) queueActions(actions ...protocol.PlayerBlockAction) {
	b.mu.Lock()
	b.actions = append(b.actions, actions...)
	b.mu.Unlock()
	deadline := time.Now().Add(5 * time.Second)
	for time.Now().Before(deadline) {
		time.Sleep(10 * time.Millisecond)
		b.mu.Lock()
		empty := len(b.actions) == 0
		b.mu.Unlock()
		if empty {
			return
		}
	}
	log.Printf("[%s] actions de bloc jamais envoyées, connexion perdue ?", b.target)
	b.mu.Lock()
	b.actions = nil
	b.mu.Unlock()
}

// command envoie une commande comme le client (origine joueur) et attend sa réponse : un CommandOutput (BDS
// en envoie toujours un à la commande d'un joueur), ou à défaut des Text, puis 300 ms sans autre réponse pour
// que les messages qui suivent (destinataire d'un /give, d'un /tp) restent dans la fenêtre du harnais.
// L'UUID de la requête est tiré du nom du harnais et du rang de la commande, identique sur les deux serveurs :
// la réponse doit le renvoyer tel quel.
func (b *botSession) command(line string, id uuid.UUID) string {
	for len(b.responses) > 0 {
		<-b.responses
	}
	b.conn.WritePacket(&packet.CommandRequest{
		CommandLine:   line,
		CommandOrigin: protocol.CommandOrigin{Origin: protocol.CommandOriginPlayer, UUID: id},
		Version:       "latest",
	})
	deadline := time.After(3 * time.Second)
	output, any := false, false
	for !output {
		select {
		case isOutput := <-b.responses:
			output, any = isOutput, true
		case <-deadline:
			if !any {
				return fmt.Sprintf("/%s : aucune réponse en 3 s", line)
			}
			output = true
		}
	}
	for {
		select {
		case <-b.responses:
		case <-time.After(300 * time.Millisecond):
			return ""
		}
	}
}

// breakBlock casse un bloc : StartBreak, CrackBreak à chaque tick pendant ticks, puis PredictDestroyBlock et
// StopBreak (séquence du vrai client en cassage autoritatif serveur).
func (b *botSession) breakBlock(pos protocol.BlockPos, face int32, ticks int) {
	b.lookAt(faceCenter(pos, face))
	b.announceHeld()
	b.queueActions(protocol.PlayerBlockAction{Action: protocol.PlayerActionStartBreak, BlockPos: pos, Face: face})
	for range ticks {
		b.queueActions(protocol.PlayerBlockAction{Action: protocol.PlayerActionCrackBreak, BlockPos: pos, Face: face})
	}
	b.queueActions(protocol.PlayerBlockAction{Action: protocol.PlayerActionPredictDestroyBlock, BlockPos: pos, Face: face})
	b.queueActions(protocol.PlayerBlockAction{Action: protocol.PlayerActionStopBreak, BlockPos: pos, Face: face})
}

// heldItem : item du slot de barre sélectionné (fenêtre 0).
func (b *botSession) heldItem() protocol.ItemInstance {
	b.mu.Lock()
	defer b.mu.Unlock()
	return b.inv[[2]uint32{0, uint32(b.held)}]
}

// look oriente le regard (degrés ; tangage positif vers le bas).
func (b *botSession) look(pitch, yaw float32) {
	b.mu.Lock()
	b.pitch, b.yaw = pitch, yaw
	b.mu.Unlock()
}

// sneak baisse ou relève le joueur et attend que le PlayerAuthInput qui le signale soit parti.
func (b *botSession) sneak(on bool) string {
	b.mu.Lock()
	b.sneaking, b.sneakEdge = on, true
	b.mu.Unlock()
	deadline := time.Now().Add(5 * time.Second)
	for time.Now().Before(deadline) {
		time.Sleep(10 * time.Millisecond)
		b.mu.Lock()
		sent := !b.sneakEdge
		b.mu.Unlock()
		if sent {
			return ""
		}
	}
	return "PlayerAuthInput du changement de posture non envoyé en 5 s"
}

// useItemInAir clique dans le vide avec l'objet tenu (début de tension d'un arc) et attend que le
// PlayerAuthInput qui le porte soit parti.
func (b *botSession) useItemInAir() string {
	b.announceHeld()
	held := b.heldItem()
	b.mu.Lock()
	b.useAir = &protocol.UseItemTransactionData{
		ActionType: protocol.UseItemActionClickAir, TriggerType: protocol.TriggerTypePlayerInput,
		HotBarSlot: int32(b.held), HeldItem: held, Position: b.pos,
		BlockFace: -1, ClientPrediction: protocol.ClientPredictionSuccess,
	}
	b.mu.Unlock()
	deadline := time.Now().Add(5 * time.Second)
	for time.Now().Before(deadline) {
		time.Sleep(10 * time.Millisecond)
		b.mu.Lock()
		sent := b.useAir == nil
		b.mu.Unlock()
		if sent {
			return ""
		}
	}
	return "clic dans le vide jamais envoyé"
}

// releaseItem relâche l'objet en usage (tir de l'arc ; ReleaseItem, comme le client).
func (b *botSession) releaseItem() {
	held := b.heldItem()
	b.mu.Lock()
	data := &protocol.ReleaseItemTransactionData{
		ActionType: protocol.ReleaseItemActionRelease, HotBarSlot: int32(b.held), HeldItem: held, HeadPosition: b.pos,
	}
	b.mu.Unlock()
	b.conn.WritePacket(&packet.InventoryTransaction{TransactionData: data})
}

// selectHotbar change le slot tenu (MobEquipment, comme le client).
func (b *botSession) selectHotbar(slot int) {
	b.mu.Lock()
	b.held = slot
	b.mu.Unlock()
	b.announceHeld()
}

// announceHeld annonce l'objet tenu d'après le dernier inventaire reçu (MobEquipment), comme le client
// avant un clic : BDS compare l'objet de la transaction à celui qu'il croit en main (block_session.go).
func (b *botSession) announceHeld() {
	b.mu.Lock()
	slot := b.held
	item := b.inv[[2]uint32{0, uint32(slot)}]
	b.mu.Unlock()
	b.conn.WritePacket(&packet.MobEquipment{
		EntityRuntimeID: b.selfRuntime, NewItem: item, InventorySlot: byte(slot), HotBarSlot: byte(slot),
		WindowID: protocol.WindowIDInventory,
	})
	time.Sleep(100 * time.Millisecond)
}

// faceCenter : centre de la face d'un bloc, en coordonnées du monde (faces 0 à 5 : bas, haut, nord, sud,
// ouest, est).
func faceCenter(pos protocol.BlockPos, face int32) mgl32.Vec3 {
	c := mgl32.Vec3{float32(pos[0]) + 0.5, float32(pos[1]) + 0.5, float32(pos[2]) + 0.5}
	offsets := [6]mgl32.Vec3{{0, -0.5, 0}, {0, 0.5, 0}, {0, 0, -0.5}, {0, 0, 0.5}, {-0.5, 0, 0}, {0.5, 0, 0}}
	if face >= 0 && face < 6 {
		c = c.Add(offsets[face])
	}
	return c
}

// lookAt tourne le regard vers un point et laisse partir quelques PlayerAuthInput. BDS refuse une pose ou
// un cassage hors du regard (player-movement-action-direction-threshold) ; mc-rs ne le vérifie pas.
func (b *botSession) lookAt(target mgl32.Vec3) {
	b.mu.Lock()
	d := target.Sub(b.pos)
	b.yaw = float32(math.Atan2(float64(-d.X()), float64(d.Z())) * 180 / math.Pi)
	b.pitch = float32(-math.Atan2(float64(d.Y()), math.Hypot(float64(d.X()), float64(d.Z()))) * 180 / math.Pi)
	b.mu.Unlock()
	time.Sleep(200 * time.Millisecond)
}

// placeBlock clique sur la face d'un bloc avec l'item tenu (InventoryTransaction UseItem, ClickBlock).
func (b *botSession) placeBlock(pos protocol.BlockPos, face int32) {
	b.lookAt(faceCenter(pos, face))
	b.announceHeld()
	held := b.heldItem()
	b.mu.Lock()
	playerPos := b.pos
	b.mu.Unlock()
	clicked, _ := b.cur().block(pos[0], pos[1], pos[2])
	b.conn.WritePacket(&packet.InventoryTransaction{
		TransactionData: &protocol.UseItemTransactionData{
			ActionType:       protocol.UseItemActionClickBlock,
			TriggerType:      protocol.TriggerTypePlayerInput,
			BlockPosition:    pos,
			BlockFace:        face,
			HotBarSlot:       int32(b.held),
			HeldItem:         held,
			Position:         playerPos,
			ClickedPosition:  faceCenter(pos, face).Sub(mgl32.Vec3{float32(pos[0]), float32(pos[1]), float32(pos[2])}),
			BlockRuntimeID:   clicked,
			ClientPrediction: protocol.ClientPredictionSuccess,
		},
	})
}

// requestRespawn joue le bouton « Réapparaître » comme le vrai client : Respawn à l'état
// « prêt côté client », attente du Respawn « prêt à réapparaître » du serveur, puis
// PlayerAction Respawn. BDS ignore le PlayerAction reçu avant d'avoir envoyé cet état 1.
func (b *botSession) requestRespawn() {
	b.mu.Lock()
	b.respawnReady, b.respawnRequested = false, true
	b.mu.Unlock()
	b.conn.WritePacket(&packet.Respawn{State: packet.RespawnStateClientReadyToSpawn, EntityRuntimeID: b.selfRuntime})
	deadline := time.Now().Add(10 * time.Second)
	for time.Now().Before(deadline) {
		b.mu.Lock()
		ready := b.respawnReady
		b.mu.Unlock()
		if ready {
			break
		}
		time.Sleep(20 * time.Millisecond)
	}
	b.conn.WritePacket(&packet.PlayerAction{EntityRuntimeID: b.selfRuntime, ActionType: protocol.PlayerActionRespawn})
}

// sameBlock : l'état de bloc `state` (« nom » ou « nom[propriétés] ») est-il celui du bloc `name` ?
func sameBlock(state, name string) bool {
	return state == name || strings.HasPrefix(state, name+"[")
}

// itemText : « minecraft:nom xN » (+ méta, + état de bloc nommé).
func (b *botSession) itemText(it protocol.ItemInstance, pal *blockPalette) string {
	if it.Stack.NetworkID == 0 {
		return "air"
	}
	name := b.itemNames[it.Stack.NetworkID]
	if name == "" {
		name = fmt.Sprintf("item %d", it.Stack.NetworkID)
	}
	var extra []string
	if it.Stack.MetadataValue != 0 {
		extra = append(extra, fmt.Sprintf("meta %d", it.Stack.MetadataValue))
	}
	// Sans hachage (mc-rs), l'état 0 de la palette est un vrai bloc (la terre cuite cyan, premier par ordre de
	// hachage) : il n'est nommé que pour l'objet du même nom, les autres objets portent 0 sans bloc.
	if pal != nil && (it.Stack.BlockRuntimeID != 0 || (!b.hashes && sameBlock(pal.blockState(0, false), name))) {
		extra = append(extra, "bloc "+pal.blockState(uint32(it.Stack.BlockRuntimeID), b.hashes))
	}
	if len(it.Stack.NBTData) > 0 {
		nbt := it.Stack.NBTData
		// Numéro de conteneur d'un sac : compteur du serveur, qui dépend des sacs donnés avant (harnais lancés seuls
		// ou dans la suite) ; seule sa présence se compare.
		if _, ok := nbt["bundle_id"]; ok {
			nbt = maps.Clone(nbt)
			nbt["bundle_id"] = "$bundle"
		}
		extra = append(extra, fmt.Sprintf("nbt %v", nbt))
	}
	s := fmt.Sprintf("%s x%d", name, it.Stack.Count)
	if len(extra) > 0 {
		s += " (" + strings.Join(extra, ", ") + ")"
	}
	return s
}

// noteStack retient l'identifiant de pile d'une case reçue : inventaire (sous ses noms de barre, d'inventaire et
// combiné, comme scenario.go) ou fenêtre ouverte. Appelé sous b.mu.
func (b *botSession) noteStack(window, slot uint32, id int32) {
	switch {
	case window == protocol.WindowIDInventory:
		if slot < 9 {
			b.stacks[[2]byte{protocol.ContainerHotBar, byte(slot)}] = id
		} else {
			b.stacks[[2]byte{protocol.ContainerInventory, byte(slot)}] = id
		}
		b.stacks[[2]byte{protocol.ContainerCombinedHotBarAndInventory, byte(slot)}] = id
	case b.window != nil && window == uint32(b.window.WindowID):
		b.windowStacks[byte(slot)] = id
	}
}

// stackRequest envoie une demande de pile avec le prochain PlayerAuthInput (identifiants -1, -3, -5… comme le
// client) et attend sa réponse 3 s. Une case sans identifiant connu prend celui reçu pour la fenêtre ouverte.
func (b *botSession) stackRequest(actions []stackAction) bool {
	b.mu.Lock()
	if b.requestID == 0 {
		b.requestID = 1
	}
	b.requestID -= 2
	id := b.requestID
	stackOf := func(container, slot byte) int32 {
		if v, ok := b.stacks[[2]byte{container, slot}]; ok {
			return v
		}
		return b.windowStacks[slot]
	}
	recipeOf := func(name string) uint32 {
		if v, ok := b.recipes[name]; ok {
			return v
		}
		log.Printf("[%s] recette inconnue : %s", b.target, name)
		return 0
	}
	// craft_creative désigné par le nom de l'objet (result) : entrée créative du serveur joué.
	actions = slices.Clone(actions)
	for i, a := range actions {
		if a.Type == "craft_creative" && a.Result != "" {
			actions[i].Creative = b.creative[a.Result]
		}
	}
	bundles := &bundleLookup{
		id: func(container, slot byte) (uint32, bool) {
			v, ok := b.inv[stackSlot(container, slot)].Stack.NBTData["bundle_id"].(int32)
			return uint32(v), ok
		},
		stack: func(bundleID uint32, slot byte) int32 { return b.bundleStacks[[2]uint32{bundleID, uint32(slot)}] },
	}
	req := buildStackRequest(id, actions, stackOf, b.enchantOptions, recipeOf, bundles)
	b.request = &req
	// Comme le client, le bot applique ses gestes dès l'envoi ; les InventorySlot du serveur passent ensuite
	// par-dessus, et un refus rend l'inventaire d'avant.
	before := maps.Clone(b.inv)
	b.predictStacks(actions)
	b.mu.Unlock()
	deadline := time.After(3 * time.Second)
	for {
		select {
		case got := <-b.stackReplies:
			if got == id {
				b.mu.Lock()
				if resp := b.stackResponses[id]; resp.Status == protocol.ItemStackResponseStatusOK {
					b.applyStackResponse(resp)
				} else {
					b.inv = before
				}
				b.mu.Unlock()
				return true
			}
		case <-deadline:
			return false
		}
	}
}

// openInventory ouvre l'inventaire comme la touche du client (Interact « ouvrir l'inventaire ») et attend le
// ContainerOpen du serveur. BDS refuse les demandes de pile sur l'inventaire tant qu'il n'est pas ouvert.
func (b *botSession) openInventory() string {
	b.conn.WritePacket(&packet.Interact{ActionType: packet.InteractActionOpenInventory, TargetEntityRuntimeID: b.selfRuntime})
	deadline := time.Now().Add(3 * time.Second)
	for time.Now().Before(deadline) {
		b.mu.Lock()
		open := b.window != nil
		b.mu.Unlock()
		if open {
			return ""
		}
		time.Sleep(20 * time.Millisecond)
	}
	return "inventaire : aucun ContainerOpen en 3 s"
}

// stackSlot : emplacement du modèle d'inventaire pour un conteneur de demande de pile. Barre (28),
// inventaire (29) et inventaire combiné (12) sont la fenêtre 0, l'armure (6) la fenêtre 120 et la main
// secondaire (34) la fenêtre 119 ; les autres (grille, objet créé) gardent leur numéro décalé de 1000,
// hors des fenêtres comparées.
func stackSlot(container, slot byte) [2]uint32 {
	switch container {
	case protocol.ContainerHotBar, protocol.ContainerInventory, protocol.ContainerCombinedHotBarAndInventory:
		return [2]uint32{protocol.WindowIDInventory, uint32(slot)}
	case protocol.ContainerArmor:
		return [2]uint32{protocol.WindowIDArmour, uint32(slot)}
	case protocol.ContainerOffhand:
		return [2]uint32{protocol.WindowIDOffHand, uint32(slot)}
	}
	return [2]uint32{1000 + uint32(container), uint32(slot)}
}

// slotKey donne la case du modèle d'inventaire visée par une demande de pile. Les cases d'un four ouvert
// (ingrédient, combustible, résultat) sont celles de sa fenêtre, que le serveur remplit par InventorySlot : sans
// elles, les lingots repris au four n'entraient pas dans le modèle, et seul BDS les y remettait (inventaire
// renvoyé à l'ouverture de l'établi suivant). Appelé sous b.mu.
func (b *botSession) slotKey(container, slot byte) [2]uint32 {
	switch container {
	case protocol.ContainerFurnaceFuel, protocol.ContainerFurnaceIngredient, protocol.ContainerFurnaceResult,
		protocol.ContainerBlastFurnaceIngredient, protocol.ContainerSmokerIngredient:
		if b.window != nil {
			return [2]uint32{uint32(b.window.WindowID), uint32(slot)}
		}
	}
	return stackSlot(container, slot)
}

// predictStacks applique au modèle d'inventaire les gestes d'une demande, comme le client qui les prédit
// (BDS ne renvoie ensuite que les quantités, dans la réponse). Appelé sous b.mu.
func (b *botSession) predictStacks(actions []stackAction) {
	byName := map[string]int32{}
	for id, name := range b.itemNames {
		byName[name] = id
	}
	created := stackSlot(protocol.ContainerCreatedOutput, 50)
	for _, a := range actions {
		switch a.Type {
		case "place", "take":
			src, dst := b.slotKey(a.Src[0], a.Src[1]), b.slotKey(a.Dst[0], a.Dst[1])
			moved := b.inv[src]
			if moved.Stack.NetworkID == 0 {
				continue
			}
			left := moved
			left.Stack.Count -= uint16(a.Count)
			if left.Stack.Count == 0 {
				left = protocol.ItemInstance{}
			}
			b.inv[src] = left
			to := b.inv[dst]
			if to.Stack.NetworkID == 0 {
				to = moved
				to.Stack.Count = 0
			}
			to.Stack.Count += uint16(a.Count)
			b.inv[dst] = to
		case "swap":
			src, dst := b.slotKey(a.Src[0], a.Src[1]), b.slotKey(a.Dst[0], a.Dst[1])
			b.inv[src], b.inv[dst] = b.inv[dst], b.inv[src]
		case "consume", "drop", "destroy":
			src := b.slotKey(a.Src[0], a.Src[1])
			it := b.inv[src]
			if it.Stack.Count <= uint16(a.Count) {
				it = protocol.ItemInstance{}
			} else {
				it.Stack.Count -= uint16(a.Count)
			}
			b.inv[src] = it
		case "craft_results", "craft_creative":
			id, ok := byName[a.Result]
			if !ok {
				continue
			}
			var it protocol.ItemInstance
			it.Stack.NetworkID = id
			it.Stack.BlockRuntimeID = b.itemBlocks[id]
			it.Stack.Count = uint16(a.Count)
			b.inv[created] = it
		}
	}
}

// applyStackResponse reporte au modèle d'inventaire les quantités et identifiants de pile d'une réponse
// acceptée. Appelé sous b.mu.
func (b *botSession) applyStackResponse(resp protocol.ItemStackResponse) {
	for _, c := range resp.ContainerInfo {
		for _, sl := range c.SlotInfo {
			k := b.slotKey(c.Container.ContainerID, sl.Slot)
			it := b.inv[k]
			if sl.Count == 0 {
				it = protocol.ItemInstance{}
			} else {
				it.Stack.Count = uint16(sl.Count)
			}
			it.StackNetworkID = sl.StackNetworkID
			b.inv[k] = it
		}
	}
}

// closeWindow ferme la fenêtre ouverte comme le client (ContainerClose, fermeture côté client).
func (b *botSession) closeWindow() {
	b.mu.Lock()
	w := b.window
	b.mu.Unlock()
	if w == nil {
		return
	}
	b.conn.WritePacket(&packet.ContainerClose{WindowID: w.WindowID, ContainerType: w.ContainerType})
	// Attend la confirmation du serveur (3 s au plus), pour qu'elle tombe dans la fenêtre du harnais.
	deadline := time.Now().Add(3 * time.Second)
	for time.Now().Before(deadline) {
		b.mu.Lock()
		open := b.window != nil
		b.mu.Unlock()
		if !open {
			return
		}
		time.Sleep(20 * time.Millisecond)
	}
}

// toggleCrafterSlot : case d'un crafteur activée ou désactivée depuis sa fenêtre ([x, y, z, case, 1 désactive]).
func (b *botSession) toggleCrafterSlot(c [5]int32) {
	b.conn.WritePacket(&packet.PlayerToggleCrafterSlotRequest{PosX: c[0], PosY: c[1], PosZ: c[2], Slot: byte(c[3]), Disabled: c[4] != 0})
}

// useBlock clique l'item tenu sur la face d'un bloc par le PlayerAuthInput suivant (ItemInteractionData) et
// attend qu'il soit parti, comme queueActions.
func (b *botSession) useBlock(pos protocol.BlockPos, face int32, at *[3]float32) {
	corner := mgl32.Vec3{float32(pos[0]), float32(pos[1]), float32(pos[2])}
	target := faceCenter(pos, face)
	if at != nil {
		target = corner.Add(mgl32.Vec3{at[0], at[1], at[2]})
	}
	b.lookAt(target)
	// Le regard part d'abord dans quelques PlayerAuthInput : BDS vérifie le clic d'après la rotation déjà reçue.
	time.Sleep(150 * time.Millisecond)
	held := b.heldItem()
	clicked, _ := b.cur().block(pos[0], pos[1], pos[2])
	b.mu.Lock()
	b.interaction = &protocol.UseItemTransactionData{
		ActionType:       protocol.UseItemActionClickBlock,
		TriggerType:      protocol.TriggerTypePlayerInput,
		BlockPosition:    pos,
		BlockFace:        face,
		HotBarSlot:       int32(b.held),
		HeldItem:         held,
		Position:         b.pos,
		ClickedPosition:  target.Sub(corner),
		BlockRuntimeID:   clicked,
		ClientPrediction: protocol.ClientPredictionSuccess,
	}
	b.mu.Unlock()
	deadline := time.Now().Add(5 * time.Second)
	for time.Now().Before(deadline) {
		time.Sleep(10 * time.Millisecond)
		b.mu.Lock()
		sent := b.interaction == nil
		b.mu.Unlock()
		if sent {
			return
		}
	}
	log.Printf("[%s] clic jamais envoyé, connexion perdue ?", b.target)
}

// editSign renvoie le texte d'une face de panneau comme le client à la fermeture de l'éditeur : BlockActorData
// avec la NBT de la tuile reçue en dernier, dont seul le texte de la face éditée change (PMMP
// `InGamePacketHandler::handleBlockActorData` lit FrontText, puis BackText si le recto n'a pas changé).
// writeBookPage écrit une page du livre et plume tenu, comme le client qui tape sur une page (BookEdit,
// action ReplacePage : le client n'envoie rien en ouvrant une page vierge, PMMP crée les pages manquantes).
func (b *botSession) writeBookPage(page int32, text string, add bool) {
	b.mu.Lock()
	slot := int32(b.held)
	b.mu.Unlock()
	action := uint32(packet.BookActionReplacePage)
	if add {
		action = packet.BookActionAddPage
	}
	b.conn.WritePacket(&packet.BookEdit{
		InventorySlot: slot, ActionType: action, PageNumber: page, Text: text,
	})
}

// turnLecternPage tourne la page d'un livre posé sur un pupitre, comme le client (LecternUpdate).
func (b *botSession) turnLecternPage(pos protocol.BlockPos, page, count int32) {
	b.conn.WritePacket(&packet.LecternUpdate{Page: byte(page), PageCount: byte(count), Position: pos})
}

func (b *botSession) editSign(pos protocol.BlockPos, back bool, text string) {
	side := "FrontText"
	if back {
		side = "BackText"
	}
	b.mu.Lock()
	nbt := map[string]any{}
	for k, v := range b.actorData[pos] {
		nbt[k] = v
	}
	b.mu.Unlock()
	if len(nbt) == 0 {
		nbt = map[string]any{"id": "Sign", "x": pos[0], "y": pos[1], "z": pos[2], "isMovable": byte(1)}
	}
	for _, key := range []string{"FrontText", "BackText"} {
		face := map[string]any{}
		if old, ok := nbt[key].(map[string]any); ok {
			for k, v := range old {
				face[k] = v
			}
		}
		if _, ok := face["Text"]; !ok {
			face["Text"] = ""
		}
		if key == side {
			face["Text"] = text
		}
		nbt[key] = face
	}
	b.conn.WritePacket(&packet.BlockActorData{Position: pos, NBTData: nbt})
}
