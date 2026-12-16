package main

import (
	"encoding/json"
	"math"
	"reflect"
	"regexp"
	"strconv"
	"strings"

	"github.com/sandertv/gophertunnel/minecraft/protocol/packet"
)

// sendStep : paquet que le bot envoie tel quel, pour mesurer la réponse du serveur à un paquet que le banc ne
// joue pas autrement (BlockPickRequest, Emote, AnvilDamage…). Packet est le nom du type gophertunnel, Fields ses
// champs en JSON (noms des champs Go). "$self" y devient l'identifiant d'exécution du joueur, "$self_unique" son
// identifiant unique, "$unique:<type>" l'identifiant unique de l'entité de ce type la plus proche
// ("$unique:minecraft:cow").
type sendStep struct {
	Packet string          `json:"packet"`
	Fields json.RawMessage `json:"fields"`
}

// clientPackets : constructeur de chaque paquet du client, sous le nom de son type gophertunnel.
var clientPackets = func() map[string]func() packet.Packet {
	m := map[string]func() packet.Packet{}
	for _, ctor := range packet.NewClientPool() {
		m[reflect.TypeOf(ctor()).Elem().Name()] = ctor
	}
	return m
}()

var entityRef = regexp.MustCompile(`"\$unique:([a-z0-9_:]+)"`)

// sendFields remplace "$self" et "$self_unique" par les identifiants du joueur dans les champs d'un paquet, et
// "$unique:<type>" par ce que rend entity (0 si aucune entité de ce type n'est connue).
func sendFields(fields json.RawMessage, runtime uint64, unique int64, entity func(string) int64) []byte {
	text := entityRef.ReplaceAllStringFunc(string(fields), func(ref string) string {
		return strconv.FormatInt(entity(entityRef.FindStringSubmatch(ref)[1]), 10)
	})
	return []byte(strings.NewReplacer(
		`"$self_unique"`, strconv.FormatInt(unique, 10),
		`"$self"`, strconv.FormatUint(runtime, 10),
	).Replace(text))
}

// nearestUnique : identifiant unique de l'entité du type donné la plus proche du joueur, 0 sans entité connue.
func (b *botSession) nearestUnique(kind string) int64 {
	b.mu.Lock()
	defer b.mu.Unlock()
	var unique int64
	best := float32(math.MaxFloat32)
	for id, e := range b.surv.entities {
		if e.typ != kind || id == b.selfRuntime {
			continue
		}
		if d := e.pos.Sub(b.pos).Len(); d < best {
			best, unique = d, e.unique
		}
	}
	return unique
}

func (b *botSession) sendPacket(s sendStep) string {
	ctor, ok := clientPackets[s.Packet]
	if !ok {
		return "paquet du client inconnu : " + s.Packet
	}
	pk := ctor()
	b.mu.Lock()
	runtime, unique := b.selfRuntime, b.selfUnique
	b.mu.Unlock()
	if len(s.Fields) > 0 {
		if err := json.Unmarshal(sendFields(s.Fields, runtime, unique, b.nearestUnique), pk); err != nil {
			return "paquet " + s.Packet + " : " + err.Error()
		}
	}
	if err := b.conn.WritePacket(pk); err != nil {
		return "paquet " + s.Packet + " : " + err.Error()
	}
	return ""
}
