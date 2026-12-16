package main

import (
	"log"
	"strings"
	"time"

	"github.com/sandertv/gophertunnel/minecraft"
	"github.com/sandertv/gophertunnel/minecraft/protocol/packet"
)

// Vie du bot pendant une suite. Un bot mort ou déconnecté ne fait plus rien dans les harnais suivants : le banc
// comparait alors du vide sans le dire (le 15 décembre 2026, des poissons d'argent du harnais `infestes` ont tué
// le bot de BDS). Chaque harnais où le bot meurt sans l'avoir déclaré (`expectDeath`) échoue, puis le bot
// réapparaît, ou se reconnecte, avant le harnais suivant.

// lifeState : morts et connexion perdue, sous b.mu.
type lifeState struct {
	// Morts vues depuis la connexion : santé tombée à 0, ou Respawn à l'état 0 hors de la connexion.
	deaths int
	// down : mort pas encore suivie d'une santé positive (une mort compte une fois, quel que soit le signal).
	down bool
	// Connexion dont la lecture a échoué, et l'erreur. Une connexion remplacée depuis (étapes de reconnexion,
	// redémarrage du serveur) n'est plus celle du bot : sa perte était voulue.
	lostConn *minecraft.Conn
	lostErr  string
}

// lifeMark : état de vie au début d'un harnais.
type lifeMark struct{ deaths int }

// trackLife suit la santé et les Respawn du joueur ; appelé au début de handle.
func (b *botSession) trackLife(pk packet.Packet) {
	b.mu.Lock()
	defer b.mu.Unlock()
	switch p := pk.(type) {
	case *packet.UpdateAttributes:
		if p.EntityRuntimeID != b.selfRuntime {
			return
		}
		for _, a := range p.Attributes {
			if a.Name == "minecraft:health" {
				b.noteHealth(a.Value)
			}
		}
	case *packet.Respawn:
		// L'état 0 hors de la connexion annonce une mort (le serveur attend le bouton « Réapparaître »).
		if (p.EntityRuntimeID == b.selfRuntime || p.EntityRuntimeID == 0) && !b.loggingIn &&
			p.State == packet.RespawnStateSearchingForSpawn {
			b.noteHealth(0)
		}
	}
}

// noteHealth compte une mort au passage de la santé à 0 (sous b.mu).
func (b *botSession) noteHealth(v float32) {
	switch {
	case v <= 0 && !b.life.down:
		b.life.down = true
		b.life.deaths++
	case v > 0:
		b.life.down = false
	}
}

// noteDisconnect retient la perte de la connexion conn (lecture en échec hors de la fermeture du bot).
func (b *botSession) noteDisconnect(conn *minecraft.Conn, err error) {
	b.mu.Lock()
	b.life.lostConn, b.life.lostErr = conn, err.Error()
	b.mu.Unlock()
}

// disconnected : la connexion en cours du bot est perdue ; renvoie l'erreur de lecture.
func (b *botSession) disconnected() (string, bool) {
	b.mu.Lock()
	defer b.mu.Unlock()
	if b.life.lostConn != nil && b.life.lostConn == b.conn {
		return b.life.lostErr, true
	}
	return "", false
}

func (b *botSession) markLife() lifeMark {
	b.mu.Lock()
	defer b.mu.Unlock()
	return lifeMark{deaths: b.life.deaths}
}

// lifeIncident : ce qui est arrivé au bot depuis mark pendant le harnais h, vide si rien. Une mort ou une
// déconnexion déclarée par le harnais n'en est pas un. L'erreur de lecture d'une connexion perdue reste dans le
// journal (elle contient les adresses de la machine, que le rapport publié ne doit pas porter).
func (b *botSession) lifeIncident(mark lifeMark, h harness, server string) string {
	if _, lost := b.disconnected(); lost && !h.ExpectDisconnect {
		return "bot déconnecté de " + server
	}
	b.mu.Lock()
	died := b.life.deaths - mark.deaths
	b.mu.Unlock()
	if died > 0 && !h.ExpectDeath {
		return "bot mort sur " + server
	}
	return ""
}

// recoverBot remet le bot en jeu avant le harnais suivant : reconnexion si la connexion est perdue, bouton
// « Réapparaître » s'il est mort. stayDead (leavesDead) le laisse mort. Renvoie l'échec de la reprise.
func (b *botSession) recoverBot(stayDead bool) string {
	if _, lost := b.disconnected(); lost {
		log.Printf("[%s] connexion perdue : reconnexion", b.target)
		if inc := b.redial(2 * time.Second); inc != "" {
			return inc
		}
		b.mu.Lock()
		b.life.down = false
		b.mu.Unlock()
		return ""
	}
	b.mu.Lock()
	down := b.life.down || b.dead
	b.mu.Unlock()
	if !down || stayDead {
		return ""
	}
	log.Printf("[%s] bot mort : réapparition", b.target)
	b.requestRespawn()
	deadline := time.Now().Add(5 * time.Second)
	for time.Now().Before(deadline) {
		b.mu.Lock()
		down = b.life.down || b.dead
		b.mu.Unlock()
		if !down {
			return ""
		}
		time.Sleep(50 * time.Millisecond)
	}
	return "bot toujours mort après la réapparition"
}

// leavesDead : le harnais tue le joueur sans le faire réapparaître (étape respawn) ; le bot reste mort pour le
// harnais suivant, qui mesure la réapparition (`joueur/mort` puis `joueur/reapparition`).
func leavesDead(h harness) bool {
	if !h.ExpectDeath {
		return false
	}
	for _, st := range append(append([]step(nil), h.Prepare...), h.Steps...) {
		if st.Respawn {
			return false
		}
	}
	return true
}

// lifeDiffs : écarts dus à la vie des deux bots pendant le harnais name.
func lifeDiffs(name string, ref, mine *targetRun) []string {
	var out []string
	for _, t := range []*targetRun{ref, mine} {
		if inc := t.life[name]; inc != "" {
			out = append(out, inc)
		}
	}
	return out
}

// withBotName remplace {bot} par le nom du joueur du banc, qui diffère d'un serveur à l'autre (gamertag Xbox chez
// BDS, nom hors ligne chez mc-rs) : `allowlist add {bot}`, `kick {bot}`.
func (b *botSession) withBotName(line string) string {
	return strings.ReplaceAll(line, "{bot}", b.name)
}
