package main

import (
	"errors"
	"testing"

	"github.com/sandertv/gophertunnel/minecraft"
	"github.com/sandertv/gophertunnel/minecraft/protocol"
	"github.com/sandertv/gophertunnel/minecraft/protocol/packet"
)

// La santé à 0 puis le Respawn à l'état 0 d'une même mort ne comptent qu'une mort ; l'état 0 de la connexion n'en
// est pas une.
func TestTrackLifeCountsEachDeathOnce(t *testing.T) {
	b := &botSession{selfRuntime: 1, loggingIn: true}
	b.trackLife(&packet.Respawn{EntityRuntimeID: 1, State: packet.RespawnStateSearchingForSpawn})
	if b.life.deaths != 0 {
		t.Fatal("Respawn de la connexion compté comme une mort")
	}
	b.loggingIn = false
	mark := b.markLife()
	health := func(v float32) *packet.UpdateAttributes {
		return &packet.UpdateAttributes{EntityRuntimeID: 1, Attributes: []protocol.Attribute{
			{AttributeValue: protocol.AttributeValue{Name: "minecraft:health", Value: v}}}}
	}
	b.trackLife(health(0))
	b.trackLife(&packet.Respawn{EntityRuntimeID: 1, State: packet.RespawnStateSearchingForSpawn})
	if b.life.deaths != 1 {
		t.Fatalf("%d morts comptées, attendu 1", b.life.deaths)
	}
	if inc := b.lifeIncident(mark, harness{}, "BDS"); inc != "bot mort sur BDS" {
		t.Fatalf("incident %q", inc)
	}
	if inc := b.lifeIncident(mark, harness{ExpectDeath: true}, "BDS"); inc != "" {
		t.Fatalf("mort déclarée signalée : %q", inc)
	}
	b.trackLife(health(20))
	b.trackLife(health(0))
	if b.life.deaths != 2 {
		t.Fatalf("%d morts comptées après la réapparition, attendu 2", b.life.deaths)
	}
}

func TestLeavesDead(t *testing.T) {
	if leavesDead(harness{Steps: []step{{Command: "/kill @s"}}}) {
		t.Fatal("harnais sans mort déclarée")
	}
	if !leavesDead(harness{ExpectDeath: true, Steps: []step{{Command: "/kill @s"}}}) {
		t.Fatal("joueur/mort doit laisser le bot mort")
	}
	if leavesDead(harness{ExpectDeath: true, Steps: []step{{Command: "/kill @s"}, {Respawn: true}}}) {
		t.Fatal("un harnais qui fait réapparaître le joueur ne le laisse pas mort")
	}
}

// Une connexion coupée par un harnais qui l'annonce (`/kick`) n'est pas un incident ; sans l'annonce, si.
func TestExpectedDisconnect(t *testing.T) {
	conn := new(minecraft.Conn)
	b := &botSession{conn: conn}
	mark := b.markLife()
	b.noteDisconnect(conn, errors.New("fermée"))
	if inc := b.lifeIncident(mark, harness{}, "BDS"); inc != "bot déconnecté de BDS" {
		t.Fatalf("incident %q", inc)
	}
	if inc := b.lifeIncident(mark, harness{ExpectDisconnect: true}, "BDS"); inc != "" {
		t.Fatalf("déconnexion déclarée signalée : %q", inc)
	}
}

func TestWithBotName(t *testing.T) {
	b := &botSession{name: "Joueur Un"}
	if got := b.withBotName("allowlist add {bot}"); got != "allowlist add Joueur Un" {
		t.Fatalf("%q", got)
	}
}

// Paquets d'un essai de connexion refusé : ceux du serveur passent sous l'adresse du serveur précédent,
// ceux du client gardent la leur.
func TestKeepRefusal(t *testing.T) {
	b := &botSession{records: []dirRecord{{src: "ancien"}, {src: "client"}, {src: "serveur"}, {src: "client"}}}
	if !b.keepRefusal(1, "serveur", "ancien") {
		t.Fatal("refus non vu")
	}
	if b.records[2].src != "ancien" || b.records[1].src != "client" {
		t.Fatalf("adresses : %+v", b.records)
	}
	if b.keepRefusal(1, "", "ancien") {
		t.Fatal("essai sans paquet compté comme refus")
	}
}

// Étape send : les paquets du client se trouvent par leur nom gophertunnel, et "$self" devient l'identifiant du
// joueur.
func TestSendStep(t *testing.T) {
	if _, ok := clientPackets["BlockPickRequest"]; !ok {
		t.Fatal("BlockPickRequest absent des paquets du client")
	}
	cow := func(kind string) int64 {
		if kind == "minecraft:cow" {
			return 42
		}
		return 0
	}
	got := string(sendFields([]byte(`{"EntityRuntimeID":"$self","EntityUniqueID":"$self_unique","Target":"$unique:minecraft:cow"}`), 7, -3, cow))
	if got != `{"EntityRuntimeID":7,"EntityUniqueID":-3,"Target":42}` {
		t.Fatalf("champs : %s", got)
	}
}

func TestZeroStateStack(t *testing.T) {
	pal := &blockPalette{states: []string{"minecraft:cyan_terracotta", "minecraft:stone"}}
	bot := &botSession{itemNames: map[int32]string{-732: "minecraft:cyan_terracotta", 1: "minecraft:stone"}}
	n := &normalizer{palette: pal, bot: bot}
	stack := func(id int64) map[string]any {
		return map[string]any{"BlockRuntimeID": int64(0), "ItemType": map[string]any{"NetworkID": id}}
	}
	if got := n.tree("Stack", stack(-732)).(map[string]any)["BlockRuntimeID"]; got != "minecraft:cyan_terracotta" {
		t.Fatalf("terre cuite cyan : %v", got)
	}
	if got := n.tree("Stack", stack(1)).(map[string]any)["BlockRuntimeID"]; got != int64(0) {
		t.Fatalf("objet sans bloc : %v", got)
	}
	n.hashes = true
	if got := n.tree("Stack", stack(-732)).(map[string]any)["BlockRuntimeID"]; got == "minecraft:cyan_terracotta" {
		t.Fatalf("côté BDS, 0 n'est pas un état : %v", got)
	}
}
