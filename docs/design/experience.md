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
  A large award can cross multiple
thresholds and grants [attribute points](attributes.md) for each
level reached.
  The Character tab shows the current level, XP toward the
next level, its threshold, and the unspent point balance.
  A brief gameplay notice shows the combined XP earned in the same update.
  Level gains get a separate celebration so they are easy to notice during play:
  an animated banner near the top center shows the new level and points earned,
  a chime plays,
  and a gold burst rises around the player.
  An award that crosses several thresholds celebrates once with the final level and combined points.

## ECS and checkpoint lifecycle

- The player root owns `Experience` for XP toward the next level and
  `CharacterProgress` for level and unspent attribute points.
  The XP system
  advances both together.
  Character spending and capability synchronization
  run before attack detection.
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
- The quest journal queues XP for fresh completions.
  The XP system drains
  the queue after interactions and combat reactions have recorded their
  quest actions.
  Saved quest outcomes do not queue rewards on load.
- The cot snapshots XP after combat and level changes resolve.
  The snapshot stores XP toward the next level and contribution credit for living actors,
  keyed by encounter ID and Nemi's saved identity.
- Combat death restores XP and contribution credit along with the rest of
  the cot checkpoint.
  A player defeated before their first save starts from
  level 1 and zero XP in a fresh run.
  Fall recovery preserves live progress.

## Acceptance checks

- A zero-damage hit earns no credit.
  A hit followed by another source's lethal blow earns one reward, including when both hits resolve in the same
  update. Repeated hits on a dead actor yield zero XP.
- Exact thresholds, surplus XP, and multiple level gains grant the expected attribute points.
  The Character tab reflects XP changes between levels too.
- The celebration plays only for newly earned levels.
  Restoring a checkpoint at a higher level does not replay it.
- Checkpoint restoration preserves partial level progress and credit for living actors. 
- Legacy saves load with their original progression and no XP credit, 
  and saved corpses produce no XP or notice on load.
