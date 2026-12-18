package main

import (
	"sync"

	"golang.org/x/oauth2"
)

// offlineBotName : nom du joueur du banc quand il se connecte sans compte Xbox. BDS 1.26.70.3 accepte en NetherNet
// un joueur hors ligne quand online-mode est à faux, et mc-rs en RakNet ; seules les suites qui exigent
// l'authentification (online_mode) ont besoin du compte, ce qui épargne à toutes les autres les refus de Xbox Live.
const offlineBotName = "BancMcrs"

// botOnline dit si le joueur du banc se connecte avec le compte Xbox dans la suite s : quand la suite exige
// l'authentification, partout avec -xbox, et vers mc-rs en NetherNet, où mc-rs exige l'identité signée d'un compte.
func (cfg parityConfig) botOnline(s *suite) bool {
	return cfg.xbox || s.World.OnlineMode || cfg.mcrsNetwork == "nethernet"
}

// lazyToken : jeton Microsoft chargé (et rafraîchi) au premier besoin seulement. Un processus qui ne joue que des
// suites hors ligne ne le lit jamais et ne contacte ni Microsoft ni Xbox Live.
type lazyToken struct {
	path string
	once sync.Once
	src  oauth2.TokenSource
	err  error
}

func (t *lazyToken) get() (oauth2.TokenSource, error) {
	t.once.Do(func() { t.src, t.err = tokenSource(t.path) })
	return t.src, t.err
}
