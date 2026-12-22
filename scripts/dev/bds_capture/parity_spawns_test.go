package main

import (
	"strings"
	"testing"

	"github.com/go-gl/mathgl/mgl32"
)

func born(ms, id uint64, typ string, x float32) spawnedMob {
	return spawnedMob{ms: ms, id: id, typ: typ, pos: mgl32.Vec3{x, 64, 0}, distance: 30, ground: "minecraft:sand"}
}

func TestSpawnGroups(t *testing.T) {
	var w spawnWatch
	w.add(born(1000, 1, "minecraft:zombie", 0), 1)
	w.add(born(1001, 2, "minecraft:zombie_villager_v2", 0), 2)
	w.add(born(1002, 3, "minecraft:creeper", 20), 3)
	w.add(born(2000, 4, "minecraft:zombie", 0), 4)
	got := w.observation()
	if len(got) != 4 {
		t.Fatalf("%d entries, 1 header and 3 groups expected", len(got))
	}
	first := got[1].(map[string]any)
	if first["species"] != "zombie" || first["size"] != 2.0 {
		t.Errorf("first group: %v", first)
	}
}

func TestSurfaceAndCaveAreTwoGroups(t *testing.T) {
	var w spawnWatch
	w.add(born(1000, 1, "minecraft:zombie", 0), 1)
	cave := born(1000, 2, "minecraft:zombie", 0)
	cave.pos[1] = 30
	w.add(cave, 2)
	if got := w.observation(); len(got) != 3 {
		t.Errorf("%d entries, 1 header and 2 groups expected: %v", len(got), got)
	}
}

func TestSwimmersOfOneColumnAreOneHerd(t *testing.T) {
	var w spawnWatch
	for i, y := range []float32{58, 61, 60, 29} {
		cod := born(1000, uint64(i+1), "minecraft:cod", 0)
		cod.pos[1] = y
		w.add(cod, int64(i+1))
	}
	got := w.observation()
	if len(got) != 3 || got[1].(map[string]any)["size"] != 3.0 {
		t.Errorf("1 header, a herd of 3 and a deep cod expected: %v", got)
	}
}

func TestBlockOffset(t *testing.T) {
	if got := blockOffset(mgl32.Vec3{17.489999771118164, 66, -247.50999450683594}); got != "0.49 0.49" {
		t.Errorf("offset %q", got)
	}
}

func TestSpawnsLeaveOutSplitsAndConversions(t *testing.T) {
	var w spawnWatch
	w.add(born(1000, 1, "minecraft:slime", 0), 1)
	w.died(1, 1500)
	w.removed(1, 2500)
	w.add(born(2510, 2, "minecraft:slime", 1), 2)
	w.add(born(2510, 3, "minecraft:slime", 30), 3)
	w.add(born(5000, 4, "minecraft:stray", 10), 4)
	w.removed(4, 5500)
	w.add(born(5510, 5, "minecraft:skeleton", 10), 5)
	got := w.observation()
	if len(got) != 4 {
		t.Fatalf("%d entries, 1 header and 3 groups expected: %v", len(got), got)
	}
	if last := got[3].(map[string]any); last["species"] != "stray" || last["into"] != "skeleton" {
		t.Errorf("stray: %v", last)
	}
}

// groups: n groups of which k are witches, the others zombies.
func groups(seconds float64, n, k int) []any {
	out := []any{map[string]any{"seconds": seconds}}
	for i := range n {
		species := "zombie"
		if i < k {
			species = "witch"
		}
		out = append(out, map[string]any{"species": species, "size": 1.0, "babies": 0.0, "distance": 30.0 + float64(i%5), "y": 64.0, "ground": "minecraft:sand", "into": ""})
	}
	return out
}

func TestDiffSpawns(t *testing.T) {
	spec := spawnSpec{Alpha: 1e-4, MinGroups: 40}
	if d := diffSpawns(spec, groups(300, 500, 6), groups(300, 520, 9)); len(d) != 0 {
		t.Errorf("same rule: %v", d)
	}
	if d := diffSpawns(spec, groups(300, 500, 0), groups(300, 500, 60)); len(d) == 0 || !strings.Contains(strings.Join(d, "\n"), "witch") {
		t.Errorf("missing species not seen: %v", d)
	}
	if d := diffSpawns(spec, groups(300, 500, 6), groups(300, 250, 3)); len(d) != 1 || !strings.HasPrefix(d[0], "débit") {
		t.Errorf("rate: %v", d)
	}
	if d := diffSpawns(spec, groups(60, 10, 0), groups(60, 90, 0)); len(d) != 1 || !strings.HasPrefix(d[0], "trop peu") {
		t.Errorf("few groups: %v", d)
	}
}

func TestWilsonBoundsTheShare(t *testing.T) {
	lo, hi := wilson(6, 500)
	if lo < 0.005 || lo > 0.006 || hi < 0.025 || hi > 0.027 {
		t.Errorf("6 of 500: %.4f to %.4f", lo, hi)
	}
}
