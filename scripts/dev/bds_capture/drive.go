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
// PlayerAuthInput (ClientPredictedVehicle, VehicleRotation), as the real client does, then releases them. It does not
// move the vehicle itself: the position it reports stays where it was, so that the server reveals its own simulation
// of the vehicle by its corrections (CorrectPlayerMovePrediction of type 1).
type driveStep struct {
	Vehicle string `json:"vehicle"`
	// Move vector [x, z], z forward; only the forward and backward keys are flagged.
	Move    [2]float32 `json:"move"`
	Seconds float64    `json:"seconds"`
	// Idle: seconds kept seated with the keys released, the vehicle still in the input, at the end of the step.
	Idle float64 `json:"idle"`
}

type driveState struct {
	vehicle int64
	move    mgl32.Vec2
}

func (b *botSession) drive(d driveStep) string {
	b.mu.Lock()
	var unique int64
	best := float32(math.MaxFloat32)
	for id, e := range b.surv.entities {
		if e.typ != d.Vehicle || id == b.selfRuntime {
			continue
		}
		if dist := e.pos.Sub(b.pos).Len(); dist < best {
			best, unique = dist, e.unique
		}
	}
	if unique == 0 {
		b.mu.Unlock()
		return fmt.Sprintf("conduite : aucune entité %s connue", d.Vehicle)
	}
	b.driving = &driveState{vehicle: unique, move: mgl32.Vec2{d.Move[0], d.Move[1]}}
	b.mu.Unlock()
	time.Sleep(time.Duration(d.Seconds * float64(time.Second)))
	b.mu.Lock()
	b.driving.move = mgl32.Vec2{}
	b.mu.Unlock()
	time.Sleep(time.Duration(d.Idle * float64(time.Second)))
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
	pk.VehicleRotation = protocol.Option(mgl32.Vec2{b.pitch, b.yaw})
	pk.ClientPredictedVehicle = protocol.Option(d.vehicle)
}
