package main

import (
	"sync"

	"github.com/sandertv/gophertunnel/minecraft/protocol"
	"github.com/sandertv/gophertunnel/minecraft/protocol/packet"
)

// Paquets du serveur passés à handle dans leur ordre d'arrivée.
//
// gophertunnel peut rendre deux paquets inversés par ReadPacket : quand un paquet attend déjà dans sa file,
// receive l'en retire pour le mettre de côté, et un ReadPacket qui passe entre ce retrait et la mise de côté
// rend d'abord le paquet suivant (minecraft/conn.go, receive et ReadPacket). mc-rs envoie, comme PMMP, deux
// InventorySlot par case changée (vide, puis le contenu) : inversés, la case restait vide dans le modèle du bot,
// et un objet ramassé sur neuf manquait de temps en temps dans la suite `objets`, plus souvent quand BDS et mc-rs
// jouent en même temps. PacketFunc, lui, voit les paquets dans l'ordre où ils arrivent : le bot les décode
// là et ReadPacket ne sert plus qu'à vider la file de gophertunnel.

// packetFeed : paquets vus par PacketFunc, dans l'ordre, en attente de handle.
type packetFeed struct {
	mu    sync.Mutex
	cond  *sync.Cond
	queue []feedEntry
	// gen : connexion en cours (0 à la première, +1 à chaque reconnexion). Les paquets d'une connexion attendent
	// que son adresse distante soit connue (open) : pendant une reconnexion, le bot remet son état à zéro avant
	// de lire ceux de la nouvelle connexion, comme gophertunnel les met de côté pendant la connexion.
	gen     int
	remotes map[int]string
	shield  int32
	pool    packet.Pool
	closed  bool
}

type feedEntry struct {
	gen     int
	src     string
	id      uint32
	payload []byte
}

func newPacketFeed() *packetFeed {
	f := &packetFeed{remotes: map[int]string{}, pool: packet.NewServerPool()}
	f.cond = sync.NewCond(&f.mu)
	return f
}

// push range un paquet vu par PacketFunc (reçu ou envoyé : le tri se fait avec l'adresse distante).
func (f *packetFeed) push(src string, id uint32, payload []byte) {
	f.mu.Lock()
	f.queue = append(f.queue, feedEntry{gen: f.gen, src: src, id: id, payload: payload})
	f.mu.Unlock()
	f.cond.Broadcast()
}

// newConn ouvre la génération d'une reconnexion, avant la connexion.
func (f *packetFeed) newConn() {
	f.mu.Lock()
	f.gen++
	f.mu.Unlock()
}

// open rend lisibles les paquets de la connexion en cours, reçus de remote.
func (f *packetFeed) open(remote string, shield int32) {
	f.mu.Lock()
	f.remotes[f.gen], f.shield = remote, shield
	f.mu.Unlock()
	f.cond.Broadcast()
}

func (f *packetFeed) close() {
	f.mu.Lock()
	f.closed = true
	f.mu.Unlock()
	f.cond.Broadcast()
}

// next attend le paquet suivant dont la connexion est ouverte ; faux une fois la file fermée.
func (f *packetFeed) next() (feedEntry, string, bool) {
	f.mu.Lock()
	defer f.mu.Unlock()
	for !f.closed && (len(f.queue) == 0 || f.remotes[f.queue[0].gen] == "") {
		f.cond.Wait()
	}
	if f.closed {
		return feedEntry{}, "", false
	}
	e := f.queue[0]
	f.queue[0] = feedEntry{}
	f.queue = f.queue[1:]
	return e, f.remotes[e.gen], true
}

// dispatch décode les paquets reçus dans leur ordre d'arrivée et les passe à handle, jusqu'à la fermeture du bot.
func (b *botSession) dispatch() {
	f := b.feed
	for i := 0; ; i++ {
		e, remote, ok := f.next()
		if !ok {
			return
		}
		if e.src != remote {
			continue
		}
		f.mu.Lock()
		shield := f.shield
		f.mu.Unlock()
		line := decodeOne(i, record{id: e.id, payload: e.payload}, f.pool, shield)
		if pk, ok := line.Packet.(packet.Packet); ok {
			b.handle(pk)
		}
	}
}

// shieldID : runtime ID de minecraft:shield, nécessaire au décodage des objets.
func shieldID(items []protocol.ItemEntry) int32 {
	for _, it := range items {
		if it.Name == "minecraft:shield" {
			return int32(it.RuntimeID)
		}
	}
	return 0
}
