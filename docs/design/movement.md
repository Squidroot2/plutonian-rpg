# Movement

The player is a person moving along the ground,
and the ground is where control lives.
Ground movement is the authoritative gait,
chosen from input, stance, and carried weight.
Air travel is ballistic:
it carries the horizontal velocity from takeoff
and may only steer it.
A jump arc is therefore predictable from its launch,
making sprint jumps, ledge walks, and falls feel fair.

## Gaits and roles

Walk is the default gait for precision, interiors, ledges, and recovery;
stamina recovers while walking.
Run is for sustained travel:
it is faster than walking, spends no stamina,
and can be held indefinitely wherever stance and burden allow.
A new character can cross open ground comfortably by running
without managing stamina bursts just to travel.
Sprint is for short bursts —
escaping danger, closing distance, or launching a sprint jump —
and spends the shared stamina pool,
trading future jumps, dodges, and blocks for immediate speed.

Drawn weapons and drawn fists restrict sprint direction and lock combat facing to the camera,
while holstered movement sprints in any direction.
Landing returns control to the active ground gait immediately.

## Sustained travel and Endurance

Over a long journey on level ground,
continuous running is compared against repeating full sprints
followed by walking until stamina refills.
The tuning goal is that running wins early:
at starting ranks, cycling sprint and recovery loses to steady running.
Only after meaningful Endurance investment around the middle of progression
should the sprint-walk cycle overtake continuous running.
Steady running remains a comfortable, zero-management gait at every stage
and leaves the stamina pool untouched for combat.

Endurance and Agility divide movement effort cleanly.
Endurance grows the shared stamina pool,
funding longer sprints alongside jumps, dodges, and blocks.
Agility lowers the cost of individual jumps and dodges,
remaining the primary route to affordable evasion.
See [attributes.md](attributes.md) for how the pool and movement costs are derived.

## Stances, burden, and airborne rules

Aiming and blocking replace run and sprint with slower dedicated speeds,
and blocking also pauses stamina recovery
so retreating behind a shield does not refill the pool.
Casting and drinking hold the player to walking.
Exceeding carrying capacity suppresses run, sprint, jumping, and dodging,
leaving walking up to the upper limit, beyond which movement stops.
Movement perks scale walk, run, sprint, and stance speeds alike,
while stance-conditional drawbacks affect only that stance.

Sprint is grounded effort, never a mid-air boost.
Only a grounded sprint leaves the ground at sprint speed,
and holding sprint in the air neither raises speed nor spends stamina.
Directional input in the air steers carried momentum smoothly
and can accelerate a slow jump up to non-sprint ground speed,
but never above the greater of takeoff speed and non-sprint speed.
Taking a stance after takeoff preserves carried momentum
without raising it.
The dodge hop keeps its own fixed heading and arc,
ignoring airborne steering rules.
Stamina neither drains nor recovers while airborne.

## Implementation

Gait selection, airborne steering, and speed constants live in
[`crates/plutonian-game/src/player/movement.rs`](../../crates/plutonian-game/src/player/movement.rs).
Stamina, carry limits, and jump/dodge costs live in
[`crates/plutonian-game/src/attributes.rs`](../../crates/plutonian-game/src/attributes.rs).
See [shields.md](shields.md), [ranged-weapons.md](ranged-weapons.md),
[powers.md](powers.md), and [consumables.md](consumables.md)
for stance-specific movement limits.
