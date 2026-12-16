package main

import (
	"encoding/json"
	"flag"
	"log"
	"os"
	"path/filepath"
	"sync"

	"github.com/sandertv/gophertunnel/minecraft/auth"
	"golang.org/x/oauth2"
)

// xblConfig : titre Minecraft au nom duquel le bot se connecte à Xbox Live. Depuis le 16 décembre 2026,
// device.auth.xboxlive.com refuse (400) les appareils Android de la machine et accepte les appareils iOS : le banc
// se connecte comme le Minecraft d'iOS. Le jeton Microsoft dépend du client OAuth du titre (ClientID), d'où un
// fichier par titre ; l'ancien fichier Android, bds-capture-token.json, reste en place. Gophertunnel envoie
// toujours DeviceOS Android dans le login : seul le titleId de la chaîne change.
var xblConfig = auth.IOSConfig

// xblConfigName nomme les fichiers du jeton Microsoft et de l'appareil de xblConfig.
const xblConfigName = "ios"

// defaultTokenPath place le jeton dans le dossier de configuration de l'utilisateur, jamais dans le dépôt.
func defaultTokenPath() string {
	name := "bds-capture-token-" + xblConfigName + ".json"
	dir, err := os.UserConfigDir()
	if err != nil {
		return name
	}
	return filepath.Join(dir, "mc-rs", name)
}

// savingTokenSource rafraîchit le jeton Microsoft et l'enregistre à chaque changement, pour ne demander
// la connexion (code d'appareil) qu'une seule fois.
type savingTokenSource struct {
	mu   sync.Mutex
	src  oauth2.TokenSource
	path string
	last string
}

func (s *savingTokenSource) Token() (*oauth2.Token, error) {
	s.mu.Lock()
	defer s.mu.Unlock()
	t, err := s.src.Token()
	if err != nil {
		return nil, err
	}
	if t.RefreshToken != s.last {
		s.last = t.RefreshToken
		if data, err := json.Marshal(t); err == nil {
			os.MkdirAll(filepath.Dir(s.path), 0o700)
			if err := os.WriteFile(s.path, data, 0o600); err != nil {
				log.Printf("jeton non enregistré : %v", err)
			}
		}
	}
	return t, nil
}

// tokenSource charge le jeton enregistré dans path, ou lance la connexion par code d'appareil
// (https://www.microsoft.com/link).
func tokenSource(path string) (oauth2.TokenSource, error) {
	var token *oauth2.Token
	if data, err := os.ReadFile(path); err == nil {
		token = new(oauth2.Token)
		if err := json.Unmarshal(data, token); err != nil {
			return nil, err
		}
	} else {
		t, err := xblConfig.RequestLiveToken()
		if err != nil {
			return nil, err
		}
		token = t
	}
	src := &savingTokenSource{src: xblConfig.RefreshTokenSource(token), path: path}
	if _, err := src.Token(); err != nil {
		return nil, err
	}
	return src, nil
}

// loginCommand : `bds-capture login`. Demande le jeton Microsoft de xblConfig par code d'appareil s'il manque, ou le
// rafraîchit, puis s'arrête sans contacter Xbox Live.
func loginCommand(args []string) {
	fs := flag.NewFlagSet("login", flag.ExitOnError)
	tokenPath := fs.String("token", defaultTokenPath(), "jeton Microsoft enregistré (hors du dépôt)")
	fs.Parse(args)
	if _, err := tokenSource(*tokenPath); err != nil {
		log.Fatalf("authentification : %v", err)
	}
	log.Printf("jeton Microsoft enregistré : %s", *tokenPath)
}
