# Backgrounds

## Character creation

After the player enters their name,
on the same black screen, the game
asks: **"What was your profession?"**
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
starting Powers, scrip tier, and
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
baseline — at rank 10 the
multipliers are 100%, the pools
are 100, and carrying capacity
is 60 kg:

- Damage, Power, and price
  multipliers: `(90 + rank)%`.
- Maximum health, stamina, and
  Uumma: `60 + 4 × rank`.
- Recovery rates are percentages
  of the maximum (10% health,
  25% stamina, 5% Uumma).
- Carrying capacity: `50 + rank` kg.
- Weapon playback speed:
  `1 + (rank − 10) × 0.01`.
- The Agility cost curve is
  anchored so rank 10 yields
  the base jump and dodge costs
  and rank 100 yields zero.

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

### Soldier — Strength (beginner friendly)

"You fought on the frontlines
during the war.
Most of your unit didn't make
it home.
You did."

Vitality 17, Endurance 15,
Agility 10, Strength 17,
Marksmanship 4, Focus 4, Charm 3.
Longsword and heavy shield;
basic heavy helmet and armor.
Scrip: Low.

### Rogue — Agility

"You lived on the outskirts of
proper society.
You've done things you aren't
proud to admit, but you had to
look out for yourself."

Vitality 9, Endurance 9,
Agility 18, Strength 8,
Marksmanship 12, Focus 7,
Charm 7.
Shortsword, with a pistol in
the off hand; common clothes
(light armor).
Scrip: Medium.
Ammo: Low.

### Explorer — Endurance

"You travelled to the far edges
of Pluto, where few dare go.
'Home' means nothing to you."

Vitality 14, Endurance 17,
Agility 14, Strength 10,
Marksmanship 5, Focus 6,
Charm 4.
Spear; explorer's hat and
common clothes (light armor).
Scrip: Low.

### Trapper — Marksmanship

"You patiently waited for your
prey, sometimes for days on
end, but you always came back
with surplus to sell."

Vitality 8, Endurance 12,
Agility 5, Strength 5,
Marksmanship 20, Focus 6,
Charm 14.
Musket; common clothes
(light armor).
Scrip: Medium.
Ammo: High.

### Mystic — Focus

"You spent your time sharpening
your mind, ignoring the
trivialities of the world, and
finding your inner power."

Vitality 8, Endurance 10,
Agility 14, Strength 5,
Marksmanship 4, Focus 24,
Charm 5.
Staff; robes (very light armor).
Starting Powers: Crystal Bolt
and Heal.
Scrip: None.

### Miner — Vitality

"You survived the deep and
dangerous methane mines.
Few last long in your
profession."

Vitality 20, Endurance 15,
Agility 9, Strength 12,
Marksmanship 2, Focus 2,
Charm 10.
Pickaxe and light shield;
miner's helmet and mining gear
(medium armor).
Scrip: Low.
Inventory: methane ice.

### Trader — Charm

"You made your living traveling
from outpost to outpost.
Never had to fight for
yourself — protection was
something you paid for."

Vitality 8, Endurance 15,
Agility 15, Strength 3,
Marksmanship 3, Focus 6,
Charm 20.
Dagger; fine clothes
(very light armor).
Scrip: High.

### Guard — Jack of all trades

"You were a guard in the city
of Gelida.
Every day brought something
different, from chasing
runaways to helping the
destitute."

Vitality 10, Endurance 10,
Agility 10, Strength 10,
Marksmanship 10, Focus 10,
Charm 10.
Halberd; guard's helmet and
guard's armor (medium armor).
Starting Power: Heal.
Scrip: Medium.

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
known Powers, scrip.
Expect one save version bump
across the implementation, taken
by the first issue that adds a
saved field.
