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
	"github.com/sandertv/gophertunnel/minecraft/protocol/login"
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
	// offline: connection without an Xbox account (token nil), under the name and identity of the first dial.
	offline bool
	// Chute en cours (étape fall, recul) et vitesse verticale, en blocs par tick.
	falling bool
	vy      float32
	// Vitesse horizontale du recul (SetActorMotion du joueur), en blocs par tick, freinée chaque tick comme chez le
	// client : × 0,91 en l'air, × 0,546 au sol (frottement 0,6 de la pierre).
	vx, vz float32
	// En l'air au début du tick (frottement de l'air plutôt que du sol).
	airborne bool
	// Knockback received but not applied (ignore_motion step).
	ignoreMotion bool
	// Entités connues, par identifiant d'exécution (AddActor, AddPlayer, déplacements, RemoveActor).
	entities map[uint64]*survEntity
	// Identifiants du joueur dans les sessions précédentes (reconnexion), normalisés eux aussi en $self.
	formerRuntime []uint64
	formerUnique  []int64
	// Second joueur (étape player2), connecté hors ligne.
	second *botSession
	// Repas terminé par le serveur (CompletedUsingItem, BDS) depuis le début de l'étape eat.
	mealCompleted bool
	// Entité apprivoisée (ActorEvent 7) depuis le début de l'étape tame.
	tamed uint64
}

type survEntity struct {
	typ string
	pos mgl32.Vec3
	// yaw: body rotation, in degrees (AddActor, MoveActorAbsolute, MoveActorDelta).
	yaw float32
	// Identifiant unique (RemoveActor le donne seul) : chez BDS, il diffère de l'identifiant d'exécution.
	unique int64
	// Player name (AddPlayer), used by the demo mode to find the real client.
	name string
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
	case *packet.ActorEvent:
		if p.EventType == packet.ActorEventTamingSucceeded {
			b.surv.tamed = p.EntityRuntimeID
		}
	case *packet.AddActor:
		b.surv.entities[p.EntityRuntimeID] = &survEntity{typ: p.EntityType, pos: p.Position, yaw: p.Yaw, unique: p.EntityUniqueID}
	case *packet.AddPlayer:
		b.surv.entities[p.EntityRuntimeID] = &survEntity{typ: "minecraft:player", pos: p.Position.Sub(mgl32.Vec3{0, 1.62, 0}),
			unique: p.AbilityData.EntityUniqueID, name: p.Username}
	case *packet.MoveActorAbsolute:
		if e := b.surv.entities[p.EntityRuntimeID]; e != nil {
			e.pos, e.yaw = p.Position, p.Rotation.Y()
		}
	case *packet.MoveActorDelta:
		if e := b.surv.entities[p.EntityRuntimeID]; e != nil {
			for i, v := range []protocol.Optional[float32]{p.PositionX, p.PositionY, p.PositionZ} {
				if c, ok := v.Value(); ok {
					e.pos[i] = c
				}
			}
			if c, ok := p.RotationY.Value(); ok {
				e.yaw = c
			}
		}
	case *packet.SetActorMotion:
		// Recul du joueur : le vrai client l'applique lui-même (BDS corrige ensuite par CorrectPlayerMovePrediction
		// un client qui ne bouge pas ; mc-rs, qui ne simule pas le joueur, n'en fait rien).
		if p.EntityRuntimeID == b.selfRuntime && !b.surv.ignoreMotion {
			b.surv.vx, b.surv.vy, b.surv.vz = p.Velocity.X(), p.Velocity.Y(), p.Velocity.Z()
			b.surv.falling = true
		}
	case *packet.MovePlayer:
		if e := b.surv.entities[p.EntityRuntimeID]; e != nil {
			e.pos = p.Position.Sub(mgl32.Vec3{0, 1.62, 0})
		}
		// Téléporté, le client repart sans vitesse et retombe s'il n'est pas posé : au réveil, BDS et mc-rs posent le
		// joueur 0,1 bloc au-dessus du sol (harnais lit-et-nuit, reapparition-au-lit).
		if p.EntityRuntimeID == b.selfRuntime {
			b.surv.falling = true
			b.surv.vx, b.surv.vy, b.surv.vz = 0, 0, 0
		}
	case *packet.RemoveActor:
		if b.driving != nil && b.driving.vehicle == p.EntityUniqueID {
			b.driving = nil
		}
		for id, e := range b.surv.entities {
			if e == nil || e.unique == p.EntityUniqueID {
				delete(b.surv.entities, id)
			}
		}
	case *packet.ChangeDimension:
		// Comme le client : position d'arrivée, fin de l'écran de chargement, puis PlayerAction « changement de
		// dimension terminé », sans quoi le serveur garde le joueur en transit.
		b.pos = p.Position
		b.enterDimension(p.Dimension)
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
		if p.PredictionType == packet.PredictionTypeVehicle {
			b.driveCorrect(p)
		}
		// BDS simule la chute lui-même : la vitesse corrigée remplace celle du bot, qui reprend la gravité depuis la
		// position corrigée, comme le client (posé, il s'arrête au premier tick).
		if p.PredictionType == packet.PredictionTypePlayer && !b.stay {
			b.surv.vy = p.Delta.Y()
			b.surv.falling = true
			// The next tick slows the player with the friction of where the correction puts it: the air's when
			// BDS says it is not on the ground.
			b.surv.airborne = !p.OnGround
			if b.surv.vx != 0 || b.surv.vz != 0 {
				b.surv.vx, b.surv.vz = p.Delta.X(), p.Delta.Z()
			}
		}
	}
}

// fallTick applique la gravité du client (vitesse - 0,08 puis × 0,98 par tick) pendant une chute (étape fall,
// téléportation, correction de BDS, recul), jusqu'au premier bloc plein sous les pieds ; appelé sous b.mu avant chaque PlayerAuthInput.
func (b *botSession) fallTick() {
	if b.stay {
		b.surv.falling = false
		return
	}
	// Frottement horizontal du tick : celui du sol si le joueur y était au début du tick. Un recul reçu au sol perd
	// ainsi 45 % dès le premier tick : le second joueur frappé à l'épée parcourt 2,13 blocs chez BDS.
	onGround := !b.surv.airborne
	if b.surv.vx != 0 || b.surv.vz != 0 {
		b.slideTick(onGround)
	}
	b.verticalTick()
	b.surv.airborne = b.surv.falling
}

// verticalTick fait tomber le joueur d'un tick s'il est en chute.
func (b *botSession) verticalTick() {
	if !b.surv.falling {
		return
	}
	feet := b.pos.Sub(mgl32.Vec3{0, 1.62, 0})
	next := feet.Y() + b.surv.vy
	x, z := int32(math.Floor(float64(feet.X()))), int32(math.Floor(float64(feet.Z())))
	w := b.cur()
	for y := int32(math.Floor(float64(feet.Y()) - 0.001)); float32(y)+1 > next-1 && y >= w.minY(); y-- {
		id, ok := w.block(x, y, z)
		if !ok {
			// Chunk ou sous-chunk pas encore reçu (téléportation, arrivée dans le Nether) : le client attend sans
			// tomber.
			return
		}
		if b.palette != nil && b.palette.blockState(id, b.hashes) != "minecraft:air" && !isLiquid(b.palette.blockState(id, b.hashes)) {
			if top := float32(y) + 1; next <= top {
				// Le bot ne connaît pas la hauteur des blocs partiels (terre labourée, dalle) : posé plus bas que le
				// haut du bloc, il reste où il est.
				if feet.Y() >= top {
					b.pos[1] = top + 1.62
				}
				b.surv.falling, b.surv.vy = false, 0
				return
			}
			break
		}
	}
	b.pos[1] = next + 1.62
	b.surv.vy = (b.surv.vy - 0.08) * 0.98
}

// slideTick déplace le joueur de sa vitesse horizontale (recul), arrêtée sur un bloc plein au niveau des pieds
// ou de la tête (demi-largeur du joueur : 0,3), puis la freine.
func (b *botSession) slideTick(onGround bool) {
	feet := b.pos.Sub(mgl32.Vec3{0, 1.62, 0})
	solid := func(x, y, z float32) bool {
		id, ok := b.cur().block(int32(math.Floor(float64(x))), int32(math.Floor(float64(y))), int32(math.Floor(float64(z))))
		if !ok || b.palette == nil {
			return false
		}
		state := b.palette.blockState(id, b.hashes)
		return state != "minecraft:air" && !isLiquid(state)
	}
	for _, axis := range []int{0, 2} {
		v := &b.surv.vx
		if axis == 2 {
			v = &b.surv.vz
		}
		if *v == 0 {
			continue
		}
		probe := feet
		edge := float32(0.3)
		if *v < 0 {
			edge = -0.3
		}
		probe[axis] += *v + edge
		if solid(probe.X(), feet.Y()+0.01, probe.Z()) || solid(probe.X(), feet.Y()+1.01, probe.Z()) {
			*v = 0
			continue
		}
		b.pos[axis] += *v
	}
	friction := float32(0.91)
	if onGround {
		friction = 0.546
	}
	for _, v := range []*float32{&b.surv.vx, &b.surv.vz} {
		if *v *= friction; *v > -0.003 && *v < 0.003 {
			*v = 0
		}
	}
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
	return b.clickEntity(kind, protocol.UseItemOnEntityActionAttack, "attaque")
}

// interactEntity : même geste en clic droit (transaction d'interaction) : don à un allay, graine au perroquet.
func (b *botSession) interactEntity(kind string) string {
	return b.clickEntity(kind, protocol.UseItemOnEntityActionInteract, "clic")
}

// tameEntity : graines données une à une à l'entité la plus proche du type jusqu'à son apprivoisement, comme
// l'étape feed_until_tamed des scénarios (le tirage diffère d'un serveur à l'autre, pas le résultat).
func (b *botSession) tameEntity(kind string) string {
	b.mu.Lock()
	b.surv.tamed = 0
	b.mu.Unlock()
	for try := 1; try <= 40; try++ {
		if msg := b.interactEntity(kind); msg != "" {
			return msg
		}
		time.Sleep(400 * time.Millisecond)
		b.mu.Lock()
		tamed := b.surv.tamed
		b.mu.Unlock()
		if tamed != 0 {
			return ""
		}
	}
	return "apprivoisement : " + kind + " toujours sauvage après 40 clics"
}

func (b *botSession) clickEntity(kind string, action int32, label string) string {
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
		return label + " : aucune entité " + kind + " connue"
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
		TargetEntityRuntimeID: rid, ActionType: action, HotBarSlot: int32(slot),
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
	// Les paquets de la nouvelle connexion attendent la remise à zéro du bot (feed.open plus bas).
	b.feed.newConn()

	oldRemote := b.remote
	// Adresse du serveur pour cet essai : destination du premier paquet, que le client envoie
	// (RequestNetworkSettings).
	var attemptRemote string
	offline, name, identity, selfSigned := b.surv.offline, b.name, b.identity, b.conn.ClientData().SelfSignedID
	dialer := minecraft.Dialer{TokenSource: src, PacketFunc: func(h packet.Header, payload []byte, from, to net.Addr) {
		if attemptRemote == "" {
			attemptRemote = to.String()
		}
		b.recordPacket(h, payload, from, to)
	}}
	if offline {
		// The same player as before the reconnection, as the real client keeps them: gophertunnel would draw a new
		// identity, name it Steve and draw a new SelfSignedId, the key under which BDS saves an offline player.
		dialer.IdentityData = login.IdentityData{DisplayName: name, Identity: identity}
		dialer.ClientData.SelfSignedID = selfSigned
	}
	var conn *minecraft.Conn
	var err error
	refused := false
	for attempt := 1; attempt <= 3; attempt++ {
		attemptRemote = ""
		b.recMu.Lock()
		first := len(b.records)
		b.recMu.Unlock()
		if conn, err = dialXBL(dialer, network, addr, time.Minute); err == nil {
			break
		}
		log.Printf("[%s] reconnexion, essai %d : %v", b.target, attempt, err)
		if xblRefused() {
			break
		}
		// Le serveur a répondu puis refusé (liste d'autorisation, bannissement) : ses paquets, Disconnect
		// compris, entrent dans le harnais sous l'adresse du serveur, et un nouvel essai serait refusé de même.
		if b.keepRefusal(first, attemptRemote, oldRemote) {
			refused = true
			break
		}
	}
	if refused {
		// Relevé sans adresse, le même chez les deux serveurs quand ils refusent tous deux : l'erreur, qui porte
		// les adresses de la machine, reste dans le journal.
		return "reconnexion refusée par le serveur"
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
	b.resetWorlds(gd.Dimension)
	b.inv = map[[2]uint32]protocol.ItemInstance{}
	b.attrs = map[string]protocol.Attribute{}
	b.stacks, b.windowStacks, b.window = map[[2]byte]int32{}, map[byte]int32{}, nil
	b.selfRuntime, b.selfUnique = gd.EntityRuntimeID, gd.EntityUniqueID
	b.pos, b.yaw, b.pitch = gd.PlayerPosition, gd.Yaw, gd.Pitch
	b.surv.entities, b.surv.falling = nil, false
	b.loggingIn, b.respawnRequested, b.teleportAck = true, false, false
	b.mu.Unlock()
	b.feed.open(newRemote, shieldID(gd.Items))
	go b.readLoop()
	go b.tickLoop()
	time.Sleep(3 * time.Second)
	b.endLogin()
	return ""
}

// keepRefusal range sous l'adresse du serveur précédent (oldRemote) les paquets que le serveur a envoyés
// pendant un essai de connexion qui a échoué, à partir de l'indice first. Rend vrai si le serveur a envoyé
// quelque chose : il a refusé la connexion, au lieu de rester muet.
func (b *botSession) keepRefusal(first int, attemptRemote, oldRemote string) bool {
	if attemptRemote == "" {
		return false
	}
	b.recMu.Lock()
	defer b.recMu.Unlock()
	answered := false
	for i := first; i < len(b.records); i++ {
		if b.records[i].src == attemptRemote {
			b.records[i].src = oldRemote
			answered = true
		}
	}
	return answered
}

// recordPacket enregistre un paquet de la connexion (PacketFunc du Dialer).
func (b *botSession) recordPacket(h packet.Header, payload []byte, from, _ net.Addr) {
	data := append([]byte(nil), payload...)
	b.recMu.Lock()
	b.records = append(b.records, dirRecord{
		record: record{ms: b.ms(), id: h.PacketID, payload: data},
		src:    from.String(),
	})
	b.recMu.Unlock()
	b.feed.push(from.String(), h.PacketID, data)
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

// isFormerRuntime : identifiant d'exécution du joueur dans une session précédente du bot, ou dans la session en
// cours après une reconnexion (le normaliseur ne connaît que celui de la première).
func (b *botSession) isFormerRuntime(runtime uint64) bool {
	if b == nil {
		return false
	}
	b.mu.Lock()
	defer b.mu.Unlock()
	if len(b.surv.formerRuntime) > 0 && runtime == b.selfRuntime {
		return true
	}
	for _, r := range b.surv.formerRuntime {
		if r == runtime {
			return true
		}
	}
	return false
}

// isFormerUnique : identifiant unique du joueur dans une session précédente du bot, ou dans la session en cours.
func (b *botSession) isFormerUnique(unique int64) bool {
	if b == nil {
		return false
	}
	b.mu.Lock()
	defer b.mu.Unlock()
	if len(b.surv.formerRuntime) > 0 && unique == b.selfUnique {
		return true
	}
	for _, u := range b.surv.formerUnique {
		if u == unique {
			return true
		}
	}
	return false
}

// secondPlayer : second joueur, connecté hors ligne au même serveur à sa première étape (« Survivant2 »).
// Contre mc-rs, la suite passe par RakNet (`"world": {"transport": "raknet"}`) : il exige en NetherNet un compte.
func (b *botSession) secondPlayer() (*botSession, string) {
	b.mu.Lock()
	second, network, addr, palette := b.surv.second, b.surv.network, b.surv.addr, b.palette
	b.mu.Unlock()
	if second != nil {
		return second, ""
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
