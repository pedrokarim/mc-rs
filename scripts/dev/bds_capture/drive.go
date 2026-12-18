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
	// Before: seconds seated with the vehicle in the input and the keys released, at the start of the step, counted in
	// inputs (a multiple of 6, 0.3 s, holds as many server corrections on every run).
	Before float64 `json:"before"`
	// Idle: seconds kept seated with the keys released, the vehicle still in the input, at the end of the step.
	Idle float64 `json:"idle"`
	// Predict: the bot moves the boat itself and reports its position (boatTick).
	Predict bool `json:"predict"`
	// Sync: the step starts with the next vehicle correction (Before, then the keys, from the third input after it),
	// so that the corrections the server sends every 6 inputs fall on the same ticks of the drive on both servers.
	Sync bool `json:"sync"`
	// Then: further keys held one after the other once Seconds has run, before Idle.
	Then []driveKeys `json:"then"`
	// Offset: added to the position the bot reports with Predict, to measure how far the server lets a client be
	// wrong before it corrects it.
	Offset [3]float32 `json:"offset"`
	// Paddle: also sets PaddlingLeft and PaddlingRight, the right paddle for forward or left, the left one for
	// forward or right (ROW_TIME_RIGHT and ROW_TIME_LEFT that BDS sends for these keys).
	Paddle bool `json:"paddle"`
	// FlagsOnly: the keys go in the input flags only, with a zero move vector, to see which of the two BDS reads.
	FlagsOnly bool `json:"flags_only"`
}

// driveKeys: keys held for a while, in a step's Then list.
type driveKeys struct {
	Move    [2]float32 `json:"move"`
	Seconds float64    `json:"seconds"`
}

// Boat on water, measured on BDS 1.26.70.3 (dev-docs/44-MOUVEMENT-ET-SOUS-CHUNKS.md, « Montures »), the model of
// entity_interact/boat_motion.rs in mc-rs: each paddle rows from the move vector (the step BDS adds to ROW_TIME_LEFT
// and ROW_TIME_RIGHT), their difference turns the boat, their sum pushes it along its axis (cos yaw, sin yaw), water
// drags speed and turn by 0.81, and a slow turning boat turns faster and is pushed less.
const (
	boatRowStep     = 0.04125
	boatRowLag      = 0.001375
	boatRowCycle    = 10
	boatBackRow     = -0.15
	boatWaterDrag   = 0.81
	boatPushPerRow  = 0.9
	boatTurnPerRow  = 27.0
	boatSlowSpeed   = 0.111
	boatSlowPush    = 0.9
	boatSlowTurn    = 1.6
	boatCorrections = 6
)

type driveState struct {
	vehicle int64
	move    mgl32.Vec2
	// Prediction (driveStep.Predict): the boat as the bot moves it, and what each input sent held, replayed after a
	// correction from the tick it names, as the client does.
	predict           bool
	runtime           uint64
	pos               mgl32.Vec3
	vel               mgl32.Vec3
	yaw, turn         float32
	rowing            [2]int
	sent              map[uint64]sentInput
	offset            mgl32.Vec3
	paddle, flagsOnly bool
	// corrections: vehicle corrections received since the step began, the last one for the input correctionTick
	// (driveStep.Sync).
	corrections    int
	correctionTick uint64
	// plan: keys still to hold from the input planStart on, consumed one input at a time by driveInput.
	plan      []driveHold
	planStart uint64
}

// driveHold: keys held for a number of inputs.
type driveHold struct {
	move   mgl32.Vec2
	inputs int
}

// driveSyncDelay: inputs between the vehicle correction a synchronised step waits for and its first key; the
// correction of an input reaches the bot before it has sent two more.
const driveSyncDelay = 3

// inputsOf: inputs sent in this many seconds.
func inputsOf(seconds float64) int { return int(math.Round(seconds * 20)) }

// sentInput: keys of an input sent while predicting, and the paddles' rowing counts after it.
type sentInput struct {
	move   mgl32.Vec2
	rowing [2]int
}

// boatRow returns the row step of each paddle (left, right) for move and counts the inputs each one rows for.
func (d *driveState) boatRow(move mgl32.Vec2) [2]float32 {
	x, z := float64(move.X()), float64(move.Y())
	if l := math.Hypot(x, z); l > 1 {
		x, z = x/l, z/l
	}
	var outer float64
	switch {
	case z > 0:
		outer = math.Sqrt(1 + x*x)
	case z < 0:
		outer = boatBackRow
	default:
		outer = math.Abs(x)
	}
	inner := outer * (1 - math.Abs(x))
	pulls := [2]float64{outer, inner}
	if (x >= 0) == (z >= 0) {
		pulls = [2]float64{inner, outer}
	}
	var steps [2]float32
	for side, pull := range pulls {
		if pull == 0 {
			d.rowing[side] = 0
			continue
		}
		step := pull * boatRowStep
		if d.rowing[side]%boatRowCycle != 0 {
			step -= math.Copysign(boatRowLag, pull)
		}
		d.rowing[side]++
		steps[side] = float32(step)
	}
	return steps
}

// boatTick moves the predicted boat by one tick with the keys of move.
func (d *driveState) boatTick(move mgl32.Vec2) {
	row := d.boatRow(move)
	left, right := row[0], row[1]
	pushFactor, turnFactor := float32(1), float32(1)
	if right != left && float32(math.Hypot(float64(d.vel[0]), float64(d.vel[2]))) < boatSlowSpeed {
		pushFactor, turnFactor = boatSlowPush, boatSlowTurn
	}
	d.turn = d.turn*boatWaterDrag - boatTurnPerRow*(right-left)*turnFactor
	d.yaw += d.turn
	push := boatPushPerRow * (left + right) * pushFactor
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
	if d == nil {
		return
	}
	d.corrections++
	d.correctionTick = p.Tick
	if !d.predict {
		return
	}
	d.pos, d.vel, d.yaw = p.Position, p.Delta, p.Rotation.Y()
	d.turn, _ = p.VehicleAngularVelocity.Value()
	if s, ok := d.sent[p.Tick]; ok {
		d.rowing = s.rowing
	}
	for t := p.Tick + 1; t < b.tick; t++ {
		if s, ok := d.sent[t]; ok {
			d.boatTick(s.move)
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
	e := b.surv.entities[runtime]
	b.driving = &driveState{vehicle: unique, predict: d.Predict, runtime: runtime, pos: e.pos, yaw: e.yaw,
		sent: map[uint64]sentInput{}, offset: mgl32.Vec3(d.Offset), paddle: d.Paddle, flagsOnly: d.FlagsOnly}
	b.mu.Unlock()
	// Keys held for a number of inputs (20 a second), counted by driveInput, so that a run holds them as long as the
	// other whatever the timing of the bot.
	var plan []driveHold
	if n := inputsOf(d.Before); n > 0 {
		plan = append(plan, driveHold{mgl32.Vec2{}, n})
	}
	plan = append(plan, driveHold{mgl32.Vec2{d.Move[0], d.Move[1]}, inputsOf(d.Seconds)})
	for _, k := range d.Then {
		plan = append(plan, driveHold{mgl32.Vec2{k.Move[0], k.Move[1]}, inputsOf(k.Seconds)})
	}
	plan = append(plan, driveHold{mgl32.Vec2{}, inputsOf(d.Idle)})
	b.mu.Lock()
	seen, start := b.driving.corrections, b.tick+1
	b.mu.Unlock()
	if d.Sync {
		for i := 0; i < 100; i++ {
			time.Sleep(5 * time.Millisecond)
			b.mu.Lock()
			got, tick := b.driving.corrections, b.driving.correctionTick
			b.mu.Unlock()
			if got > seen {
				start = tick + driveSyncDelay
				break
			}
		}
	}
	b.runPlan(plan, start)
	// Still seated, the client keeps the vehicle in its inputs until it leaves it (trackEntities forgets the vehicle
	// when it is removed); without it, BDS turns to corrections of type 0, of the player.
	return ""
}

// runPlan holds the keys of plan from the input start on and returns once driveInput has sent them all.
func (b *botSession) runPlan(plan []driveHold, start uint64) {
	b.mu.Lock()
	b.driving.plan, b.driving.planStart = plan, start
	b.mu.Unlock()
	for {
		time.Sleep(10 * time.Millisecond)
		b.mu.Lock()
		done := len(b.driving.plan) == 0
		b.mu.Unlock()
		if done {
			return
		}
	}
}

// driveInput adds the vehicle and the held keys to the input of the tick; called by sendInput with mu held.
func (b *botSession) driveInput(pk *packet.PlayerAuthInput, flags *protocol.InputFlags) {
	d := b.driving
	if d == nil {
		return
	}
	d.move = mgl32.Vec2{}
	if len(d.plan) > 0 && b.tick >= d.planStart {
		d.move = d.plan[0].move
		if d.plan[0].inputs--; d.plan[0].inputs <= 0 {
			d.plan = d.plan[1:]
		}
	}
	if !d.flagsOnly {
		pk.MoveVector, pk.RawMoveVector, pk.AnalogueMoveVector = d.move, d.move, d.move
	}
	if d.paddle && (d.move.Y() > 0 || d.move.X() < 0) {
		flags.Set(packet.InputFlagPaddlingLeft)
	}
	if d.paddle && (d.move.Y() > 0 || d.move.X() > 0) {
		flags.Set(packet.InputFlagPaddlingRight)
	}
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
	d.sent[b.tick] = sentInput{move: d.move, rowing: d.rowing}
	delete(d.sent, b.tick-64)
	// In a vehicle that the client predicts, the position of the input is the vehicle's: BDS corrects a bot that
	// reports its seat (eyes 1.02, 1.42 or 1.62 above the boat) every 6 inputs, and never one that reports the boat.
	b.pos = d.pos.Add(d.offset)
	pk.Position = b.pos
	pk.Delta = mgl32.Vec3{d.vel.X(), 0, d.vel.Z()}
	pk.VehicleRotation = protocol.Option(mgl32.Vec2{0, d.yaw})
}
