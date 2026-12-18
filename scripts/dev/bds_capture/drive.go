package main

import (
	"fmt"
	"math"
	"time"

	"github.com/go-gl/mathgl/mgl32"
	"github.com/sandertv/gophertunnel/minecraft/protocol"
	"github.com/sandertv/gophertunnel/minecraft/protocol/packet"
)

// driveStep: the bot, already seated (interact step), holds the movement keys for a while with the vehicle in its
// PlayerAuthInput (ClientPredictedVehicle, VehicleRotation), as the real client does, then releases them. Without
// Predict, it does not move the vehicle itself: the position it reports stays where it was, so that the server reveals
// its own simulation of the vehicle by its corrections (CorrectPlayerMovePrediction of type 1). With Predict, it moves
// the boat as the client does (boatTick) and reports the boat's position.
type driveStep struct {
	Vehicle string `json:"vehicle"`
	// Move vector [x, z], z forward, x positive to the left (Nukkit EntityBoat.onPlayerInput); the keys are flagged
	// from its signs.
	Move    [2]float32 `json:"move"`
	Seconds float64    `json:"seconds"`
	// Before: seconds seated with the vehicle in the input and the keys released, at the start of the step.
	Before float64 `json:"before"`
	// Idle: seconds kept seated with the keys released, the vehicle still in the input, at the end of the step.
	Idle float64 `json:"idle"`
	// Predict: the bot moves the boat itself and reports its position (boatTick); forward, backward or no key only.
	Predict bool `json:"predict"`
}

// Boat on water, measured on BDS 1.26.70.3 (suite montures, dev-docs/44-MOUVEMENT-ET-SOUS-CHUNKS.md, « Montures »):
// each tick the horizontal speed is multiplied by boatWaterDrag, then the key pushes along the boat's axis (its yaw
// minus 90 degrees); the boat moves by the new speed.
const (
	boatWaterDrag    = 0.81
	boatForwardPush  = 0.07177
	boatBackwardPush = 0.00866
)

type driveState struct {
	vehicle int64
	move    mgl32.Vec2
	// Prediction (driveStep.Predict): the boat as the bot moves it, and the keys of each input sent, replayed after a
	// correction from the tick it names, as the client does.
	predict bool
	runtime uint64
	pos     mgl32.Vec3
	vel     mgl32.Vec3
	yaw     float32
	sent    map[uint64]mgl32.Vec2
}

// boatTick moves the predicted boat by one tick with the keys of move.
func (d *driveState) boatTick(move mgl32.Vec2) {
	var push float32
	switch {
	case move.Y() > 0:
		push = boatForwardPush
	case move.Y() < 0:
		push = -boatBackwardPush
	}
	yaw := float64(d.yaw) * math.Pi / 180
	d.vel[0] = d.vel[0]*boatWaterDrag + float32(math.Cos(yaw))*push
	d.vel[2] = d.vel[2]*boatWaterDrag + float32(math.Sin(yaw))*push
	d.pos[0] += d.vel[0]
	d.pos[2] += d.vel[2]
}

// driveCorrect applies a correction of type 1 to the predicted boat and replays the inputs sent after its tick;
// called by trackEntities with mu held.
func (b *botSession) driveCorrect(p *packet.CorrectPlayerMovePrediction) {
	d := b.driving
	if d == nil || !d.predict {
		return
	}
	d.pos, d.vel, d.yaw = p.Position, p.Delta, p.Rotation.Y()
	for t := p.Tick + 1; t < b.tick; t++ {
		if move, ok := d.sent[t]; ok {
			d.boatTick(move)
		}
	}
}

func (b *botSession) drive(d driveStep) string {
	b.mu.Lock()
	var unique int64
	var runtime uint64
	best := float32(math.MaxFloat32)
	for id, e := range b.surv.entities {
		if e.typ != d.Vehicle || id == b.selfRuntime {
			continue
		}
		if dist := e.pos.Sub(b.pos).Len(); dist < best {
			best, unique, runtime = dist, e.unique, id
		}
	}
	if unique == 0 {
		b.mu.Unlock()
		return fmt.Sprintf("conduite : aucune entité %s connue", d.Vehicle)
	}
	// shortcut: touches de côté refusées en mode prédit, à ouvrir quand la rotation du bateau aura une formule (doc 44).
	if d.Predict && d.Move[0] != 0 {
		b.mu.Unlock()
		return "conduite prédite : touches de côté non relevées (rotation du bateau)"
	}
	e := b.surv.entities[runtime]
	b.driving = &driveState{vehicle: unique, predict: d.Predict, runtime: runtime, pos: e.pos, yaw: e.yaw,
		sent: map[uint64]mgl32.Vec2{}}
	b.mu.Unlock()
	time.Sleep(time.Duration(d.Before * float64(time.Second)))
	b.mu.Lock()
	b.driving.move = mgl32.Vec2{d.Move[0], d.Move[1]}
	b.mu.Unlock()
	time.Sleep(time.Duration(d.Seconds * float64(time.Second)))
	b.mu.Lock()
	b.driving.move = mgl32.Vec2{}
	b.mu.Unlock()
	time.Sleep(time.Duration(d.Idle * float64(time.Second)))
	if d.Predict {
		// Still seated, the client keeps predicting its boat until it leaves it (trackEntities forgets the vehicle when
		// it is removed); without it, BDS corrects a client that stops reporting the vehicle.
		return ""
	}
	b.mu.Lock()
	b.driving = nil
	b.mu.Unlock()
	return ""
}

// driveInput adds the vehicle and the held keys to the input of the tick; called by sendInput with mu held.
func (b *botSession) driveInput(pk *packet.PlayerAuthInput, flags *protocol.InputFlags) {
	d := b.driving
	if d == nil {
		return
	}
	pk.MoveVector, pk.RawMoveVector, pk.AnalogueMoveVector = d.move, d.move, d.move
	if d.move.Y() > 0 {
		flags.Set(packet.InputFlagUp)
	}
	if d.move.Y() < 0 {
		flags.Set(packet.InputFlagDown)
	}
	if d.move.X() > 0 {
		flags.Set(packet.InputFlagLeft)
	}
	if d.move.X() < 0 {
		flags.Set(packet.InputFlagRight)
	}
	flags.Set(packet.InputFlagClientPredictedVehicle)
	pk.ClientPredictedVehicle = protocol.Option(d.vehicle)
	if !d.predict {
		pk.VehicleRotation = protocol.Option(mgl32.Vec2{b.pitch, b.yaw})
		return
	}
	// shortcut: hauteur reprise du dernier MoveActorDelta du bateau, sans les vagues du composant buoyant, à prédire
	// quand leur formule sera relevée (doc 44, « Montures »).
	d.boatTick(d.move)
	if e := b.surv.entities[d.runtime]; e != nil {
		d.pos[1] = e.pos.Y()
	}
	d.sent[b.tick] = d.move
	delete(d.sent, b.tick-64)
	// In a vehicle that the client predicts, the position of the input is the vehicle's: BDS corrects a bot that
	// reports its seat (eyes 1.02, 1.42 or 1.62 above the boat) every 6 inputs, and never one that reports the boat.
	b.pos = d.pos
	pk.Position = b.pos
	pk.Delta = mgl32.Vec3{d.vel.X(), 0, d.vel.Z()}
	pk.VehicleRotation = protocol.Option(mgl32.Vec2{0, d.yaw})
}
