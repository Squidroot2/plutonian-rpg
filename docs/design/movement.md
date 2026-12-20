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

## What each gait is for

Walk is for precision and recovery.
It is the gait for interiors, ledges, and careful positioning,
and stamina recovers while walking.
Run is for sustained travel.
It is faster than walking,
spends no stamina,
and can be held indefinitely
where burden and stance allow running at all.
A new character can therefore cross open ground efficiently
by running steadily,
without learning to empty and refill the stamina bar on a rhythm
just to make ordinary travel work.
Sprint is for a short burst:
escaping immediate danger,
closing distance,
or leaving the ground fast enough for a sprint jump.
It spends the shared stamina pool,
so a burst trades future jumps, dodges, and blocks
for speed now.

## Sustained travel and the sprint-walk cycle

A burst is not sustained travel.
Sprint speed alone says nothing about a long journey,
because the sprint ends when the pool empties
and ground covered while recovering counts too.
The travel comparison is therefore between
continuous running
and repeating a complete cycle:
sprint on the ground until the pool is empty,
then walk until stamina is full,
then sprint again from a fresh press.
The cycle beats continuous running over a whole journey
only if its total distance divided by its total time
is greater.
That comparison assumes level ground,
an unburdened character in a permitted sprint direction,
with no stance, burden penalty, bonus, or other action intervening.
Standing still recovers stamina faster than walking,
but it covers no ground,
so it is recovery between efforts,
not part of a travelling cycle.

The agreed goal is that running wins early.
At starting ranks, cycling sprint and walking recovery
should lose to steady running over a long journey,
even though each sprint is faster while it lasts.
The crossover is the first Endurance rank
where the repeating cycle covers more ground per unit time
than continuous running.
A tie at a rank is distinct from a win:
equality is not yet the crossover,
and only a strictly faster cycle counts.
The crossover should come only after a meaningful investment,
around the middle of progression,
not at starting ranks.
Later than the crossover,
a player who invested in Endurance can travel a long distance faster
by cycling full sprints and full walking recoveries,
while a player who did not
still travels comfortably by running.
Running remains the simple sustainable gait at every stage:
it asks for no stamina management,
and leaves the pool untouched for fighting.
Exact crossover targets, coefficients, and scenario tables
are not design decisions in this document;
they live with the speed-tuning work in #187
and the simulator comparison that follows it in #721.

## Endurance and Agility divide the effort

Endurance funds the burst.
A larger stamina pool lets sprinting last longer
and also pays for jumping, dodging, and blocking
from the same shared pool.
Agility makes individual jumps and dodges cheaper,
and remains the primary route to affordable evasion.
The two investments therefore answer different questions:
Endurance asks how much effort the pool can fund in total,
while Agility asks what each jump and dodge costs.
See [attributes.md](attributes.md)
for how the pool, its recovery,
and the jump and dodge costs are derived.

Shifting some of Endurance's progression
from pool growth into cheaper sprinting
is an experiment to explore,
not current behaviour.
Its aim would be to lengthen sprints
and bring the crossover earlier,
without giving the same ranks
as much shared pool for combat actions.
Endurance would become a more travelling-focused attribute
and less a general stamina reserve.
Free sprinting at maximum Endurance is the sharpest form of that experiment,
a counterpart to maximum Agility making jumps and dodges free.
It would collapse the burst-versus-sustained distinction at the cap:
sustained travel would simply be sprinting,
walking would no longer be needed to recover travel stamina,
and pursuit over a long distance would be decided at sprint speed
rather than by managing bursts and recovery.
Whether that capstone rewards mastery
or trivialises pursuit and disengagement
is an open question
for the simulator comparison in #721
and the live playtests in #722,
not a settled rule.
Any such sprinting must still respect
grounding, burden, stance, and sprint-direction restrictions,
and walking would keep its precision and interior roles
even if it lost its recovery role.

## What is current, what is agreed, and what is open

Currently:

- Walk is the default gait whenever the player moves,
  run engages through its toggle,
  and sprint engages through its input on the ground.
- Sprint drain is flat while grounded
  and is not discounted by Endurance rank.
- Endurance grows the stamina pool,
  and recovery scales with that pool.
- Agility discounts jump and dodge costs,
  reaching zero only at the maximum rank.
- Aiming, blocking, casting, and drinking
  each suppress sprint and run
  in their own way.

Agreed goals:

- Steady running wins sustained travel
  at starting ranks.
- Repeated full sprints with full walking recoveries win
  only after meaningful Endurance investment
  around the middle of progression.
- Sprinting buys a burst
  for escape, closing distance, and sprint jumps.
- Agility is the primary route
  to cheaper jumps and dodges.

Open experiments, awaiting evidence:

- The cost curve:
  how much Endurance progression, if any,
  should move from pool growth into cheaper sprinting,
  and in what shape.
- The maximum-rank benefit:
  whether maximum Endurance should grant free sprinting
  as a counterpart to maximum Agility.
- The default gait:
  whether walk remains the default,
  or run becomes the default
  and walking becomes the deliberate precision gait.
- The shipped gait speeds, sprint drain, and recovery values,
  and the crossover they produce,
  to be measured in #721,
  playtested in #722,
  and chosen in the tuning work of #187.

## Pursuit, stances, and sprint jumps

A burst changes a gap immediately;
sustained average speed decides a long pursuit.
A pursuer who sprints and then walks to recover
travels at the cycle average, not at sprint speed,
so before the crossover a steady runner gains over a long distance
even while falling behind during each burst.
After the crossover, the traveller who invested in Endurance
is the one who can sustain the faster long-distance pace.
Sprinting to close distance also spends the pool
that arrival may need for a dodge, a jump, or a block,
so a burst is a commitment and not free speed.

Aiming and blocking replace run and sprint
with their own slower dedicated speeds,
and casting and drinking hold the player to walking.
Confirmed movement perks scale every gait,
walk, run, sprint, and the stance speeds alike,
evaluated at each movement tick.
An aiming-conditional drawback therefore slows only aim movement,
while unconditional movement perks apply in and out of aim.
Using any of those stances means giving up gait speed,
and regaining run or sprint means leaving the stance
and giving up its accuracy or protection.
Blocking additionally pauses stamina recovery,
so retreating behind a shield does not refill the pool;
see `shields.md` for the blocking cost model.
Taking a stance after takeoff preserves carried momentum
but cannot raise it,
so none of them turn a jump into a sprint jump.

A sprint jump is a burst committed before takeoff:
only a grounded sprint leaves the ground at sprint speed,
and only that carried speed crosses the gap.
Becoming exhausted,
or being held to a non-sprint gait by stance or burden,
before the takeoff therefore loses the sprint jump
however the sprint input is held in the air.
Cheaper sprinting at high Endurance would make such takeoffs
more readily available,
but could not bypass those takeoff rules.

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
