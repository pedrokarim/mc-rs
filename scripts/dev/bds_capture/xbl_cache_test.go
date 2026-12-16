package main

import (
	"crypto/x509"
	"encoding/json"
	"errors"
	"fmt"
	"net"
	"os"
	"path/filepath"
	"testing"
	"time"

	"github.com/df-mc/go-xsapi/v2/xal/xasd"
)

// Le jeton d'appareil et sa clé relus du disque sont ceux qui ont été écrits.
func TestDeviceFileRoundTrip(t *testing.T) {
	path := filepath.Join(t.TempDir(), "device.json")
	key, err := newProofKey()
	if err != nil {
		t.Fatal(err)
	}
	der, _ := x509.MarshalECPrivateKey(key)
	token := &xasd.Token{Token: "jwt", NotAfter: time.Now().Add(14 * 24 * time.Hour)}
	data, _ := json.Marshal(storedDevice{Token: token, Key: der})
	if err := writeFileAtomic(path, data); err != nil {
		t.Fatal(err)
	}
	got, gotKey := readDevice(path)
	if got == nil || gotKey == nil || got.Token != "jwt" || !got.Valid() || !gotKey.Equal(key) {
		t.Fatalf("relu : %+v, clé identique %v", got, gotKey != nil && gotKey.Equal(key))
	}
}

// Un verrou pris bloque le suivant ; un verrou de plus de 2 min (processus tué) est repris.
func TestDeviceLock(t *testing.T) {
	path := filepath.Join(t.TempDir(), "device.lock")
	unlock, err := lockFile(path, deviceLockStale, deviceLockWait)
	if err != nil {
		t.Fatal(err)
	}
	if _, err := os.OpenFile(path, os.O_CREATE|os.O_EXCL, 0o600); err == nil {
		t.Fatal("verrou pris deux fois")
	}
	old := time.Now().Add(-3 * time.Minute)
	os.Chtimes(path, old, old)
	again, err := lockFile(path, deviceLockStale, deviceLockWait)
	if err != nil {
		t.Fatal(err)
	}
	again()
	unlock()
	if _, err := os.Stat(path); !os.IsNotExist(err) {
		t.Fatalf("verrou laissé : %v", err)
	}
}

// Le verrou de connexion d'un autre processus, plus jeune que le délai de connexion et sa marge, n'est pas repris
// (la connexion peut encore tourner) ; au-delà, il est repris.
func TestDialLockFollowsDialTimeout(t *testing.T) {
	path := filepath.Join(t.TempDir(), "dial.lock")
	if err := os.WriteFile(path, []byte("1\n"), 0o600); err != nil {
		t.Fatal(err)
	}
	// Celui qui attend a un délai court (15 s, second joueur) : le verrou d'une connexion d'une minute reste à lui.
	stale := dialLockStale(15 * time.Second)
	running := time.Now().Add(-80 * time.Second)
	os.Chtimes(path, running, running)
	if _, err := lockFile(path, stale, time.Second); err == nil {
		t.Fatal("verrou d'une connexion en cours repris")
	}
	abandoned := time.Now().Add(-stale - time.Second)
	os.Chtimes(path, abandoned, abandoned)
	unlock, err := lockFile(path, stale, time.Second)
	if err != nil {
		t.Fatalf("verrou abandonné gardé : %v", err)
	}
	unlock()
}

// Le 429 de la chaîne Minecraft, tel que gophertunnel le rend, est reconnu ; un autre échec ne l'est pas.
func TestAuthChainTooManyIsRecognised(t *testing.T) {
	inner := fmt.Errorf("request Minecraft auth chain: %w",
		errors.New("POST https://multiplayer.minecraft.net/authentication: 429 Too Many Requests"))
	err := &net.OpError{Op: "dial", Net: "minecraft", Err: inner}
	if !isAuthChainTooMany(err) {
		t.Fatalf("429 non reconnu : %v", err)
	}
	if isAuthChainTooMany(errors.New("POST https://multiplayer.minecraft.net/authentication: 500 Internal Server Error")) {
		t.Fatal("500 pris pour un 429")
	}
	if isAuthChainTooMany(nil) {
		t.Fatal("nil pris pour un 429")
	}
}
