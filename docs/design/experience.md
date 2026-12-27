# Experience and Leveling

## XP sources and contribution

Players start at level 1 with zero XP.
Killable actors award XP on death whenever the player contributed any actual damage during that actor's life,
even if another source lands the final blow.
Zero-damage hits earn no credit, repeated hits on a corpse earn nothing,
and indestructible training targets such as the practice dummy award no XP.
Kill XP falls off as the player outlevels an enemy (see [respawning.md](respawning.md)).
Completing quests and discovering locations award full XP without level falloff
(see [quests.md](quests.md) and [locations.md](locations.md)).

Per-enemy kill XP lives in `data/enemies/catalog.enemy.ron`,
quest XP lives in the quest modules under `data/quests/`,
and location discovery XP lives in `data/locations/catalog.location.ron`.

## Level pacing and rewards

The XP required for each level grows linearly;
the curve and point-award constants live in `crates/plutonian-game/src/player/progression.rs`.
Pacing is tuned so the trail and Old Relay encounters carry a new character through the first few levels,
both beacon routes pay equally so neither becomes the mandatory XP route,
questing alone can reach early levels,
and optional areas like Hushcap Caverns and the Worm Nest serve as supplements rather than prerequisites.

Surplus XP carries cleanly into the next level,
and a large award crossing multiple thresholds grants every crossed level's rewards.
Each new level grants [attribute points](attributes.md),
and each new even level grants a [skill point](skill-trees.md).
Points gained during play are banked immediately and spent at the next bed rest.

## Feedback

XP gains appear in a brief gameplay notice combining awards from the same update.
Level gains receive a distinct celebration — a banner showing the new level and points earned,
a chime, and a gold burst around the player — firing once per update even across multiple thresholds.
For levels earned during play, the banner directs the player to rest at a bed to spend their banked points
(or notes the attribute cap when no points can be spent).

## Levels earned by resting

Resting at a bed can itself complete a quest and award XP.
Before opening the sleep allocation screen, the game projects any rest-triggered quest completion
and resulting XP onto a temporary copy of the player's progression
so points earned by resting can be allocated that very night alongside previously banked points.

Projection mutates no live state and triggers no celebration while drafting.
Only a successful sleep commits the projected quest completion, XP, level, and allocation together
(live only for plain **Sleep**, or persisted in the checkpoint for **Sleep and Save**; see [saves.md](saves.md)).
Canceling, a refused bed, or a failed save write discards the projection completely.
A level earned by resting celebrates once upon waking without directing the player back to a bed,
and restoring a checkpoint never replays past XP awards or level celebrations.
