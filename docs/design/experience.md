# Experience and Leveling

Players start at level 1 with zero XP.
  Killable NPCs award XP when they die after the player has damaged them.
  The player can contribute any amount of
actual damage and another source can finish the kill.
  The practice dummy is an indestructible training target.
  Completing a quest awards the XP defined
in the [quest catalog](quests.md).

Kill XP is defined per enemy in
  the enemy definitions,
  and quest XP per quest in the
  [quest catalog](quests.md);
  neither lives in this document.
  Kill XP also falls off as the player
  outlevels an enemy — see
  [Enemy Respawning](respawning.md).

## Level pacing

The cost of the next level grows
  linearly with level.
  The curve and its constants live in
  `src/player/progression.rs`.
  The pacing goals: the trail and Old
  Relay encounters carry a new character
  through the first few levels,
  the two beacon routes pay the same
  so neither is the XP route,
  questing alone can reach the early
  levels too,
  and the optional caverns and the worm
  nest are a supplement,
  not a requirement.

Carry surplus XP into the next level.
Grant [attribute points](attributes.md) for each new level
and one [skill point](skill-trees.md) for each new even level.
Count every threshold crossed by a large award.
  The Character tab shows the current level, XP toward the
next level, its threshold, and the two unspent balances.
  A brief gameplay notice shows the combined XP earned in the same update.
  Level gains get a separate celebration so they are easy to notice during play:
  an animated banner near the top center shows the new level and points earned,
  a chime plays,
  and a gold burst rises around the player.
  An award that crosses several thresholds celebrates once with the final level
  and separate totals for the two kinds of points earned.

XP, the level gain, and its points are granted immediately and together
during play (`Experience::gain` advancing `CharacterProgress`),
but the points are only banked there:
they become spendable at the next successful sleep
(see [attributes](attributes.md)).
The banner therefore reports the points newly earned by that award —
distinct from the banked balances the Character tab shows —
and directs the player to rest at a bed to spend them,
unless every attribute is already at maximum rank
and no skill points remain banked,
where it instead explains the attribute cap.
A level earned by resting still celebrates and reports its new points,
but directs the player nowhere:
that night already offered the spending,
and any remainder simply stays banked.
The Character tab repeats that direction while points are banked,
and neither message is supplementary tutorial help
that a tips preference can switch off.

## Levels earned by resting

Resting can itself complete a quest.
Today the resting completion is *Rest Before the Relay*;
the rule is stated for any quest a successful rest completes.
Before the allocation screen, the sleep flow projects that completion:
it records the rest on a journal clone and applies the pending
completion XP to copies of the player's XP and progression,
yielding the projected level, surplus XP, and unspent balances
for the morning.
The projection adds each award to its own banked balance,
so a level earned by resting can be allocated that same night,
several banked levels share one screen,
and a large rest award crossing several thresholds grants
attribute points for every new level and skill points for every new even level.
At the level cap the rest grants no new points,
while points banked earlier remain allocatable.

Projection awards nothing:
live journal, XP, level, and points are unchanged,
and no celebration fires while the player previews or drafts.
Only a successful sleep commits the projected completion, XP, and level —
exactly once, together with the allocation outcome
(confirm, spend later, or the no-points direct path).
Cancel, a refused bed, and a failed **Sleep and Save** write discard
the projection entirely:
the quest stays available, no XP or points are awarded,
and a retry at the bed reprojects from the unchanged live state
and can commit once on success.
For **Sleep and Save** the checkpoint carries the same projected XP,
level, and remaining banked points the live commit applies,
so death rollback restores the rest's rewards and any allocation
it funded together, exactly once;
restoring that checkpoint awards no XP and replays no celebration.
Plain **Sleep** commits the same rewards live only,
leaving the checkpoint — and its earlier XP, level, and points — untouched.
The commit also shows the usual `+N XP` award notice for the rest XP on waking;
no second award follows from the queue.

A level earned by a rest celebrates at most once, after waking,
reporting the points newly earned that night rather than the total banked.
It must not direct the player to rest again for points
already spent in that night's allocation
or already available during it;
any remainder simply stays banked for a later bed.
Levels earned during play keep their immediate banner,
which does direct the player to a bed.

## ECS and checkpoint lifecycle

- The player root owns `Experience` for XP toward the next level and
  `CharacterProgress` for level, both stored unspent pools,
  and the recorded granted skill-point total.
  The skill balance is the stored pool,
  granted once per newly reached even level alongside the attribute points.
  The XP system
  advances both together during play.
  The Character tab is read-only and submits no spending;
  capability synchronization for an allocation runs from the ranks
  committed by a successful sleep, before resumed attack detection.
- Each killable NPC defines a positive `ExperienceReward` alongside its
  health.
  The component holds the reward and records whether the player
  contributed damage during that actor's life.
  New enemy definitions supply
  their reward when spawning and use the shared damage and death systems.
- Shared combat emits `ActorDefeated` when it marks a new death.
  During
  `GameState::Playing`, the XP system records damage from player
  `ConfirmedHit` messages, then processes defeat messages.
  This ordering
  includes hits that landed earlier in the lethal update.
  The system consumes
  the actor's credit when it awards XP.
  Restoring a corpse only restores its
  death marker, so loading and looting produce no second reward.
- The quest journal queues XP for fresh completions made during play.
  The XP system drains
  the queue after interactions and combat reactions have recorded their
  quest actions.
  Saved quest outcomes do not queue rewards on load.
  A rest completion is the exception in timing, not in count:
  it is projected on a journal clone for the allocation screen and checkpoint,
  and its XP is committed live exactly once only when the chosen sleep succeeds —
  never during preview, never again from the queue or a restored checkpoint.
- The cot snapshots XP after combat and level changes resolve.
  For a bed save it instead snapshots the night's projected XP and level
  with the allocation's confirmed ranks and remaining banked points
  (see [saves](saves.md)).
  The snapshot stores XP toward the next level and contribution credit for living actors,
  keyed by encounter ID and Nemi's saved identity.
- Combat death restores XP, level, banked points, contribution credit,
  and confirmed ranks along with the rest of
  the cot checkpoint.
  A player defeated before their first save starts from
  level 1 and zero XP in a fresh run.
  Fall recovery preserves live progress,
  including a plain-**Sleep** allocation not yet captured by a checkpoint.

## Acceptance checks

- A zero-damage hit earns no credit.
  A hit followed by another source's lethal blow earns one reward, including when both hits resolve in the same
  update. Repeated hits on a dead actor yield zero XP.
- Exact thresholds, surplus XP, and multiple level gains grant the expected attribute and skill points
  into the bank during play.
  The Character tab reflects XP changes between levels too,
  shows both banked balances, and spends nothing.
- The celebration plays only for newly earned levels,
  once for a combined award,
  and its banner directs the player to a bed
  when points newly earned in play are awaiting a bed.
  Restoring a checkpoint at a higher level does not replay it.
- A first level earned in play banks its points for the next bed;
  points earned by resting join their respective balances that same night;
  several banked levels present both budgets on one screen.
  Partial spending banks the remainder,
  and spending nothing banks everything.
- Cancel, a refused bed, and a failed save award no rest XP or points
  and leave the rest quest available;
  a retry that succeeds awards them exactly once,
  whether the new checkpoint is later loaded or rolled back to.
- Checkpoint restoration preserves partial level progress and credit for living actors. 
- Saved corpses produce no XP or notice on load,
  and older save versions are rejected rather than migrated.
