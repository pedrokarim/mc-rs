package main

import (
	"context"
	"crypto/ecdsa"
	"crypto/elliptic"
	"crypto/rand"
	"crypto/x509"
	"encoding/json"
	"errors"
	"fmt"
	"log"
	"net/http"
	"os"
	"path/filepath"
	"sync"
	"sync/atomic"
	"time"

	"github.com/df-mc/go-xsapi/v2/xal"
	"github.com/df-mc/go-xsapi/v2/xal/sisu"
	"github.com/df-mc/go-xsapi/v2/xal/xasd"
	"github.com/sandertv/gophertunnel/minecraft"
	"github.com/sandertv/gophertunnel/minecraft/auth"
	"golang.org/x/oauth2"
)

// Jetons Xbox Live du banc. Le 16 décembre 2026, après quelques centaines de demandes d'appareil des bancs (une par
// connexion, avec une clé neuve), device.auth.xboxlive.com répondait 400 aux appareils Android de la machine, et ne
// laissait passer qu'une demande de temps en temps (le banc est depuis passé sur iOS, voir xblConfig). Le jeton
// d'appareil, valable 14 jours, et sa clé sont donc gardés sur disque à côté du jeton Microsoft, partagés par tous
// les processus du banc ; chaque processus garde en plus sa session SISU (jetons utilisateur, titre et XSTS) par
// source de jeton Microsoft.

// errDeviceRefused : XASD a refusé la demande d'appareil. Le banc s'arrête au lieu de réessayer.
var errDeviceRefused = errors.New("Xbox Live refuse la demande d'appareil (device/authenticate)")

// deviceRefused garde le premier refus du processus : les connexions suivantes échouent sans requête.
var deviceRefused atomic.Pointer[error]

// xblDeviceRefused dit si XASD a refusé une demande d'appareil dans ce processus.
func xblDeviceRefused() bool { return deviceRefused.Load() != nil }

var (
	xblMu       sync.Mutex
	xblDevice   = &diskDeviceSource{conf: xblConfig.Config.Config}
	xblSessions = map[oauth2.TokenSource]*auth.XBLTokenCache{}
)

// dialXBL : Dialer.DialContext avec la session SISU de la source de jeton du dialer et l'appareil partagé.
func dialXBL(d minecraft.Dialer, network, addr string, timeout time.Duration) (*minecraft.Conn, error) {
	if refused := deviceRefused.Load(); refused != nil {
		return nil, *refused
	}
	ctx, cancel := context.WithTimeout(context.Background(), timeout)
	defer cancel()
	if d.TokenSource != nil {
		ctx = auth.WithXBLTokenCache(ctx, xblCache(d.TokenSource))
	}
	conn, err := d.DialContext(ctx, network, addr)
	if err != nil && xblDeviceRefused() {
		return nil, fmt.Errorf("%w : %v", errDeviceRefused, err)
	}
	return conn, err
}

// xblCache rend le cache de jetons de src, créé au premier appel avec l'appareil gardé sur disque.
func xblCache(src oauth2.TokenSource) *auth.XBLTokenCache {
	xblMu.Lock()
	defer xblMu.Unlock()
	cache, ok := xblSessions[src]
	if !ok {
		session := xblConfig.New(src, &sisu.SessionConfig{DeviceTokenSource: xblDevice})
		cache = xblConfig.ReuseTokenCache(session)
		xblSessions[src] = cache
	}
	return cache
}

// storedDevice : contenu du fichier de l'appareil. La clé signe les requêtes au nom du jeton : les deux vont ensemble.
type storedDevice struct {
	Token *xasd.Token `json:"token"`
	Key   []byte      `json:"key"` // clé EC P-256, DER (x509.MarshalECPrivateKey)
}

// diskDeviceSource : xasd.TokenSource dont le jeton et la clé sont lus et écrits dans le dossier du jeton Microsoft,
// sous un verrou de fichier pour que deux processus lancés ensemble n'en demandent pas chacun un.
type diskDeviceSource struct {
	conf xal.Config

	mu  sync.Mutex
	t   *xasd.Token
	key *ecdsa.PrivateKey
}

func deviceTokenPath() string {
	return filepath.Join(filepath.Dir(defaultTokenPath()), "bds-capture-device-"+xblConfigName+".json")
}

func (s *diskDeviceSource) DeviceToken(ctx context.Context) (*xasd.Token, error) {
	s.mu.Lock()
	defer s.mu.Unlock()
	if refused := deviceRefused.Load(); refused != nil {
		return nil, *refused
	}
	if s.t.Valid() {
		return s.t, nil
	}
	path := deviceTokenPath()
	unlock, err := lockFile(path + ".lock")
	if err != nil {
		return nil, err
	}
	defer unlock()
	// Un autre processus a pu obtenir un appareil pendant l'attente du verrou.
	if stored, key := readDevice(path); stored != nil && key != nil {
		s.key = key
		if stored.Valid() {
			s.t = stored
			return s.t, nil
		}
	}
	if s.key == nil {
		if s.key, err = newProofKey(); err != nil {
			return nil, err
		}
	}
	t, err := xasd.Authenticate(ctx, s.conf, s.key)
	if err != nil {
		var status *xal.StatusError
		if errors.As(err, &status) && (status.StatusCode == http.StatusBadRequest || status.StatusCode == http.StatusTooManyRequests) {
			refused := fmt.Errorf("%w : %v", errDeviceRefused, err)
			deviceRefused.Store(&refused)
			log.Printf("%v ; plus aucune connexion Xbox Live dans ce processus", refused)
			return nil, refused
		}
		return nil, err
	}
	s.t = t
	der, err := x509.MarshalECPrivateKey(s.key)
	if err == nil {
		var data []byte
		if data, err = json.Marshal(storedDevice{Token: t, Key: der}); err == nil {
			err = writeFileAtomic(path, data)
		}
	}
	if err != nil {
		log.Printf("appareil Xbox Live non enregistré : %v", err)
	}
	return s.t, nil
}

func (s *diskDeviceSource) ProofKey() *ecdsa.PrivateKey {
	s.mu.Lock()
	defer s.mu.Unlock()
	if s.key == nil {
		if _, key := readDevice(deviceTokenPath()); key != nil {
			s.key = key
		} else if key, err := newProofKey(); err == nil {
			s.key = key
		} else {
			panic(err)
		}
	}
	return s.key
}

// newProofKey : clé P-256 d'un nouvel appareil, comme xasd.ReuseTokenSource.
func newProofKey() (*ecdsa.PrivateKey, error) {
	return ecdsa.GenerateKey(elliptic.P256(), rand.Reader)
}

// readDevice lit le fichier de l'appareil ; nil, nil s'il manque ou ne se lit pas.
func readDevice(path string) (*xasd.Token, *ecdsa.PrivateKey) {
	data, err := os.ReadFile(path)
	if err != nil {
		return nil, nil
	}
	var stored storedDevice
	if json.Unmarshal(data, &stored) != nil || len(stored.Key) == 0 {
		return nil, nil
	}
	key, err := x509.ParseECPrivateKey(stored.Key)
	if err != nil {
		return nil, nil
	}
	return stored.Token, key
}

// writeFileAtomic écrit à côté puis renomme : un lecteur sans verrou ne voit jamais un fichier à moitié écrit.
func writeFileAtomic(path string, data []byte) error {
	if err := os.MkdirAll(filepath.Dir(path), 0o700); err != nil {
		return err
	}
	tmp := path + ".tmp"
	if err := os.WriteFile(tmp, data, 0o600); err != nil {
		return err
	}
	return os.Rename(tmp, path)
}

// lockFile prend le verrou par création exclusive du fichier. Une demande d'appareil dure au plus 30 s (délai du
// client HTTP de go-xsapi) : un verrou plus vieux que 2 min est celui d'un processus tué, il est repris.
func lockFile(path string) (func(), error) {
	if err := os.MkdirAll(filepath.Dir(path), 0o700); err != nil {
		return nil, err
	}
	deadline := time.Now().Add(3 * time.Minute)
	for {
		f, err := os.OpenFile(path, os.O_CREATE|os.O_EXCL|os.O_WRONLY, 0o600)
		if err == nil {
			fmt.Fprintf(f, "%d\n", os.Getpid())
			f.Close()
			return func() { os.Remove(path) }, nil
		}
		if !errors.Is(err, os.ErrExist) {
			return nil, err
		}
		if info, statErr := os.Stat(path); statErr == nil && time.Since(info.ModTime()) > 2*time.Minute {
			os.Remove(path)
			continue
		}
		if time.Now().After(deadline) {
			return nil, fmt.Errorf("verrou de l'appareil Xbox Live toujours pris : %s", path)
		}
		time.Sleep(500 * time.Millisecond)
	}
}
