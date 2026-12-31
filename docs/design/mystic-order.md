# The Order of The Creator

Alongside the main quest at [Clara Abbey](monastery.md),
Focus-oriented characters can join **The Order of The Creator** (**The Order**)
through an optional side questline built around small, hands-on lessons that teach new [Powers](powers.md).
Grounded in The Order's natural religion (see [Lore](Lore.md)),
training pairs mental discipline and [Focus](attributes.md) with restraint,
contrasting the Clan's pursuit of raw power without wisdom (see [The Clan](clan.md)).

## Ranks and Focus bands

The Order organizes its study across the full 1–100 permanent Focus scale ([attributes.md](attributes.md)):

- **Novice** (Focus 1–40):
  the entry rank and the complete scope of Clara Abbey's order questline,
  structured as a drawn-out ladder of small lesson quests teaching Novice-tier Powers across both Elders.
- **Fellow** (Focus 41–70):
  deferred for a later expansion of The Order's questline and mid-band Powers.
- **Elder** (Focus 71–100):
  deferred for late-game mastery quests and capstone Powers.
- **Master:**
  the head of a monastery house, such as Clara Abbey's Master.

The player's confirmed standing in The Order displays on the **Character** tab
and persists across [bed checkpoints](saves.md),
carrying a relative save-version bump (one above the current version) when implemented.
Joining as a Novice is strictly optional and never gates Clara Abbey's main quest;
non-Focus travelers can still explore the abbey, read public treatises,
rest at the travelers' guest bed, and complete the missing Fellow arc.
Characters with the past-tense `Mystic` [background](backgrounds.md)
receive quiet flavor acknowledgment in dialogue without skipping Novice lessons,
while their higher starting Focus lets them study early manuals right away.

## The two Elders and two disciplines

Clara Abbey's two Elders ([monastery.md](monastery.md)) teach complementary disciplines of Uumma,
running parallel Novice tracks that players can pursue in either order or side by side:

### The Inward Elder (self-targeting Powers)

Building on foundational `Heal`,
the Inward Elder teaches Powers that turn Uumma inward to shield, replenish, and sustain the caster:

- **Crystalline Ward** *(early Novice)*:
  wraps the caster in a brief defensive shell granting flat defense via [status-effects.md](status-effects.md),
  helping staff hybrids and casters absorb heavy bursts.
- **Second Wind** *(mid Novice)*:
  converts Uumma into immediate stamina restoration,
  feeding dodges, blocks, and sprints during active combat.
- **Mending** *(upper Novice)*:
  applies a sustained heal-over-time status via [status-effects.md](status-effects.md)
  so a caster can stay mobile through longer fights instead of pausing to cast `Heal`.

### The Outward Elder (outward-targeting Powers)

Building on foundational `Crystal Bolt`,
the Outward Elder teaches Powers that project Uumma outward into the world:

- **Frost Pulse** *(early Novice)*:
  releases a short-range outward shockwave around the caster
  that damages and briefly slows everyone nearby, friend or foe, using the shared movement-slow status,
  answering encirclement by roaches, worms, or Clan Hunters.
- **Rime Bolt** *(mid Novice)*:
  launches a crystalline projectile that trades raw damage for applying a movement-slow status on hit,
  supporting deliberate spacing and kiting.
- **Crystal Lance** *(upper Novice)*:
  fires a faster, heavier-hitting specialist projectile at the top of the Novice Focus band,
  rewarding sustained Focus investment (and available to higher-tier Clan casters under [The Clan](clan.md)).

Exact `min_focus` thresholds, Uumma costs, cast times, durations, and magnitudes live in
`data/powers/catalog.power.ron` and `data/statuses/catalog.status.ron`.

## The manual-gated lesson loop

Each Novice lesson is a compact, self-contained side quest modeled on the outpost's craft and watch lessons:

1. **Accept and receive the manual:**
   starting a lesson from either Elder places that Power's consumable manual in the player's backpack.
   If the backpack is full, the Elder refuses cleanly without starting the quest or dropping the manual.
2. **Study the manual (permanent Focus gate):**
   reading a Power manual requires meeting the Power's permanent minimum Focus
   (confirmed ranks only, never temporary meal or status bonuses).
   A player can accept a lesson and carry the manual before reaching that threshold:
   reading refuses without consuming the manual and states the Focus required,
   leaving the quest active while the player ventures out, levels up, allocates Focus at a bed,
   and returns to study the manual once ready.
3. **Practice the Power:**
   reading the manual consumes it, adds the Power to `KnownPowers`,
   and advances the lesson to a small practical demonstration —
   such as triggering an inward Power during a brief abbey or ridge exercise,
   or testing an outward Power against targets or shelf creatures nearby.
4. **Report back:**
   reporting to the teaching Elder completes the lesson, awards quest XP,
   and unlocks the next lesson along that Elder's Novice track.

Consistent with [quests.md](quests.md),
if a player already knows a lesson's Power before taking the quest,
the lesson recognizes it without wasting a duplicate manual and advances straight to the practice objective.

## Perks, statuses, and consequential NPCs

- **Shared casting and Orbit synergy:**
  every new Power uses the shared `CastCycle`, `Uumma` cost quotes, `Agility` cast-time scaling,
  and confirmed [Orbit](skill-trees.md) Power perks without special-case rules.
  Self-buffs, heal-over-time effects, and enemy movement slows register in [status-effects.md](status-effects.md)
  and share its transient lifecycle (clearing on death, Area transfer, and sleep).
- **Consequential Elders:**
  both Elders are ordinary consequential NPCs ([quests.md](quests.md)), not critical to the main thread.
  If an Elder dies, that Elder's active lessons fail and unstarted lessons are withheld
  without breaking Clara Abbey's main quest or affecting the other Elder's track.
  Any manual already in the player's backpack remains readable once the player meets its Focus requirement.

## Pointers

- Core Power mechanics, Focus derivations, and manual study rules live in [powers.md](powers.md),
  `crates/plutonian-game/src/powers.rs`, and `crates/plutonian-content/src/powers.rs`.
- Clara Abbey's layout, roster, and main quest live in [Clara Abbey](monastery.md) and [Story](Story.md).
- Shared status lifecycles and Orbit perk rules live in [status-effects.md](status-effects.md) and [skill-trees.md](skill-trees.md).
- Dialogue conditions, quest actions, and save state live in `crates/plutonian-content/src/dialogue_rules.rs`,
  `crates/plutonian-game/src/dialogue/rules.rs`,
  `crates/plutonian-game/src/quest.rs`, `crates/plutonian-content/src/quests.rs`, `crates/plutonian-content/src/quest_events.rs`,
  and `crates/plutonian-game/src/save/`.
- Authored catalogs live in `data/powers/catalog.power.ron`, `data/statuses/catalog.status.ron`,
  `data/items/catalog.item.ron`, `data/quests/catalog.quest.ron`, and `data/dialogue/catalog.dialogue.ron`.
