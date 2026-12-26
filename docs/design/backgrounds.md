# Backgrounds

## Past-tense philosophy

At character creation, after choosing a look and entering a name,
the game asks **“What was your profession?”**
The question is deliberately past tense:
a background represents who the character *was*, not a class that constrains what they become.
The choice is made once at creation and never changes.
A background sets only the character's starting state and carries no ongoing class effects or hidden modifiers.

![The eight professions with Soldier highlighted](../images/profession.png)

## Baseline and starting grants

New characters baseline at rank **10** in every attribute (see [attributes.md](attributes.md)).
Backgrounds shift starting ranks away from that baseline in both directions
to give each character an immediate mechanical identity.

A background grants only starting state:

- **Starting ranks**, authored directly per attribute rather than as deltas.
- **Starting gear**: equipped and carried weapons and armor at spawn.
- **Starting Powers**, where listed, known without reading a manual.
- **Starting recipes**, where listed, known from creation.
- **Starting scrip**, assigned by wealth tier (None, Low, Medium, or High).
- **Extra inventory**, such as starting methane pouches or methane ice.

Backgrounds are not required to be strictly equal in power.
Levels eventually wash out starting differences,
so distinct build shapes and having a genuinely beginner-friendly option
matter more than audited parity.

## The roster

Exact starting ranks, gear lists, scrip amounts, and flavor descriptions live in
`data/backgrounds/catalog.background.ron`.
Each background embodies a clear starting archetype:

- **Soldier (Strength — beginner friendly):**
  high Strength with the Vitality and Endurance to endure extended fights,
  weak in mental and social attributes.
  Starts with a longsword, heavy shield, basic heavy armor, and a little scrip.
- **Rogue (Agility):**
  the highest Agility and capable Marksmanship,
  but frail and physically weak.
  Starts with a shortsword, an off-hand pistol, light clothes, moderate scrip,
  some methane pouches, and the methane pouch recipe.
- **Explorer (Endurance):**
  high Endurance, Vitality, and quickness,
  with modest offense and poor social standing.
  Starts with a spear, explorer's hat, light clothes, and a little scrip.
- **Trapper (Marksmanship):**
  the sharpest shot and a capable trader,
  but slow and physically frail.
  Starts with a musket, light clothes, moderate scrip,
  plenty of methane pouches, and the methane pouch recipe.
- **Mystic (Focus):**
  unmatched starting Focus paired with quickness,
  but physically frail and poor with ranged weapons.
  Starts with a staff, very light robes, no scrip,
  and already knows the Crystal Bolt and Heal Powers.
- **Miner (Vitality):**
  the toughest starting build with solid Endurance and Strength,
  and minimal Marksmanship or Focus.
  Starts with a pickaxe, light shield, miner's helmet, medium mining gear,
  a little scrip, and methane ice.
- **Trader (Charm):**
  the strongest Charm alongside decent quickness and Endurance,
  but physically weak and poor in a fight.
  Starts with a dagger, very light fine clothes, and abundant scrip.
- **Guard (Jack of all trades):**
  every attribute at the neutral baseline, with no standout strength or weakness.
  Starts with a halberd, medium guard armor, moderate scrip,
  and already knows the Heal Power.

## Persistence

The chosen background ID is saved with the character and displayed on the Character tab.
Its mechanical grants persist naturally through the character's saved ranks, gear,
known Powers, known recipes, and scrip.
