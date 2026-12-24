# The crossing caravan

Restoring the beacon gives the families a light to follow.
  The gate stays shut while spores drift out from South Basin.
  The fifth eligible Hushcap defeat opens the way home.

The first wagon brings Isera and Vey.
  Tovan and Orla follow with the second.
  Velliks haul the wagons by alloy draught rails.
  The wagon frames and cleated disc wheels use salvaged Relay alloy.
  Fired basalt ceramic shields the cargo,
  and woven basalt fibre stretches over the canopy ribs.
  Their alternating tripods keep three crescent feet on the ice as they pull.
  A forked crown senses the ice and turns in the wind at rest.

The gate leaf rises with its kinematic collider and the caravan stages on supported ground beyond it.
  The wagons start when the player approaches and part into two parking bays inside the gate.
  Each wagon moves on its own route and drives its animal, wheels, and walkers from its travel.
  When both wagons reach their bays, the four villagers leave in staggered order.
  Their routes home come from the [navigation mesh](navigation.md).
  Each villager’s dialogue opens when they reach their home.

The Listening Flats form a separate shelf beyond the gate.
  The main road bends around ice formations and a cairn made from old wagon bells.
  A ridge joins the outer cliffs and screens the valley from the wagon road.
  A spur overlaps its far end so the return path bends out of sight from the road.
  A [tall cyan waystone](images/overlook-approach.jpg) draws the eye to the foot of the climb.
  The track leads up to a pair of markers above a long valley.
  The near cliff drops straight to the ice,
  with a walkable route around its eastern flank back to the track.
  This lets travelers return after a low-gravity jump.
  The opposite wall rises too steeply to follow the second light up it.
  Beyond the overlook spur the crossing road winds through a succession of broad ice basins.
  A [vault in the eastern rim](images/bat-cave.jpg) opens directly onto the ice beside the track.
  Cold mineral light marks the way under the low arch,
  then picks out the hanging rock shelves above an open landing floor.
  The cliff wraps around the chamber so travelers can walk back to the road without leaving the Surface.
  Three Sawjaws roost from those shelves above the landing floor.
  Travelers on the track or waiting at the mouth stay outside the chamber,
  so the colony does not wake until someone enters and comes into view.
  Seen from below, the hanging bats unfold, swoop inside the chamber,
  and return to their holds when the chamber empties.
  Defeated Sawjaws stay down until Surface renewal returns each one to its own hold;
  see [Enemies](enemies.md#sawjaw-ceiling-roosts-and-swooping-flight).
  See the [placement measurements](../contributing/blender_workflow.md#listening-flats-bat-cave).
  The bends hide the next shelter until the final approach,
  giving travelers time to feel the distance from Nivalis.
  The inn’s amber panes and covered porch mark the end of the road.
  A wide aisle separates the common table from the keeper’s counter
  and leads to three bedrooms.
  The guest room beyond the table keeps the checkpoint away from the busy counter.
  The keeper sleeps behind the counter,
  and the auditor takes the middle room facing the entrance.
  Its door leaf and collider shift aside in one step when the auditor arrives,
  using the same quest event that makes the debrief available.
  An attached east storeroom opens off the common room north of the counter without a key.
  Its warm amber lamps light ribbed basalt-ceramic storage pods on bronze cradles,
  while breached seals and popped lids leave a clear central floor away from the keeper and guest rooms.
  A single permanent Relay roach occupies that storeroom floor,
  kept out of sight from the keeper, common room, and bedrooms,
  and the locked cellar below stages the rest of the permanent infestation across its descent, charge lane, fin gallery, and vault
  (see [Enemies](enemies.md#encounter-design) and [Gameplay Data](gameplay-data.md#place-variants)).
  A framed, sealed cellar hatch anchors the south end of the storeroom,
  with its interaction and return coordinates recorded in [the crossing module](../../src/crossing/crossing.rs)
  and its layout measurements in [the Blender workflow](../contributing/blender_workflow.md#crossing-inn-storeroom).
  The single hatch key starts with the keeper.
  A living keeper hands it over once on acceptance of the cellar job;
  if the keeper dies first, the key waits in the corpse for normal looting.
  Either path issues the one key,
  and holding it completes no quest objective by itself.
  Both inn bed choices stay refused until the hand-in completes.
  The guest room itself stays open,
  and the bed explains the refusal instead of opening its menu:
  a notice names what remains — the keeper's briefing,
  the storeroom or cellar roaches,
  or the return conversation after the last kill.
  If the keeper dies before the hand-in,
  the notice says the room stays shut
  without directing the player to a conversation that cannot happen,
  while the starting tent bed stays open on its own terms.
  Once the hand-in completes,
  both choices stay free forever, including after the keeper's death.
  Solid cliff meshes extend around the shelf and join the gate shoulders.
  The terrain and its collider scene load together with the outpost before play begins.

Tovan’s examination reads the live backpack and records the final objective once.
  The encounter ledger counts combat defeats from quest activation, so looting a corpse or loading one adds no credit.
  A checkpoint restores the parked wagons in their bays, or places a pending arrival on the staging road.

## Petting the parked Velliks

Only the tame caravan Vellik rigs carry `TameVellik` ([`src/crossing/caravan.rs`](../../src/crossing/caravan.rs)).
  Wagons, villagers, and any future feral Velliks remain ineligible even if they share a model or name.
  Petting requires the entire caravan to be parked on the active, ready Surface,
  including after a Surface rebuild or checkpoint load.
  A stopped lead wagon alone does not unlock either animal.

`InteractionTarget::PetVellik` uses the rig’s world-space head contact point
  (`PET_VELLIK.contact_point_m`) and excludes the rig’s own collider for line-of-sight checks.
  It preserves `INTERACT_RANGE`, occlusion, nearest-target selection, and dialogue/menu gates,
  and is offered only from a front approach clear of the flanks and behind the nose collider plane.
  Dispatch rechecks eligibility and requires a fresh `Control::Interact` press;
  Menu Action alone does nothing.

Starting a pet verifies walkable ground and capsule clearance at the authored stance,
  records the player’s prior `WeaponStance`, and holsters drawn gear via `sync_worn` without altering the loadout.
  If the player starts offset from the stance, `Petting::Approaching` walks there via `MoveAndSlide`
  (routing around the front collider corner when needed) before entering `Petting::Active`.
  Competing actions (attacks, blocking, casting, drinking, aiming, reloading, and holster toggles) stay locked out while petting.
  Both full-body `PetVellik` playback in [`src/player/animation/animation.rs`](../../src/player/animation/animation.rs)
  and the selected Vellik’s crown lean in `caravan::animate` read the same `Petting::Active` timeline.
  The crown weight stays zero before contact (`stroke_start_s`),
  eases into a forward lean toward the hand during the stroke,
  and returns smoothly to idle wind sway by recovery (`recovery_end_s`).
  The other Vellik, legs, and wheels remain untouched.

Repeat presses during playback are ignored.
  Movement input, jumping, dodging, dialogue, menus, death, target loss, or leaving `GameState::Playing`
  cancel the action immediately, restore the prior `WeaponStance`, and leave no delayed crown reaction.
  The interaction is transient and repeatable and changes no quest state, rewards, inventory, or save format.

## Settling in Nivalis

Caravan speakers use the shared Plutonian attributes and equipment.
When the wagons park, the villagers become damageable and can flee.
A villager who flees before reaching home returns to the walk when it is safe.
Settled residents return to their standing positions over the [navigation mesh](navigation.md),
  which takes them through their entrances.
The same path brings Nemi back to where the player first hit them.
Running away ignores the mesh and heads directly from the player,
  so each new return plans its own path from wherever the flight ended.
A return with no route heads straight for home instead,
  steering around whatever blocks the direct heading.
Paths are not saved: a restored return plans again.
Sella and Orren take up new posts outside their shared barracks.
Nemi tends the beacon from the courtyard.
His hut sits south of the player’s shelter with its hatch facing back toward the village,
  leaving the starting doorway and the route to South Basin open.

The village’s ceramic shells have open, ramped hatches, supported decks, and solid large furnishings.
Isera and Vey share two cots.
Tovan, Orla, and Nemi each have one, and the barracks has two.
The guards sleep at the rear of the barracks,
  leaving the aisle from the hatch to the weapon rack clear.
Amber overhead lamps light the rack and the bunks in separate pools,
  echoing the amber panes behind the viewport grilles.
Both rack slots hold a weapon upright by its grip,
  so a guard can reach a shortsword or a polearm at the same height.
The player’s own cot in the starting tent is a save point,
as is the inn bed once the stores hand-in has earned the guest room.

The bed checkpoint preserves defeated state, defeated poses, and active flee state.
Living caravan residents load at full health.
A peaceful survivor restores at home if the wagons had parked, including a villager still on the walk at save time.

## Homeward walks

The villagers and the auditor walk in with only a destination, a facing and a departure delay.
The [navigation mesh](navigation.md) routes them from wherever they stand,
so a new destination needs no authored route
and a walker displaced by a flee or a restore still finds the way.
The auditor's destination is the courtyard post.

A captured walk keeps only the remaining delay.
The route is planned again from the restored position.

The mesh leaves out the gate, doors and other actors,
so collision stops a walker at any of them until the way is clear.
A walker with no route stands idle and retries at the mesh's replan rate,
logging one warning for that walk.
It never teleports or walks through geometry.
