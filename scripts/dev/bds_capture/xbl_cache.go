package main

import (
	"context"
	"time"

	"github.com/sandertv/gophertunnel/minecraft"
	"github.com/sandertv/gophertunnel/minecraft/auth"
)

// xblCache : jetons Xbox Live partagés par toutes les connexions du processus (jeton d'appareil, session SISU, jetons
// XSTS). Sans lui, chaque connexion demandait à XASD un nouvel appareil Android avec une clé neuve : le 16 décembre
// 2026, après quelques centaines de demandes des bancs, device.auth.xboxlive.com répondait 400 aux appareils Android
// de la machine (iOS passait encore).
var xblCache = auth.AndroidConfig.NewTokenCache()

// dialXBL : Dialer.DialTimeout avec le cache de jetons du processus.
func dialXBL(d minecraft.Dialer, network, addr string, timeout time.Duration) (*minecraft.Conn, error) {
	ctx, cancel := context.WithTimeout(auth.WithXBLTokenCache(context.Background(), xblCache), timeout)
	defer cancel()
	return d.DialContext(ctx, network, addr)
}
