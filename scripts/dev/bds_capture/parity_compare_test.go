package main

import (
	"reflect"
	"testing"
)

// `bits` réduit un entier de drapeaux à la liste des bits demandés qui sont levés : NO_AI (16) et Moving (34) ne
// comptent pas quand le harnais ne mesure que Saddled (8) et Leashed (30).
func TestMaskBitsKeepsRequestedFlags(t *testing.T) {
	packet := map[string]any{"EntityMetadata": map[string]any{"0": int64(1<<8 | 1<<16 | 1<<34)}}
	maskBits(packet, pathParts("EntityMetadata.0"), []int{8, 30})
	got := packet["EntityMetadata"].(map[string]any)["0"]
	if want := []any{int64(8)}; !reflect.DeepEqual(got, want) {
		t.Fatalf("bits gardés = %v, attendu %v", got, want)
	}
}

// `present` écarte un SetActorData qui ne porte pas le champ comparé (métadonnées envoyées par morceaux).
func TestAllPresentNeedsEveryKeptField(t *testing.T) {
	keep := [][]string{pathParts("EntityMetadata.3")}
	if allPresent(map[string]any{"EntityMetadata": map[string]any{"0": int64(1)}}, keep) {
		t.Fatal("paquet sans la clé 3 gardé")
	}
	if !allPresent(map[string]any{"EntityMetadata": map[string]any{"3": int64(14)}}, keep) {
		t.Fatal("paquet avec la clé 3 écarté")
	}
}

// Coffre-fort : objet montré comparé présent ou absent, joueurs reliés par identifiant d'exécution normalisé.
func TestVaultTileFieldsAreNormalized(t *testing.T) {
	item := map[string]any{"compound": map[string]any{"Name": map[string]any{"string": "minecraft:arrow"}}}
	empty := map[string]any{"compound": map[string]any{"Name": map[string]any{"string": ""}}}
	if displayedItem(item) != "$item" || displayedItem(empty) != "$empty" {
		t.Fatalf("objet montré mal normalisé")
	}
	n := &normalizer{selfRuntime: 7, bot: &botSession{}}
	got := n.nbtRuntimeIDs(map[string]any{"list": []any{map[string]any{"long": int64(7)}}})
	want := map[string]any{"list": []any{map[string]any{"long": "$self_runtime"}}}
	if canonical(got) != canonical(want) {
		t.Fatalf("joueurs reliés : %v, %v attendu", got, want)
	}
}
