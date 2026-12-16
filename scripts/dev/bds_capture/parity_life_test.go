package main

import (
	"testing"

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
	if inc := b.lifeIncident(mark, false, "BDS"); inc != "bot mort sur BDS" {
		t.Fatalf("incident %q", inc)
	}
	if inc := b.lifeIncident(mark, true, "BDS"); inc != "" {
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
