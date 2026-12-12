package main

import (
	"context"
	"fmt"
	"log"
	"net"
	"time"

	"github.com/sandertv/gophertunnel/minecraft"
	"github.com/sandertv/gophertunnel/minecraft/protocol/login"
	"github.com/sandertv/gophertunnel/minecraft/protocol/packet"
)

// joinStep : connexion d'un joueur de plus, hors ligne, sous le nom Name. Protocol remplace la version de
// protocole annoncée par le bot (0 : la sienne), pour voir le refus d'une version incompatible.
type joinStep struct {
	Name     string `json:"name"`
	Protocol int32  `json:"protocol"`
}

// announcedProtocol : le protocole du bot, annoncé sous un autre numéro.
type announcedProtocol struct {
	minecraft.Protocol
	id int32
}

func (p announcedProtocol) ID() int32 { return p.id }

// joinAttempt joue l'étape join. Les paquets que le serveur envoie à ce joueur sont rangés avec ceux du
// joueur du banc, sur son horloge, pour que les comparaisons du harnais les voient (PlayStatus, Disconnect).
// Le relevé rendu (« acceptée », « refusée ») est identique chez les deux serveurs quand ils se comportent
// de même, et ne compte alors pas comme écart (parity.go).
func (b *botSession) joinAttempt(j joinStep) string {
	b.mu.Lock()
	network, addr := b.surv.network, b.surv.addr
	b.mu.Unlock()
	dialer := minecraft.Dialer{
		IdentityData: login.IdentityData{DisplayName: j.Name},
		PacketFunc: func(h packet.Header, payload []byte, from, _ net.Addr) {
			if network == "raknet" && from.String() != addr {
				return
			}
			b.recMu.Lock()
			b.records = append(b.records, dirRecord{
				record: record{ms: b.ms(), id: h.PacketID, payload: append([]byte(nil), payload...)},
				src:    b.remote,
			})
			b.recMu.Unlock()
		},
	}
	if j.Protocol != 0 {
		dialer.Protocol = announcedProtocol{Protocol: minecraft.DefaultProtocol, id: j.Protocol}
	}
	conn, err := dialer.DialTimeout(network, addr, 15*time.Second)
	if err != nil {
		return "connexion de " + j.Name + " refusée"
	}
	defer conn.Close()
	ctx, cancel := context.WithTimeout(context.Background(), 15*time.Second)
	defer cancel()
	if err := conn.DoSpawnContext(ctx); err != nil {
		return "connexion de " + j.Name + " refusée à l'apparition"
	}
	return "connexion de " + j.Name + " acceptée"
}

// lanAddrs : adresse de découverte LAN NetherNet de chaque serveur du banc (« bds », « mcrs »). BDS écoute
// toujours sur 7551 ; mc-rs, lancé à côté, sur un port à lui (`lan_discovery_port`).
var lanAddrs = map[string]string{}

// ping relève les joueurs connectés et le maximum que le serveur annonce à la découverte LAN NetherNet,
// qui remplace depuis BDS 1.26.70 la réponse au ping RakNet (lan_discovery.go). Toute la réponse part au
// journal ; seuls les comptes sont comparés.
func (b *botSession) ping() string {
	addr, ok := lanAddrs[b.target]
	if !ok {
		return "ping : pas d'adresse de découverte pour " + b.target
	}
	d, err := lanDiscover(addr)
	if err != nil {
		return "ping : " + err.Error()
	}
	log.Printf("[%s] découverte LAN : %+v", b.target, d)
	return fmt.Sprintf("ping : %d joueur(s) sur %d", d.PlayerCount, d.MaxPlayerCount)
}
