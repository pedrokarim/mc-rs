package main

import "testing"

// L'option `mask` efface les bits demandés de l'entier visé, et laisse les autres champs.
func TestMaskPathClearsBits(t *testing.T) {
	v := map[string]any{"EntityMetadata": map[string]any{"0": int64(1<<16 | 1<<48), "92": int64(1 << 16)}}
	maskPath(v, pathParts("EntityMetadata.0"), 1<<16)
	meta := v["EntityMetadata"].(map[string]any)
	if meta["0"] != int64(1<<48) {
		t.Fatalf("drapeaux masqués : %v", meta["0"])
	}
	if meta["92"] != int64(1<<16) {
		t.Fatalf("clé voisine touchée : %v", meta["92"])
	}
	maskPath(v, pathParts("EntityMetadata.7"), 1)
	if _, ok := meta["7"]; ok {
		t.Fatal("clé absente créée")
	}
}
