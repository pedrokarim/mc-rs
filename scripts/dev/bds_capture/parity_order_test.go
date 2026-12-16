package main

import (
	"testing"
	"time"
)

// La file rend les paquets reçus dans l'ordre d'arrivée, sans ceux qu'envoie le bot, et ne rend ceux d'une
// reconnexion qu'une fois la connexion ouverte.
func TestPacketFeedKeepsArrivalOrder(t *testing.T) {
	f := newPacketFeed()
	f.push("local", 1, nil)
	f.push("server", 2, nil)
	f.push("server", 3, nil)
	f.open("server", 0)
	var got []uint32
	for len(got) < 3 {
		e, remote, ok := f.next()
		if !ok {
			t.Fatal("file fermée trop tôt")
		}
		if e.src == remote {
			got = append(got, e.id)
		} else {
			got = append(got, 0)
		}
	}
	if got[0] != 0 || got[1] != 2 || got[2] != 3 {
		t.Fatalf("ordre rendu %v, attendu [0 2 3]", got)
	}

	f.newConn()
	f.push("other", 4, nil)
	done := make(chan feedEntry, 1)
	go func() {
		e, _, _ := f.next()
		done <- e
	}()
	time.Sleep(50 * time.Millisecond)
	select {
	case e := <-done:
		t.Fatalf("paquet %d rendu avant l'ouverture de la reconnexion", e.id)
	default:
	}
	f.open("other", 0)
	if e := <-done; e.id != 4 {
		t.Fatalf("paquet %d rendu, attendu 4", e.id)
	}
	f.close()
	if _, _, ok := f.next(); ok {
		t.Fatal("file fermée qui rend encore un paquet")
	}
}
