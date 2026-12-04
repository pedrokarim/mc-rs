package main

import (
	"context"
	"fmt"
	"log"
	"math"
	"net"
	"strings"
	"sync"
	"time"

	"github.com/go-gl/mathgl/mgl32"
	"github.com/google/uuid"
	"github.com/sandertv/gophertunnel/minecraft"
	"github.com/sandertv/gophertunnel/minecraft/protocol"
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

	recMu   sync.Mutex
	records []dirRecord
	remote  string

	world *worldModel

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
	inv     map[[2]uint32]protocol.ItemInstance
	held    int
	attrs   map[string]protocol.Attribute
	health  int32
	dead    bool
	// teleportAck : MovePlayer reçu, à acquitter par InputFlagHandledTeleport au PlayerAuthInput suivant.
	// Tant qu'il ne l'est pas, BDS ignore les actions du joueur (même règle que scenario.go).
	teleportAck bool
	// respawnReady : Respawn « prêt à réapparaître » (état 1) reçu du serveur.
	respawnReady bool
	itemNames    map[int32]string
	recipes      map[string]uint32 // nom de recette → identifiant réseau (CraftingData)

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
}

func (b *botSession) ms() uint64 { return uint64(time.Since(b.start).Milliseconds()) }

// dialBot se connecte, fait le spawn et lance la lecture et l'envoi des PlayerAuthInput.
func dialBot(target, network, addr string, src oauth2.TokenSource, hashes bool) (*botSession, error) {
	b := &botSession{
		target: target, hashes: hashes, start: time.Now(), world: newWorldModel(),
		inv: map[[2]uint32]protocol.ItemInstance{}, attrs: map[string]protocol.Attribute{},
		responses: make(chan bool, 64), closed: make(chan struct{}), recipes: map[string]uint32{},
		stacks: map[[2]byte]int32{}, windowStacks: map[byte]int32{}, stackReplies: make(chan int32, 16),
	}
	dialer := minecraft.Dialer{
		TokenSource: src,
		PacketFunc: func(h packet.Header, payload []byte, from, _ net.Addr) {
			b.recMu.Lock()
			b.records = append(b.records, dirRecord{
				record: record{ms: b.ms(), id: h.PacketID, payload: append([]byte(nil), payload...)},
				src:    from.String(),
			})
			b.recMu.Unlock()
		},
	}
	var err error
	// La connexion NetherNet expire parfois : trois essais (comme `drops`).
	for attempt := 1; attempt <= 3; attempt++ {
		if b.conn, err = dialer.DialTimeout(network, addr, time.Minute); err == nil {
			break
		}
		log.Printf("[%s] connexion, essai %d : %v", target, attempt, err)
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
	id := b.conn.IdentityData()
	b.name, b.xuid, b.identity = id.DisplayName, id.XUID, id.Identity
	b.itemNames = map[int32]string{}
	for _, e := range gd.Items {
		b.itemNames[int32(e.RuntimeID)] = e.Name
	}
	go b.readLoop()
	go b.tickLoop()
	return b, nil
}

func (b *botSession) close() {
	select {
	case <-b.closed:
	default:
		close(b.closed)
	}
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

func (b *botSession) readLoop() {
	for {
		pk, err := b.conn.ReadPacket()
		if err != nil {
			select {
			case <-b.closed:
			default:
				log.Printf("[%s] lecture : %v", b.target, err)
			}
			return
		}
		b.handle(pk)
	}
}

func (b *botSession) handle(pk packet.Packet) {
	switch p := pk.(type) {
	case *packet.LevelChunk:
		if p.Dimension != 0 {
			return
		}
		count := int(p.SubChunkCount)
		_, limited := p.SubChunkLimit.Value()
		if err := b.world.levelChunk(p.Position[0], p.Position[1], count, p.RawPayload); err != nil {
			log.Printf("[%s] LevelChunk %v : %v", b.target, p.Position, err)
		}
		if count == 0 || limited {
			// Mode requête (BDS) : le vrai client demande ensuite chaque sous-chunk.
			offsets := make([]protocol.SubChunkOffset, 0, 24)
			for y := overworldMinSub; y < overworldMinSub+24; y++ {
				offsets = append(offsets, protocol.SubChunkOffset{0, int8(y), 0})
			}
			b.conn.WritePacket(&packet.SubChunkRequest{
				Dimension: 0,
				Position:  protocol.SubChunkPos{p.Position[0], 0, p.Position[1]},
				Offsets:   offsets,
			})
		}
	case *packet.SubChunk:
		for _, e := range p.SubChunkEntries {
			payload, _ := e.RawPayload.Value()
			x := p.Position[0] + int32(e.Offset[0])
			y := p.Position[1] + int32(e.Offset[1])
			z := p.Position[2] + int32(e.Offset[2])
			if err := b.world.subChunkEntry(x, y, z, e.Result, payload); err != nil {
				log.Printf("[%s] SubChunk (%d, %d, %d) : %v", b.target, x, y, z, err)
			}
		}
	case *packet.UpdateBlock:
		if p.Layer == 0 {
			b.world.setBlock(p.Position[0], p.Position[1], p.Position[2], p.NewBlockRuntimeID)
		}
	case *packet.UpdateSubChunkBlocks:
		for _, e := range p.Blocks {
			b.world.setBlock(e.BlockPos[0], e.BlockPos[1], e.BlockPos[2], e.BlockRuntimeID)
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
			if p.State == packet.RespawnStateReadyToSpawn {
				b.respawnReady = true
			}
			b.mu.Unlock()
		}
	case *packet.InventoryContent:
		b.mu.Lock()
		for i, it := range p.Content {
			b.inv[[2]uint32{p.WindowID, uint32(i)}] = it
			b.noteStack(p.WindowID, uint32(i), it.StackNetworkID)
		}
		b.mu.Unlock()
	case *packet.InventorySlot:
		b.mu.Lock()
		b.inv[[2]uint32{p.WindowID, p.Slot}] = p.NewItem
		b.noteStack(p.WindowID, p.Slot, p.NewItem.StackNetworkID)
		b.mu.Unlock()
	case *packet.ContainerOpen:
		b.mu.Lock()
		b.window = p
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
			for _, c := range r.ContainerInfo {
				for _, sl := range c.SlotInfo {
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

// tickLoop envoie un PlayerAuthInput toutes les 50 ms, comme le vrai client.
func (b *botSession) tickLoop() {
	t := time.NewTicker(50 * time.Millisecond)
	defer t.Stop()
	for {
		select {
		case <-b.closed:
			return
		case <-t.C:
		}
		b.mu.Lock()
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
		if b.teleportAck {
			flags.Set(packet.InputFlagHandledTeleport)
			b.teleportAck = false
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
		pk.InputData = flags
		b.tick++
		b.mu.Unlock()
		if err := b.conn.WritePacket(pk); err != nil {
			return
		}
	}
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

// selectHotbar change le slot tenu (MobEquipment, comme le client).
func (b *botSession) selectHotbar(slot int) {
	b.mu.Lock()
	b.held = slot
	item := b.inv[[2]uint32{0, uint32(slot)}]
	b.mu.Unlock()
	b.conn.WritePacket(&packet.MobEquipment{
		EntityRuntimeID: b.selfRuntime, NewItem: item, InventorySlot: byte(slot), HotBarSlot: byte(slot),
		WindowID: protocol.WindowIDInventory,
	})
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
	held := b.heldItem()
	b.mu.Lock()
	playerPos := b.pos
	b.mu.Unlock()
	clicked, _ := b.world.block(pos[0], pos[1], pos[2])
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
	b.respawnReady = false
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

// waitChunks attend que les chunks dans le rayon donné autour du joueur aient tous leurs sous-chunks.
func (b *botSession) waitChunks(radius int32, timeout time.Duration) bool {
	deadline := time.Now().Add(timeout)
	for time.Now().Before(deadline) {
		b.mu.Lock()
		cx, cz := int32(math.Floor(float64(b.pos[0])))>>4, int32(math.Floor(float64(b.pos[2])))>>4
		b.mu.Unlock()
		ok := true
		for x := cx - radius; x <= cx+radius && ok; x++ {
			for z := cz - radius; z <= cz+radius && ok; z++ {
				ok = b.world.hasColumn(x, z)
			}
		}
		if ok {
			return true
		}
		time.Sleep(100 * time.Millisecond)
	}
	return false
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
	if it.Stack.BlockRuntimeID != 0 && pal != nil {
		extra = append(extra, "bloc "+pal.blockState(uint32(it.Stack.BlockRuntimeID), b.hashes))
	}
	if len(it.Stack.NBTData) > 0 {
		extra = append(extra, fmt.Sprintf("nbt %v", it.Stack.NBTData))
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
	req := buildStackRequest(id, actions, stackOf, b.enchantOptions, recipeOf)
	b.request = &req
	b.mu.Unlock()
	deadline := time.After(3 * time.Second)
	for {
		select {
		case got := <-b.stackReplies:
			if got == id {
				return true
			}
		case <-deadline:
			return false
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
}

// toggleCrafterSlot : case d'un crafteur activée ou désactivée depuis sa fenêtre ([x, y, z, case, 1 désactive]).
func (b *botSession) toggleCrafterSlot(c [5]int32) {
	b.conn.WritePacket(&packet.PlayerToggleCrafterSlotRequest{PosX: c[0], PosY: c[1], PosZ: c[2], Slot: byte(c[3]), Disabled: c[4] != 0})
}

// useBlock clique l'item tenu sur la face d'un bloc par le PlayerAuthInput suivant (ItemInteractionData) et
// attend qu'il soit parti, comme queueActions.
func (b *botSession) useBlock(pos protocol.BlockPos, face int32) {
	b.lookAt(faceCenter(pos, face))
	// Le regard part d'abord dans quelques PlayerAuthInput : BDS vérifie le clic d'après la rotation déjà reçue.
	time.Sleep(150 * time.Millisecond)
	held := b.heldItem()
	clicked, _ := b.world.block(pos[0], pos[1], pos[2])
	b.mu.Lock()
	b.interaction = &protocol.UseItemTransactionData{
		ActionType:       protocol.UseItemActionClickBlock,
		TriggerType:      protocol.TriggerTypePlayerInput,
		BlockPosition:    pos,
		BlockFace:        face,
		HotBarSlot:       int32(b.held),
		HeldItem:         held,
		Position:         b.pos,
		ClickedPosition:  faceCenter(pos, face).Sub(mgl32.Vec3{float32(pos[0]), float32(pos[1]), float32(pos[2])}),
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
