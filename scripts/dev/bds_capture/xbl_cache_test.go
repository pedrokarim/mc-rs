package main

import (
	"crypto/x509"
	"encoding/json"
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
	unlock, err := lockFile(path)
	if err != nil {
		t.Fatal(err)
	}
	if _, err := os.OpenFile(path, os.O_CREATE|os.O_EXCL, 0o600); err == nil {
		t.Fatal("verrou pris deux fois")
	}
	old := time.Now().Add(-3 * time.Minute)
	os.Chtimes(path, old, old)
	again, err := lockFile(path)
	if err != nil {
		t.Fatal(err)
	}
	again()
	unlock()
	if _, err := os.Stat(path); !os.IsNotExist(err) {
		t.Fatalf("verrou laissé : %v", err)
	}
}
