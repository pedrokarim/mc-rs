package main

import (
	"context"
	"encoding/binary"
	"fmt"
	"net"
	"strings"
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
	if network != "raknet" {
		return "connexion de " + j.Name + " : la suite doit passer par RakNet (world.transport)"
	}
	dialer := minecraft.Dialer{
		IdentityData: login.IdentityData{DisplayName: j.Name},
		PacketFunc: func(h packet.Header, payload []byte, from, _ net.Addr) {
			if from.String() != addr {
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

// ping relève les joueurs connectés et le maximum que le serveur annonce dans sa réponse au ping RakNet
// (UnconnectedPong, `MCPE;motd;protocole;version;joueurs;maximum;…`), sur un socket à part.
func (b *botSession) ping() string {
	b.mu.Lock()
	network, addr := b.surv.network, b.surv.addr
	b.mu.Unlock()
	if network != "raknet" {
		return "ping : la suite doit passer par RakNet (world.transport)"
	}
	conn, err := net.Dial("udp", addr)
	if err != nil {
		return "ping : " + err.Error()
	}
	defer conn.Close()
	magic := []byte{0x00, 0xff, 0xff, 0x00, 0xfe, 0xfe, 0xfe, 0xfe, 0xfd, 0xfd, 0xfd, 0xfd, 0x12, 0x34, 0x56, 0x78}
	req := make([]byte, 0, 33)
	req = append(req, 0x01)
	req = binary.BigEndian.AppendUint64(req, uint64(time.Now().UnixMilli()))
	req = append(req, magic...)
	req = binary.BigEndian.AppendUint64(req, 0x1234567890abcdef)
	buf := make([]byte, 1500)
	for attempt := 0; attempt < 5; attempt++ {
		conn.Write(req)
		conn.SetReadDeadline(time.Now().Add(time.Second))
		n, err := conn.Read(buf)
		if err != nil || n < 35 || buf[0] != 0x1c {
			continue
		}
		size := int(binary.BigEndian.Uint16(buf[33:35]))
		if 35+size > n {
			continue
		}
		fields := strings.Split(string(buf[35:35+size]), ";")
		if len(fields) < 6 {
			return fmt.Sprintf("ping : réponse illisible %q", buf[35:35+size])
		}
		return fmt.Sprintf("ping : %s joueur(s) sur %s", fields[4], fields[5])
	}
	return "ping sans réponse"
}
