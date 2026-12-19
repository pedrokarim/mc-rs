package main

import (
	"strings"
	"testing"
)

// A column forgotten outside the square and not sent again when the player comes back is a hole; a column whose
// sub-chunks were all answered is not, nor a corner kept inside the square.
func TestTerrainHoles(t *testing.T) {
	var s terrainState
	s.publish(8, 8, 64)
	for x := int32(-4); x <= 4; x++ {
		for z := int32(-4); z <= 4; z++ {
			s.announce(x, z, true, -4, 20)
			for y := int32(-4); y < 20; y++ {
				s.answer(x, y, z, 1)
			}
		}
	}
	if h := s.holes(); len(h) != 0 {
		t.Fatalf("vue complète vue comme trouée : %v", h)
	}
	// Center two chunks east: column (-3, 0) is five chunks away, outside the square; corner (2, 2) stays.
	s.publish(40, 8, 64)
	s.publish(8, 8, 64)
	h := s.holes()
	if len(h) != 1 || !strings.Contains(h[0], "colonne (-3, 0) oubliée") {
		t.Fatalf("colonne oubliée non signalée : %v", h)
	}
	s.announce(0, 0, true, -4, 20)
	s.answer(0, 3, 0, 2)
	found := false
	for _, l := range s.holes() {
		found = found || strings.Contains(l, "(0, 0) : 23 sous-chunks sans réponse")
	}
	if !found {
		t.Fatalf("colonne incomplète non signalée : %v", s.holes())
	}
}
