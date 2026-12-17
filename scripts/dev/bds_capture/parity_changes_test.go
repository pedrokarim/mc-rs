package main

import "testing"

// Deux états d'une même position au même tick gardent leur ordre de réception, même quand le nom du second passe
// avant celui du premier ; les positions restent rangées entre elles.
func TestOrderChangesKeepsReceptionOrderWithinTick(t *testing.T) {
	scaffold := "minecraft:scaffolding[bottom=1,stability=7,stability_check=1]"
	got := orderChanges([]blockChange{
		{ms: 1000, pos: [3]int32{0, 204, 0}, block: "minecraft:stone"},
		{ms: 1010, pos: [3]int32{0, 203, 0}, block: scaffold},
		{ms: 1020, pos: [3]int32{0, 203, 0}, block: "minecraft:air"},
	})
	want := []string{scaffold, "minecraft:air", "minecraft:stone"}
	if len(got) != len(want) {
		t.Fatalf("%d changements, %d attendus", len(got), len(want))
	}
	for i, w := range want {
		c := got[i].(map[string]any)
		if c["Block"] != w || c["Tick"] != 0 {
			t.Errorf("[%d] = %v au tick %v, %s au tick 0 attendu", i, c["Block"], c["Tick"], w)
		}
	}
}

// Un renvoi aux drapeaux 2 du même état est retiré ; un état neuf aux drapeaux 2, ou un renvoi aux drapeaux 3, reste.
func TestDropRefreshesKeepsRealChanges(t *testing.T) {
	pos := [3]int32{0, 200, 0}
	got := dropRefreshes([]blockChange{
		{ms: 0, pos: pos, block: "active", flags: 3},
		{ms: 0, pos: pos, block: "active", flags: 2},
		{ms: 1000, pos: pos, block: "active", flags: 3},
		{ms: 1050, pos: pos, block: "inactive", flags: 2},
	})
	want := []float64{3, 3, 2}
	if len(got) != len(want) {
		t.Fatalf("%d changements gardés, %d attendus", len(got), len(want))
	}
	for i, w := range want {
		if got[i].flags != w {
			t.Errorf("[%d] drapeaux %v, %v attendus", i, got[i].flags, w)
		}
	}
}
