# Movement

The player is a person moving along the ground,
and the ground is where control lives.
Ground movement is the authoritative gait,
chosen from input, stance, and carried weight.
Air travel is ballistic:
it carries the horizontal velocity the player left the ground with
and may only steer it.
A jump arc is therefore predictable from its takeoff,
which is what makes sprint jumps, ledge walks, and falls feel fair.

## Ground is authoritative

On the ground the player chooses a gait every fixed tick
from the held direction, the run toggle, and the active stance.
The gait resolves to walk, run, or sprint,
subject to the stance and burden rules below.
The exact speeds live as named constants in `src/player/movement.rs`,
alongside the blocking speed in `src/blocking.rs`
and the aiming speed in `src/ranged/ranged.rs`.
Landing returns control to this gait at once:
sprint when the sprint input is held and stamina allows,
run when the run toggle is on,
otherwise walk.

## Gaits and what selects them

Walk is the default gait
whenever the player moves.
Run engages through the run toggle
while moving and unslowed.
Sprint engages through the sprint input
while moving in an allowed direction
and unslowed.
Drawn weapons restrict the sprint direction;
drawn fists (both hands empty, drawn with the Holster binding) restrict it the same way,
with combat facing locked to the camera and the drawn-fist gait selected;
holstered movement sprints in any direction.
Aiming, blocking, casting, and drinking each suppress sprint and the run toggle
in their own way.
Exceeding carrying capacity suppresses run and sprint together,
along with jumping and dodging,
leaving walk only up to the higher limit,
and exceeding that limit stops movement entirely.
The selection logic lives in `src/player/movement.rs`,
and the derived carry limits live in `src/attributes.rs`.

## Sprint is ground effort

Sprint is pushing off the ground,
not a mid-air boost.
It spends stamina only while grounded,
and only a grounded tick can select it.
Holding the sprint input in the air never selects sprint,
never changes horizontal velocity by itself,
and never spends stamina.
The airborne pace therefore reports the walk or run gait
the player will resume on landing,
never sprint.
An established ground sprint carries its speed through the whole jump;
a sprint held through a jump resumes on landing without a fresh press,
while an exhausted sprint still waits for a fresh press.

## Air carries momentum and steers smoothly

Takeoff carries momentum:
jumping, walking off a ledge, or falling
keeps the horizontal velocity from the moment the ground was left.
Directional input steers that carried velocity,
and may accelerate a slow or stationary jump up to the current
non-sprint ground speed,
but no input, including the sprint input,
may raise airborne speed above the greater of the takeoff speed
and the current non-sprint gait speed.
Sprint speed is therefore reachable in the air
only by leaving the ground already moving at it.
Releasing all input does not brake the player;
speed is lost only to steering into a slower cap, collision, or landing.
The launch tick counts as a ground tick,
so a jump begun on the same fixed tick as a valid sprint press
leaves the ground at sprint speed.
Direction changes apply as an acceleration through a named constant
in `src/player/movement.rs`,
so the trajectory bends over several fixed ticks
instead of snapping to the input direction.
The constant is a starting point to tune by feel in a later pass.

## Stances and burden surround the rule

Aiming, blocking, casting, drinking, and over-capacity load keep their ground-speed limits.
They do not erase airborne momentum:
aiming or raising a shield after takeoff keeps the carried speed,
and steering stays limited by the airborne cap.
A blocked action suppresses steering
but does not zero the carried velocity.
See `attributes.md` for stamina and carry weight,
`shields.md` for blocking,
`ranged-weapons.md` for aiming,
`powers.md` for casting,
and `consumables.md` for drinking.

## Around the rule

Jumping and dodging each cost stamina through the derived movement costs
in `src/attributes.rs`,
charged once per successful action.
The dodge hop keeps its own fixed speed, heading, and gravity
and ignores the airborne steering rules.
Stamina recovers only while grounded, acting, not blocking,
and at the walk gait,
so flight neither drains nor recovers it.
Animation already plays a jump pose for every airborne frame,
so the airborne pace never selects a locomotion clip.
