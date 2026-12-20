# Backgrounds

## Character creation

After the player enters their name,
the game asks **“What was your profession?”**
Each illustrated card shows a moment from that life
and carries only the profession name.
This gives the player a sense of who they were
without suggesting that a single attribute defines their future.
The picker lays out the cards in catalog order
and pairs each scene with its background ID.
Moving the highlight updates the story, starting gear and Powers below the grid,
so the player can compare choices without moving the cards.
As the pointer crosses a gap, the preview switches to the nearer card
so the highlight follows the pointer between cards.
Clicking the gap never confirms a choice.

![The eight professions with Soldier highlighted](../images/profession.png)

The name itself is confirmed with Enter,
hard-coded on that one screen:
it is text entry, so Menu Action's default E has to type,
no keybind is consumed there,
and a stored config without the Enter secondary must still proceed.
See the Loading section of the configuration design.
The player picks one background.
The choice is made once, at
creation, and never changes.
The question is past tense
because a background is who the
character *was*, not what they
do now — it is why these are
backgrounds and not classes:
a background does nothing but
decide the character's starting
stats and gear, and has no
ongoing effects.

Backgrounds are data:
`data/backgrounds/catalog.background.ron`
carries each background's id,
name, description, theme, seven
starting ranks, starting gear,
starting Powers, starting recipes,
scrip tier, and
extra starting inventory, in the
same catalog style as items, NPCs,
and quests.

## The baseline is 10

New characters baseline at rank
**10** in every attribute.
The baseline exists to be moved
away from: backgrounds push some
attributes well above it and
others below it.

The derivations anchor at the
baseline: at the baseline rank
the multipliers sit at their
unmodified value and the pools
at their neutral size.
The shapes of those derivations
are described in
`attributes.md`; their formulas
live in `src/attributes.rs`.

## What a background grants

A background grants exactly the
character's starting state:

- **Starting ranks**, stated
  absolutely in the data — not
  modifiers on a template.
- **Starting gear**: the listed
  weapons and armor, in the
  character's possession at
  spawn.
- **Starting Powers**, where
  listed: the character knows
  them without reading a manual.
  Learning by manual remains the
  normal route; a background is
  the other one.
- **Starting recipes**, where
  listed: the character knows
  them from creation, by the same
  pattern.
  Learning a recipe elsewhere
  remains the normal route; a
  background is the other one.
- **Starting scrip** by tier —
  None, Low, Medium, or High.
  The amounts are catalog data,
  set as tuning.
- **Extra inventory**, where
  listed: ammunition tiers are
  methane pouches (Low or High,
  counts in the data), and the
  Miner starts with methane ice.

Backgrounds are not required to
be perfectly balanced against
each other.
They are starting points that
levels wash out; distinct shapes
matter more than audited
equality, and a beginner-friendly
choice is a good thing to have.

## The roster

The roster's exact ranks, gear,
scrip amounts, and flavour
descriptions are catalog data
in `data/backgrounds/catalog.background.ron`.
What follows is each
background's shape.

### Soldier — Strength (beginner friendly)

The Strength archetype, and the
beginner-friendly choice.
High Strength, with the
Vitality and Endurance to last
a long time in a fight; the
mental and social attributes
are its weakness.
Starts with a longsword and
heavy shield, and basic heavy
helmet and armor.
Starts with a little scrip.

### Rogue — Agility

The Agility archetype: the
highest Agility of any
background, with useful
Marksmanship, but frail and
not strong.
Starts with a shortsword and a
pistol in the off hand, in
common clothes (light armor).
Starts with a moderate amount
of scrip and a few methane
pouches, and knows how to
make methane pouches.

### Explorer — Endurance

The Endurance archetype: high
Endurance and Vitality and
quick on its feet, unremarkable
at dealing damage and poor
socially.
Starts with a spear, an
explorer's hat, and common
clothes (light armor).
Starts with a little scrip.

### Trapper — Marksmanship

The Marksmanship archetype:
the best shot of any
background, and a strong
trader — it always came back
with surplus to sell — but
slow and physically frail.
Starts with a musket and
common clothes (light armor).
Starts with a moderate amount
of scrip and plenty of methane
pouches, and knows how to
make methane pouches.

### Mystic — Focus

The Focus archetype: Focus far
beyond any other background,
with quickness to match, but
physically frail and a poor
shot.
Starts with a staff and robes
(very light armor), and already
knows the Crystal Bolt and
Heal Powers.
Starts with no scrip.

### Miner — Vitality

The Vitality archetype: the
toughest background, with the
Endurance and Strength the
mines demanded, and barely any
Marksmanship or Focus.
Starts with a pickaxe and
light shield, a miner's helmet,
and mining gear (medium armor).
Starts with a little scrip and
a piece of methane ice.

### Trader — Charm

The Charm archetype: the
strongest Charm of any
background, quick and
enduring, but very weak and a
poor shot — protection was
something it paid for.
Starts with a dagger and fine
clothes (very light armor).
Starts with a lot of scrip.

### Guard — Jack of all trades

Every attribute at the
baseline: nothing strong,
nothing weak.
Starts with a halberd, a
guard's helmet, and guard's
armor (medium armor), and
already knows the Heal Power.
Starts with a moderate amount
of scrip.

## New items the roster needs

The roster names its gear
conceptually; final names and
statistics are content work.
New to the game: the **dagger**,
the **staff** (the first staff;
the wider staff family is #47),
the **longsword**, the
**halberd** (a polearm in the
spear's animation family), the
**heavy shield**, the **light
shield**, the **pickaxe**, and armor
pieces across the roster's
weight classes — heavy, medium,
light, and very light — each a
gear definition with defense,
weight, and a worn model in the
existing gear style.

## Saves

The chosen background's id is
saved and shown on the Character
tab.
Its effects ride the state that
already saves — ranks, gear,
known Powers, known recipes,
scrip.
Expect one save version bump
across the implementation, taken
by the first issue that adds a
saved field.
