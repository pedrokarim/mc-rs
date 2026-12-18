package main

import (
	"math"
	"time"

	"github.com/go-gl/mathgl/mgl32"
	"github.com/google/uuid"
	"github.com/sandertv/gophertunnel/minecraft/protocol"
	"github.com/sandertv/gophertunnel/minecraft/protocol/packet"
)

// keysStep: the bot, on foot, holds the movement keys for a number of inputs, as the real client sends them
// (MoveVector, RawMoveVector, AnalogueMoveVector and the Up, Down, Left and Right flags), without moving itself: the
// position it reports stays where it was, or where the last correction put it (from which it falls back like the
// client), so that the server reveals its own simulation of the player by its corrections
// (CorrectPlayerMovePrediction of type 0). Its inputs leave at once (sendInput).
type keysStep struct {
	// Move vector [x, z], z forward, x positive to the left.
	Move    [2]float32 `json:"move"`
	Seconds float64    `json:"seconds"`
	// Before: seconds with the keys released at the start of the step.
	Before float64 `json:"before"`
	// Idle: seconds with the keys released at the end of the step.
	Idle float64 `json:"idle"`
	// Sprint: the sprint key is held with the move keys (SprintDown, Sprinting, StartSprinting on the first input).
	Sprint bool `json:"sprint"`
	// Jump: the jump key is held for the step's seconds, with the move keys or alone (JumpDown, Jumping, StartJumping on
	// the first input).
	Jump bool `json:"jump"`
	// Sneak: the sneak key is held from the first input of the step to the end of the move keys (SneakDown,
	// Sneaking, StartSneaking on the first input, StopSneaking on the first input after).
	Sneak bool `json:"sneak"`
	// Scale: factors for MoveVector, RawMoveVector and AnalogueMoveVector, in that order, 0 for 1: the client
	// scales MoveVector when sneaking, the server may read any of the three.
	Scale [3]float32 `json:"scale"`
	// Predict: the bot walks itself on flat ground as the client does (keysWalk) and reports its position, which
	// the server should never correct.
	Predict bool `json:"predict"`
	// Slip: with Predict, the friction of the block the bot walks on (0.98 ice, 0.989 blue ice), 0.6 (stone) when
	// zero.
	Slip float32 `json:"slip"`
	// Sticky: with Predict, the bot walks on slime or honey: friction 0.8, and after the friction its horizontal
	// velocity × (0.4 + 0.2 × 0.0784), the step-on slowdown of BDS for a player on the ground.
	Sticky bool `json:"sticky"`
	// Swim: with Predict, the bot moves itself with the water physics (keysSwim) instead of walking.
	Swim bool `json:"swim"`
	// Floor: with Swim, the bot stays on the pool's floor (no vertical move, the ground stops the sink).
	Floor bool `json:"floor"`
	// Lava: with Swim, the bot moves with the lava physics (friction of 0.5, 0.02 down) instead of water's.
	Lava bool `json:"lava"`
	// Climb: with Predict, the bot stands against a ladder or a vine and climbs it as the client does (keysClimb),
	// down to the height it starts the step at.
	Climb bool `json:"climb"`
	// Descend: with Climb, the bot goes down this far each input while the keys are held, as a client going down
	// scaffolding faster than the server lets it.
	Descend float32 `json:"descend"`
	// Levitate, SlowFall: with Predict, the bot stays in place horizontally and moves up or down as the client does
	// under the levitation effect of that level or under slow falling (keysAir), down to Ground at most.
	Levitate int  `json:"levitate"`
	SlowFall bool `json:"slow_fall"`
	// Ground: eye height of the floor under the bot, for Levitate, SlowFall and Swim.
	Ground float32 `json:"ground"`
	// Command: a command (without its slash) the bot sends just before the first input of the step, without waiting
	// for its answer: the server applies it (an effect, for example) one input before the bot's own simulation starts,
	// where a command step would leave about 6 inputs between them.
	Command string `json:"command"`
	// Sync: the step starts with the next player correction (keys from the third input after it), so that the
	// corrections fall on the same ticks of the step on both servers.
	Sync bool `json:"sync"`
}

// keysState: keys still to hold, consumed one input at a time by keysInput.
type keysState struct {
	plan    []keysHold
	start   uint64
	sprint  bool
	jump    bool
	predict bool
	swim    bool
	floor   bool
	slip    float32
	sticky  bool
	descend float32
	lava    bool
	climb   bool
	// levitate, slowFall: the air physics of keysAir.
	levitate int
	slowFall bool
	// ground: with Climb, the height the bot started the step at, where it stops sliding down.
	ground float32
	// sneak: inputs left with the sneak key held, sneaking: it was held at the previous input.
	sneak    int
	sneaking bool
	scale    [3]float32
	// vx, vy, vz: velocity of the bot's own move (Predict), after the friction of the tick; vy only when swimming.
	vx, vy, vz float32
	// held: the keys of the previous input, for the Start and Stop flags.
	held keysHold
	// corrections: player corrections received during the step, the last one for the input correctionTick.
	corrections    int
	correctionTick uint64
}

// keysHold: keys held for a number of inputs.
type keysHold struct {
	move mgl32.Vec2
	// keys: the hold of the step's seconds, when the jump key is held even with no move key.
	keys   bool
	inputs int
}

// keys runs a keys step and returns once every input of it has been sent.
func (b *botSession) keys(k keysStep) string {
	var plan []keysHold
	if n := inputsOf(k.Before); n > 0 {
		plan = append(plan, keysHold{mgl32.Vec2{}, false, n})
	}
	plan = append(plan, keysHold{mgl32.Vec2{k.Move[0], k.Move[1]}, true, inputsOf(k.Seconds)})
	plan = append(plan, keysHold{mgl32.Vec2{}, false, inputsOf(k.Idle)})
	s := &keysState{descend: k.Descend, sticky: k.Sticky, slip: k.Slip, sprint: k.Sprint, jump: k.Jump, predict: k.Predict, swim: k.Swim, floor: k.Floor, lava: k.Lava, climb: k.Climb, levitate: k.Levitate, slowFall: k.SlowFall, ground: k.Ground, scale: k.Scale}
	if k.Sneak {
		s.sneak = inputsOf(k.Before) + inputsOf(k.Seconds)
	}
	b.mu.Lock()
	b.keysHeld, s.start = s, math.MaxUint64
	b.mu.Unlock()
	start := uint64(0)
	if k.Sync {
		for i := 0; i < 100; i++ {
			time.Sleep(5 * time.Millisecond)
			b.mu.Lock()
			got, tick := s.corrections, s.correctionTick
			b.mu.Unlock()
			if got > 0 {
				start = tick + driveSyncDelay
				break
			}
		}
	}
	b.mu.Lock()
	if start == 0 {
		start = b.tick + 1
	}
	s.plan, s.start = plan, start
	b.mu.Unlock()
	if k.Command != "" {
		b.conn.WritePacket(&packet.CommandRequest{
			CommandLine:   k.Command,
			CommandOrigin: protocol.CommandOrigin{Origin: protocol.CommandOriginPlayer, UUID: uuid.NewSHA1(uuid.NameSpaceOID, []byte(k.Command))},
			Version:       "latest",
		})
	}
	for {
		time.Sleep(10 * time.Millisecond)
		b.mu.Lock()
		done := len(s.plan) == 0
		if done {
			b.keysHeld = nil
		}
		b.mu.Unlock()
		if done {
			return ""
		}
	}
}

// keysCorrect notes a player correction for a Sync step and, with Predict, goes on from its velocity as the client
// does; called with mu held.
func (b *botSession) keysCorrect(p *packet.CorrectPlayerMovePrediction) {
	if s := b.keysHeld; s != nil && p.PredictionType == packet.PredictionTypePlayer {
		s.corrections++
		s.correctionTick = p.Tick
		if s.predict {
			s.vx, s.vy, s.vz = p.Delta[0], p.Delta[1], p.Delta[2]
		}
	}
}

// keysInput adds the held keys to the input of the tick; called by sendInput with mu held.
func (b *botSession) keysInput(pk *packet.PlayerAuthInput, flags *protocol.InputFlags) {
	s := b.keysHeld
	if s == nil {
		return
	}
	var hold keysHold
	if len(s.plan) > 0 && b.tick >= s.start {
		hold = s.plan[0]
		if s.plan[0].inputs--; s.plan[0].inputs <= 0 {
			s.plan = s.plan[1:]
		}
	}
	move, was, wasKeys := hold.move, s.held.move, s.held.keys
	s.held = hold
	jumping := s.jump && hold.keys
	if jumping {
		flags.Set(packet.InputFlagJumpDown)
		flags.Set(packet.InputFlagJumping)
		if !wasKeys {
			flags.Set(packet.InputFlagStartJumping)
		}
	}
	b.keysSneak(s, flags)
	switch {
	case s.predict && s.swim:
		b.keysSwim(s, move, pk)
	case s.predict && s.climb:
		b.keysClimb(s, move, jumping, pk)
	case s.predict && (s.levitate > 0 || s.slowFall):
		b.keysAir(s, pk)
	case s.predict:
		b.keysWalk(s, move, pk)
	}
	if move == (mgl32.Vec2{}) {
		if was != (mgl32.Vec2{}) && s.sprint {
			flags.Set(packet.InputFlagStopSprinting)
		}
		return
	}
	vectors := [3]*mgl32.Vec2{&pk.MoveVector, &pk.RawMoveVector, &pk.AnalogueMoveVector}
	for i, v := range vectors {
		*v = move
		if s.scale[i] != 0 {
			*v = move.Mul(s.scale[i])
		}
	}
	if move[1] > 0 {
		flags.Set(packet.InputFlagUp)
	}
	if move[1] < 0 {
		flags.Set(packet.InputFlagDown)
	}
	if move[0] > 0 {
		flags.Set(packet.InputFlagLeft)
	}
	if move[0] < 0 {
		flags.Set(packet.InputFlagRight)
	}
	first := was == (mgl32.Vec2{})
	if s.sprint {
		flags.Set(packet.InputFlagSprintDown)
		flags.Set(packet.InputFlagSprinting)
		if first {
			flags.Set(packet.InputFlagStartSprinting)
			if s.swim && !s.lava {
				flags.Set(packet.InputFlagStartSwimming)
			}
		}
	}
}

// keysSneak sets the sneak flags of the input; called with mu held.
func (b *botSession) keysSneak(s *keysState, flags *protocol.InputFlags) {
	if b.tick < s.start {
		return
	}
	if s.sneak > 0 {
		s.sneak--
		flags.Set(packet.InputFlagSneakDown)
		flags.Set(packet.InputFlagSneaking)
		if !s.sneaking {
			flags.Set(packet.InputFlagStartSneaking)
		}
		s.sneaking = true
		return
	}
	if s.sneaking {
		flags.Set(packet.InputFlagStopSneaking)
		s.sneaking = false
	}
}

// Walking on flat ground, measured on BDS 1.26.70.3 (dev-docs/44-MOUVEMENT-ET-SOUS-CHUNKS.md, « Joueur à pied »), the
// model of connection/player_motion.rs in mc-rs: the move vector, at most 1 long, × 0.98 × the movement speed (0.1,
// × 1.3 sprinting, × 0.3 sneaking) along the yaw, then the ground friction of stone (0.6 × 0.91). On a block of
// another friction (Slip), the acceleration is × 0.216 / friction³ and the ground friction friction × 0.91. The bot
// does not stop at the edge of a block when sneaking.
const (
	keysInputDamping   = 0.98
	keysWalkSpeed      = 0.1
	keysSprintFactor   = 1.3
	keysSneakFactor    = 0.3
	keysBlockFriction  = 0.6
	keysAirFriction    = 0.91
	keysStickyFriction = 0.8
	keysStepOnSlow     = 0.4 + 0.2*0.0784
)

// keysWalk moves the bot by one input of its own walk and reports the velocity after friction in Delta; called with
// mu held.
func (b *botSession) keysWalk(s *keysState, move mgl32.Vec2, pk *packet.PlayerAuthInput) {
	x, z := move[0], move[1]
	if l := float32(math.Hypot(float64(x), float64(z))); l > 1 {
		x, z = x/l, z/l
	}
	speed := float32(keysWalkSpeed)
	if s.sprint && move != (mgl32.Vec2{}) {
		speed *= keysSprintFactor
	}
	if s.sneaking {
		speed *= keysSneakFactor
	}
	yaw := float64(b.yaw) * math.Pi / 180
	fx, fz := float32(-math.Sin(yaw)), float32(math.Cos(yaw))
	lx, lz := float32(math.Cos(yaw)), float32(math.Sin(yaw))
	slip := float32(keysBlockFriction)
	if s.slip != 0 {
		slip = s.slip
	}
	if s.sticky {
		slip = keysStickyFriction
	}
	a := speed * keysInputDamping * 0.216 / (slip * slip * slip)
	s.vx += (fx*z + lx*x) * a
	s.vz += (fz*z + lz*x) * a
	b.pos = b.pos.Add(mgl32.Vec3{s.vx, 0, s.vz})
	pk.Position = b.pos
	friction := slip * keysAirFriction
	s.vx, s.vz = s.vx*friction, s.vz*friction
	if s.sticky {
		s.vx, s.vz = s.vx*keysStepOnSlow, s.vz*keysStepOnSlow
	}
	pk.Delta = mgl32.Vec3{s.vx, 0, s.vz}
}

// Swimming in open water, the vanilla water physics (LivingEntity.travel) that mc-rs simulates in
// connection/player_motion.rs: the move vector, at most 1 long, × 0.98 × 0.02 along the yaw, 0.04 up with the jump key
// held, then a friction of 0.8 on every axis and 0.005 down; in deep lava a friction of 0.5 and 0.02 down. The bot
// never touches the pool's walls. Sprinting in water, the bot swims (vanilla Player.travel): before the move its
// vertical velocity goes 6 % of the way to the vertical of its look (8.5 % when it looks more than 0.2 down), and after
// it the horizontal friction is 0.9, with no sink. As on BDS, the bot swims only while the forward key is held.
const (
	keysSwimSpeed          = 0.02
	keysSwimFriction       = 0.8
	keysSwimSprintFriction = 0.9
	keysSwimJump           = 0.04
	keysSwimSink           = 0.005
	keysSwimLookApproach   = 0.06
	keysSwimDiveApproach   = 0.085
	keysSwimDiveLook       = -0.2
	keysLavaFriction       = 0.5
	keysLavaSink           = 0.02
)

// keysSwim moves the bot by one input of its own swim and reports the velocity after friction in Delta; called with
// mu held.
func (b *botSession) keysSwim(s *keysState, move mgl32.Vec2, pk *packet.PlayerAuthInput) {
	x, z := move[0], move[1]
	if l := float32(math.Hypot(float64(x), float64(z))); l > 1 {
		x, z = x/l, z/l
	}
	yaw := float64(b.yaw) * math.Pi / 180
	fx, fz := float32(-math.Sin(yaw)), float32(math.Cos(yaw))
	lx, lz := float32(math.Cos(yaw)), float32(math.Sin(yaw))
	a := float32(keysSwimSpeed * keysInputDamping)
	s.vx += (fx*z + lx*x) * a
	s.vz += (fz*z + lz*x) * a
	if s.jump && move != (mgl32.Vec2{}) {
		s.vy += keysSwimJump
	}
	swimming := s.sprint && !s.lava && move[1] > 0
	if swimming {
		lookY := float32(-math.Sin(float64(b.pitch) * math.Pi / 180))
		approach := float32(keysSwimLookApproach)
		if lookY < keysSwimDiveLook {
			approach = keysSwimDiveApproach
		}
		s.vy += (lookY - s.vy) * approach
	}
	b.pos = b.pos.Add(mgl32.Vec3{s.vx, s.vy, s.vz})
	if s.ground != 0 && b.pos.Y() < s.ground {
		b.pos[1], s.vy = s.ground, 0
	}
	pk.Position = b.pos
	friction, verticalFriction, sink := float32(keysSwimFriction), float32(keysSwimFriction), float32(keysSwimSink)
	switch {
	case s.lava:
		friction, verticalFriction, sink = keysLavaFriction, keysLavaFriction, keysLavaSink
	case swimming:
		friction, sink = keysSwimSprintFriction, 0
	}
	s.vx, s.vz = s.vx*friction, s.vz*friction
	s.vy = s.vy*verticalFriction - sink
	if s.floor {
		s.vy = 0
	}
	pk.Delta = mgl32.Vec3{s.vx, s.vy, s.vz}
}

// Climbing, the vanilla climb (LivingEntity.handleOnClimbable) with the speeds of BDS that mc-rs simulates in
// connection/player_motion.rs: the fall held to 0.2 per input, gravity, then 0.2 up while the move keys push the bot
// against the wall. The bot does not move horizontally: it starts the step against the wall.
const (
	keysClimbSpeed   = 0.2
	keysClimbMaxFall = 0.2
	keysGravity      = 0.08
	keysVerticalDrag = 0.98
)

// keysClimb moves the bot by one input of its own climb and reports the velocity in Delta; called with mu held.
func (b *botSession) keysClimb(s *keysState, move mgl32.Vec2, jumping bool, pk *packet.PlayerAuthInput) {
	if s.ground == 0 {
		s.ground = b.pos.Y()
	}
	s.vy = max(s.vy, -keysClimbMaxFall)
	if s.descend != 0 && s.held.keys {
		s.vy = -s.descend
	}
	y := b.pos.Y() + s.vy
	if y < s.ground {
		y, s.vy = s.ground, 0
	}
	b.pos = mgl32.Vec3{b.pos.X(), y, b.pos.Z()}
	pk.Position = b.pos
	s.vy = (s.vy - keysGravity) * keysVerticalDrag
	if move != (mgl32.Vec2{}) || jumping {
		s.vy = keysClimbSpeed
	}
	pk.Delta = mgl32.Vec3{0, s.vy, 0}
}

// In the air under an effect, the vanilla physics (LivingEntity.travelInAir) that mc-rs simulates in
// connection/player_motion.rs: the move, then, with levitation, a fifth of the way from the vertical velocity to 0.05
// per level, or else gravity, 0.01 under slow falling while not rising; then a drag of 0.98.
const (
	keysLevitationPerLevel = 0.05
	keysLevitationApproach = 0.2
	keysSlowFallGravity    = 0.01
)

// keysAir moves the bot by one input in the air and reports the velocity in Delta; called with mu held.
func (b *botSession) keysAir(s *keysState, pk *packet.PlayerAuthInput) {
	gravity := float32(keysGravity)
	if s.slowFall && s.vy <= 0 {
		gravity = keysSlowFallGravity
	}
	y := b.pos.Y() + s.vy
	if y < s.ground {
		y, s.vy = s.ground, 0
	}
	b.pos = mgl32.Vec3{b.pos.X(), y, b.pos.Z()}
	pk.Position = b.pos
	if s.levitate > 0 {
		s.vy += (keysLevitationPerLevel*float32(s.levitate) - s.vy) * keysLevitationApproach
	} else {
		s.vy -= gravity
	}
	s.vy *= keysVerticalDrag
	pk.Delta = mgl32.Vec3{0, s.vy, 0}
}
