# South Basin and Hushcap Caverns

The outpost has a southbound route opposite the core trail.
  Two paths around an ice-fin field lead behind a ridge about 90 meters from the starting tent.
  A single tall glowing mushroom stands at the southwest bend beside the ridge,
  visible from the village courtyard and Old Relay hatch to pull players south around the western flank.
  Its stalk is solid in the collision scene while its luminous cap and roots remain decorative.
  The ridge still hides the mouth from the settlement at the maximum camera orbit distance.
  The reveal comes after the player rounds the bend past the mushroom,
  where matching fungal light spills from the cave arch ahead.

The cave descends through a winding tunnel into three chambers.
  The central chamber splits around a rock column and rejoins before a tall final gallery.
  Pale fungal cups and pocket lighting mark passages.
  Solid rock breaks sightlines so the player can control exposure to Hushcap spit.
  The first chamber has two Hushcaps and an ice worm.
  The second has three Hushcaps, an ice worm, and a relay roach.
  The gallery has three Hushcaps and a relay roach.

The cave is part of the continuous surface world.
  World position drives the basin and cave location labels.
  The separate visual and collision scenes load with the outpost,
  and play waits for the collision hierarchy.
  Enemy placement is shared by spawning and save restore,
  and stable encounter IDs track health, loot, and XP contributions in bed saves.

Tuber plants grow on the basin shelf along the route from the settlement to the cave mouth.
  Each is a pickup placement that renews with its area,
  so a gathered plant returns with the caverns' disposable enemies
  and stamina food never becomes a finite resource.
