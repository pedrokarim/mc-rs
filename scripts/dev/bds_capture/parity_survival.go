package main

import (
	"context"
	"fmt"
	"log"
	"math"
	"net"
	"os"
	"time"

	"github.com/go-gl/mathgl/mgl32"
	"github.com/sandertv/gophertunnel/minecraft"
	"github.com/sandertv/gophertunnel/minecraft/protocol"
	"github.com/sandertv/gophertunnel/minecraft/protocol/packet"
	"golang.org/x/oauth2"
)

// Étapes du banc écrites pour les suites de survie (`harnesses/3x-survie-*.json`) : chute, repas, attaque d'une
// entité, reconnexion du joueur et redémarrage du serveur sur le même monde. Le bot de parity_bot.go n'y gagne
// que des points d'accroche : survivalState, trackEntities (dans handle), fallTick (dans sendInput).

// survivalState : ce que les étapes de survie suivent en plus du bot.
type survivalState struct {
	// Paramètres de connexion, repris par redial.
	network, addr string
	token         oauth2.TokenSource
	// Chute en cours (étape fall) et vitesse verticale, en blocs par tick.
	falling bool
	vy      float32
	// Entités connues, par identifiant d'exécution (AddActor, AddPlayer, déplacements, RemoveActor).
	entities map[uint64]*survEntity
	// Identifiants du joueur dans les sessions précédentes (reconnexion), normalisés eux aussi en $self.
	formerRuntime []uint64
	formerUnique  []int64
	// Dimension du joueur (ChangeDimension) : 0 Overworld, 1 Nether, 2 End.
	dimension int32
	// Second joueur (étape player2), connecté hors ligne.
	second *botSession
	// Repas terminé par le serveur (CompletedUsingItem, BDS) depuis le début de l'étape eat.
	mealCompleted bool
}

type survEntity struct {
	typ string
	pos mgl32.Vec3
}

// trackEntities suit les entités et les corrections de mouvement ; appelé au début de handle.
func (b *botSession) trackEntities(pk packet.Packet) {
	b.mu.Lock()
	defer b.mu.Unlock()
	if b.surv.entities == nil {
		b.surv.entities = map[uint64]*survEntity{}
	}
	switch p := pk.(type) {
	case *packet.CompletedUsingItem:
		b.surv.mealCompleted = true
	case *packet.AddActor:
		b.surv.entities[p.EntityRuntimeID] = &survEntity{typ: p.EntityType, pos: p.Position}
	case *packet.AddPlayer:
		b.surv.entities[p.EntityRuntimeID] = &survEntity{typ: "minecraft:player", pos: p.Position.Sub(mgl32.Vec3{0, 1.62, 0})}
	case *packet.MoveActorAbsolute:
		if e := b.surv.entities[p.EntityRuntimeID]; e != nil {
			e.pos = p.Position
		}
	case *packet.MoveActorDelta:
		if e := b.surv.entities[p.EntityRuntimeID]; e != nil {
			for i, v := range []protocol.Optional[float32]{p.PositionX, p.PositionY, p.PositionZ} {
				if c, ok := v.Value(); ok {
					e.pos[i] = c
				}
			}
		}
	case *packet.MovePlayer:
		if e := b.surv.entities[p.EntityRuntimeID]; e != nil {
			e.pos = p.Position.Sub(mgl32.Vec3{0, 1.62, 0})
		}
	case *packet.RemoveActor:
		for id, e := range b.surv.entities {
			if int64(id) == p.EntityUniqueID || e == nil {
				delete(b.surv.entities, id)
			}
		}
	case *packet.ChangeDimension:
		// Comme le client : position d'arrivée, fin de l'écran de chargement, puis PlayerAction « changement de
		// dimension terminé », sans quoi le serveur garde le joueur en transit.
		b.pos = p.Position
		b.surv.dimension = p.Dimension
		b.surv.falling = false
		// L'écran de chargement porte l'identifiant reçu dans ChangeDimension (BDS ignore sinon la fin du chargement
		// et ne répond plus aux commandes du joueur).
		go func(conn *minecraft.Conn, runtime uint64, screen protocol.Optional[uint32]) {
			time.Sleep(time.Second)
			conn.WritePacket(&packet.ServerBoundLoadingScreen{Type: packet.LoadingScreenTypeStart, LoadingScreenID: screen})
			conn.WritePacket(&packet.ServerBoundLoadingScreen{Type: packet.LoadingScreenTypeEnd, LoadingScreenID: screen})
			conn.WritePacket(&packet.PlayerAction{EntityRuntimeID: runtime, ActionType: protocol.PlayerActionDimensionChangeDone})
		}(b.conn, b.selfRuntime, p.LoadingScreenID)
	case *packet.CorrectPlayerMovePrediction:
		// BDS simule la chute lui-même : la vitesse corrigée remplace celle du bot.
		if p.PredictionType == packet.PredictionTypePlayer {
			b.surv.vy = p.Delta.Y()
		}
	}
}

// fallTick applique la gravité du client (vitesse - 0,08 puis × 0,98 par tick) pendant une chute, jusqu'au
// premier bloc plein sous les pieds ; appelé sous b.mu avant chaque PlayerAuthInput.
func (b *botSession) fallTick() {
	if !b.surv.falling {
		return
	}
	feet := b.pos.Sub(mgl32.Vec3{0, 1.62, 0})
	next := feet.Y() + b.surv.vy
	x, z := int32(math.Floor(float64(feet.X()))), int32(math.Floor(float64(feet.Z())))
	for y := int32(math.Floor(float64(feet.Y()) - 0.001)); float32(y)+1 > next-1 && y > -64; y-- {
		id, ok := b.world.block(x, y, z)
		if ok && b.palette != nil && b.palette.blockState(id, b.hashes) != "minecraft:air" && !isLiquid(b.palette.blockState(id, b.hashes)) {
			if top := float32(y) + 1; next <= top {
				b.pos[1] = top + 1.62
				b.surv.falling, b.surv.vy = false, 0
				return
			}
			break
		}
	}
	b.pos[1] = next + 1.62
	b.surv.vy = (b.surv.vy - 0.08) * 0.98
}

func isLiquid(state string) bool {
	for _, l := range []string{"minecraft:water", "minecraft:flowing_water", "minecraft:lava", "minecraft:flowing_lava"} {
		if len(state) >= len(l) && state[:len(l)] == l {
			return true
		}
	}
	return false
}

// fall laisse tomber le joueur jusqu'au sol (au plus 10 s).
func (b *botSession) fall() string {
	b.mu.Lock()
	b.surv.falling, b.surv.vy = true, 0
	b.mu.Unlock()
	deadline := time.Now().Add(10 * time.Second)
	for time.Now().Before(deadline) {
		time.Sleep(50 * time.Millisecond)
		b.mu.Lock()
		falling := b.surv.falling
		b.mu.Unlock()
		if !falling {
			return ""
		}
	}
	b.mu.Lock()
	b.surv.falling = false
	b.mu.Unlock()
	return "chute : sol non atteint en 10 s"
}

// eat mange ou boit l'objet tenu comme le client : clic dans le vide (début d'usage), puis attente de la fin de
// l'usage. BDS termine l'usage lui-même au bout de sa durée (32 ticks pour la plupart des aliments, des potions
// et du lait, 16 pour les algues séchées, 40 pour la fiole de miel) et l'annonce par CompletedUsingItem ; un
// second clic y commencerait un autre usage. Le second clic n'est envoyé que si rien n'est arrivé en 2,6 s :
// c'est la fin d'usage de PMMP (InGamePacketHandler::handleUseItemTransaction, ACTION_CLICK_AIR pendant
// isUsingItem, consumeHeldItem).
func (b *botSession) eat() string {
	b.mu.Lock()
	b.surv.mealCompleted = false
	b.mu.Unlock()
	if inc := b.useItemInAir(); inc != "" {
		return inc
	}
	for deadline := time.Now().Add(2600 * time.Millisecond); time.Now().Before(deadline); {
		time.Sleep(50 * time.Millisecond)
		b.mu.Lock()
		completed := b.surv.mealCompleted
		b.mu.Unlock()
		if completed {
			return ""
		}
	}
	return b.useItemInAir()
}

// attackEntity frappe l'entité la plus proche du type donné avec l'objet tenu : regard vers elle, survol
// (Interact « mouse over »), puis transaction d'attaque, comme scenario.go.
func (b *botSession) attackEntity(kind string) string {
	b.mu.Lock()
	var rid uint64
	var target mgl32.Vec3
	best := float32(math.MaxFloat32)
	for id, e := range b.surv.entities {
		if e.typ != kind || id == b.selfRuntime {
			continue
		}
		if d := e.pos.Sub(b.pos).Len(); d < best {
			best, rid, target = d, id, e.pos
		}
	}
	b.mu.Unlock()
	if rid == 0 {
		return "attaque : aucune entité " + kind + " connue"
	}
	center := target.Add(mgl32.Vec3{0, 0.9, 0})
	b.lookAt(center)
	b.announceHeld()
	b.conn.WritePacket(&packet.Interact{ActionType: packet.InteractActionMouseOverEntity, TargetEntityRuntimeID: rid,
		Position: protocol.Option(mgl32.Vec3{0, 0.9, 0})})
	time.Sleep(100 * time.Millisecond)
	held := b.heldItem()
	b.mu.Lock()
	pos, slot := b.pos, b.held
	b.mu.Unlock()
	b.conn.WritePacket(&packet.InventoryTransaction{TransactionData: &protocol.UseItemOnEntityTransactionData{
		TargetEntityRuntimeID: rid, ActionType: protocol.UseItemOnEntityActionAttack, HotBarSlot: int32(slot),
		HeldItem: held, Position: pos, ClickedPosition: center,
	}})
	return ""
}

// redial ferme la connexion et en ouvre une nouvelle dans la même session de bot : les paquets restent dans
// le même enregistrement, sur la même horloge, et l'état reçu (monde, inventaire, attributs) repart de zéro.
func (b *botSession) redial(pause time.Duration) string {
	b.mu.Lock()
	network, addr, src := b.surv.network, b.surv.addr, b.surv.token
	b.surv.formerRuntime = append(b.surv.formerRuntime, b.selfRuntime)
	b.surv.formerUnique = append(b.surv.formerUnique, b.selfUnique)
	b.mu.Unlock()
	b.conn.Close()
	time.Sleep(pause)

	oldRemote := b.remote
	dialer := minecraft.Dialer{TokenSource: src, PacketFunc: b.recordPacket}
	var conn *minecraft.Conn
	var err error
	for attempt := 1; attempt <= 3; attempt++ {
		if conn, err = dialer.DialTimeout(network, addr, time.Minute); err == nil {
			break
		}
		log.Printf("[%s] reconnexion, essai %d : %v", b.target, attempt, err)
	}
	if err != nil {
		return "reconnexion : " + err.Error()
	}
	ctx, cancel := context.WithTimeout(context.Background(), time.Minute)
	defer cancel()
	if err := conn.DoSpawnContext(ctx); err != nil {
		conn.Close()
		return "reconnexion, apparition : " + err.Error()
	}
	conn.WritePacket(&packet.ServerBoundLoadingScreen{Type: packet.LoadingScreenTypeStart})
	conn.WritePacket(&packet.ServerBoundLoadingScreen{Type: packet.LoadingScreenTypeEnd})
	gd := conn.GameData()

	// Les paquets de l'ancienne connexion gardent leur sens (serveur → client) sous la nouvelle adresse.
	b.recMu.Lock()
	newRemote := conn.RemoteAddr().String()
	for i := range b.records {
		if b.records[i].src == oldRemote {
			b.records[i].src = newRemote
		}
	}
	b.remote = newRemote
	b.recMu.Unlock()

	b.mu.Lock()
	b.conn = conn
	b.world = newWorldModel()
	b.inv = map[[2]uint32]protocol.ItemInstance{}
	b.attrs = map[string]protocol.Attribute{}
	b.stacks, b.windowStacks, b.window = map[[2]byte]int32{}, map[byte]int32{}, nil
	b.selfRuntime, b.selfUnique = gd.EntityRuntimeID, gd.EntityUniqueID
	b.pos, b.yaw, b.pitch = gd.PlayerPosition, gd.Yaw, gd.Pitch
	b.surv.entities, b.surv.falling = nil, false
	b.loggingIn, b.respawnRequested, b.teleportAck = true, false, false
	b.mu.Unlock()
	go b.readLoop()
	go b.tickLoop()
	time.Sleep(3 * time.Second)
	b.endLogin()
	return ""
}

// recordPacket enregistre un paquet de la connexion (PacketFunc du Dialer).
func (b *botSession) recordPacket(h packet.Header, payload []byte, from, _ net.Addr) {
	b.recMu.Lock()
	b.records = append(b.records, dirRecord{
		record: record{ms: b.ms(), id: h.PacketID, payload: append([]byte(nil), payload...)},
		src:    from.String(),
	})
	b.recMu.Unlock()
}

// restartServer arrête le serveur par sa console (sauvegarde du monde), le relance sur le même monde et
// reconnecte le bot.
func restartServer(b *botSession, server *serverProc) string {
	b.conn.Close()
	fmt.Fprintln(server.stdin, "stop")
	select {
	case <-server.done:
	case <-time.After(2 * time.Minute):
		server.cmd.Process.Kill()
		<-server.done
		return "redémarrage : le serveur ne s'est pas arrêté en 2 min"
	}
	if err := server.launch(os.O_CREATE | os.O_WRONLY | os.O_APPEND); err != nil {
		return "redémarrage : " + err.Error()
	}
	if err := server.waitReady(3 * time.Minute); err != nil {
		return "redémarrage : " + err.Error()
	}
	return b.redial(time.Second)
}

// isFormerSelf : identifiant du joueur dans une session précédente du bot, ou dans la session en cours après
// une reconnexion (le normaliseur ne connaît que celui de la première).
func (b *botSession) isFormerSelf(runtime uint64, unique int64) bool {
	if b == nil {
		return false
	}
	b.mu.Lock()
	defer b.mu.Unlock()
	if len(b.surv.formerRuntime) > 0 && (runtime == b.selfRuntime || unique == b.selfUnique) {
		return true
	}
	for _, r := range b.surv.formerRuntime {
		if r == runtime {
			return true
		}
	}
	for _, u := range b.surv.formerUnique {
		if u == unique {
			return true
		}
	}
	return false
}

// secondPlayer : second joueur, connecté hors ligne au même serveur à sa première étape (« Survivant2 »).
// Contre BDS, la suite doit passer par RakNet (`"world": {"transport": "raknet"}`).
func (b *botSession) secondPlayer() (*botSession, string) {
	b.mu.Lock()
	second, network, addr, palette := b.surv.second, b.surv.network, b.surv.addr, b.palette
	b.mu.Unlock()
	if second != nil {
		return second, ""
	}
	if network != "raknet" {
		return nil, "second joueur : la suite doit passer par RakNet (world.transport)"
	}
	second, err := dialBot(b.target+"-2", network, addr, nil, b.hashes, "Survivant2")
	if err != nil {
		return nil, "second joueur : " + err.Error()
	}
	second.mu.Lock()
	second.palette = palette
	second.mu.Unlock()
	time.Sleep(3 * time.Second)
	second.endLogin()
	b.mu.Lock()
	b.surv.second = second
	b.mu.Unlock()
	return second, ""
}

// chat envoie un message de chat comme le client (Text de type chat, nom de l'émetteur, XUID).
func (b *botSession) chat(message string) {
	b.conn.WritePacket(&packet.Text{TextType: packet.TextTypeChat, SourceName: b.name, Message: message, XUID: b.xuid})
}

// closeSecond ferme la session du second joueur, s'il y en a une.
func (b *botSession) closeSecond() {
	b.mu.Lock()
	second := b.surv.second
	b.surv.second = nil
	b.mu.Unlock()
	if second != nil {
		second.close()
	}
}
