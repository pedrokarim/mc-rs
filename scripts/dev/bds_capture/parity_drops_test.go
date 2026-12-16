package main

import (
	"testing"

	"github.com/go-gl/mathgl/mgl32"
	"github.com/sandertv/gophertunnel/minecraft/protocol/packet"
)

// Capture de `n` cases : particule de destruction à 1000 ms, objet lâché `delays[i]` ms plus tard.
func dropCapture(delays []uint64) []decodedPacket {
	var pks []decodedPacket
	for i, d := range delays {
		at := uint64(1000 + 200*i)
		pos := mgl32.Vec3{float32(i) + 0.5, 200.5, 0.5}
		pks = append(pks,
			decodedPacket{ms: at, name: "LevelEvent", raw: &packet.LevelEvent{EventType: 2001, Position: pos}},
			decodedPacket{ms: at + d, name: "AddItemActor", raw: &packet.AddItemActor{Position: pos}})
	}
	return pks
}

// Un objet arrivé avec la particule dans une capture où les autres arrivent au tick suivant se range avec eux ; un
// serveur qui lâche tout avec la particule reste à part.
func TestMostlyNextTick(t *testing.T) {
	n := &normalizer{}
	if !mostlyNextTick(dropCapture([]uint64{47, 30, 2, 50, 45}), n) {
		t.Error("quatre objets sur cinq au tick suivant : la capture devrait compter comme « au tick suivant »")
	}
	if mostlyNextTick(dropCapture([]uint64{1, 2, 0, 3, 47}), n) {
		t.Error("quatre objets sur cinq avec la particule : la capture ne devrait pas compter comme « au tick suivant »")
	}
	if mostlyNextTick(dropCapture([]uint64{47, 2}), n) {
		t.Error("deux objets seulement : trop peu pour trancher")
	}
}
