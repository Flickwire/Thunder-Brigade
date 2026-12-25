# Sensors, buildings, mission rules and scoring: specification

Every item is marked CONFIRMED (read directly, with function address) or GUESS.
Units: x east, y north, z up, one terrain cell = 1024 units. Angles are compass bearings: 0 = north (+y), clockwise positive.
Time is in milliseconds (GetTickCount). One simulation tick is 100 ms; at most 5 ticks are run per drawn frame, further backlog is dropped. CONFIRMED (0x433b50)
Object ids: 0 to 199 tanks and trucks, 200 to 699 installations. Sides: 0 United System, 1 Halon, 2 Earth.
"Alive" for a building means that at least one section is not destroyed.

## 1. Sensors and visibility

### 1.1 Who sees and how far - CONFIRMED (0x433a40, 0x4336f0, 0x4332f0, 0x433180, 0x434780)

Only sensor towers, tanks and trucks look for enemies. Weapons bunkers, depots, command centers, launchers and all other
buildings add nothing to their side's knowledge. (No other caller of 0x433a40 exists.)

- Every observer has a range number r, every target has a signature s.
- Full range R = 102400 * r * s. It applies when the observer's sensors are active. Passive sensors reach exactly R / 2.
- The distance is measured in the ground plane only (x and y).

| Observer | r | Active range, s = 1 | Passive range, s = 1 |
|---|---|---|---|
| Sensor tower (all sides, always active) | 2.0 | 204800 | (102400) |
| TTS, TTB1, TTB2, TTH, TTH+, TTD | 0.769231 (1/1.3) | 78769 | 39385 |
| TTS+ | 1.384615 (1.8/1.3) | 141785 | 70892 |
| MTS, MTB, MTH1, MTH1+, MTH2, MTD | 0.923077 (1.2/1.3) | 94523 | 47262 |
| UTS1, UTS1+, UTS2 | 1.153846 (1.5/1.3) | 118154 | 59077 |
| UTB, UTB+, UTH, UTD | 0.692308 (0.9/1.3) | 70892 | 35446 |
| all six truck types | 0.3 | 30720 | 15360 |

| Target | s | Where |
|---|---|---|
| tank | 1.0 | equipment table 0x4eb650 (100 bytes per type), field +0x30 |
| stealth tank with working stealth equipment | 1/2.6 Earth (TTS, TTS+), 1/2.0 Halon (MTS), 1/2.3 United (UTS1, UTS1+, UTS2) | 0x4352e0, 0x434c90, 0x435900 |
| stealth tank, stealth equipment destroyed | 1.0 | 0x435900, 0x435da0 |
| truck | 1.5 | 0x4ebe28 |
| sensor tower | 0.8 | 0x414a30 |
| any other building | 1.0 | 0x4154b0, 0x415d70, 0x416630, 0x417210 |

If a tank's sensor equipment is destroyed its sensors are forced to passive and cannot be switched to active. CONFIRMED (0x435900, 0x435d20)

### 1.2 Hills - CONFIRMED (0x4336f0, 0x432e80)

- A ray goes from z + half the target's radius to z + half the observer's radius. The ground is sampled every 3000 units
  along the ray and at its end. The ray is blocked if a sample is at or below the ground (margin 0.0078).
- The same marcher with the same 3000 step is used for bunker line of sight.

### 1.3 What a side knows about an enemy object - CONFIRMED (0x433180, 0x433630)

For each target and each side the game counts four things: active or passive observers in range, each with a clear ray or regardless of hills.

| Target's own sensors | Seen fully (level 2) if | Seen as a contact (level 1) if |
|---|---|---|
| passive | an active observer has it in range with a clear ray | a passive observer has it in range with a clear ray |
| active | an active observer has it in range, hills do not matter | a passive observer has it in range, hills do not matter |

- Level 2 always: own side, and objects that are disclosed by the scenario (1.5).
- Otherwise level 1 while a "revealed until" time has not passed (1.4). Otherwise 0 = not seen.
- Sensor towers count as targets with active sensors, so they can be spotted through hills. Other buildings are passive targets. CONFIRMED (0x414a30, 0x4302e0)

### 1.4 Refresh and memory

| Item | Value | Status |
|---|---|---|
| Scan by a sensor tower or computer tank | every 16 ticks (1.6 s) | CONFIRMED (0x4148e0, 0x41abc0) |
| Scan by the player's tank | every 8 ticks (0.8 s) | CONFIRMED (0x4267d0) |
| Memory of tanks after contact is lost | none: gone at the next scan of the last observer | CONFIRMED (0x4332f0) |
| Shooter that hits an installation | revealed to that installation's side for 6000 ms after impact, everywhere and at any range | CONFIRMED (0x43d6d0, 0x433440) |
| A destroyed tower or tank | its observations are removed at once | CONFIRMED (0x4334d0, 0x433ac0) |
| Belief about buildings | each side keeps a "believed alive" flag per building. It is corrected only while the side sees the building (checked every 16 ticks and when a section dies). A building destroyed out of sight stays "alive" for that side | CONFIRMED (0x4142a0, 0x413f20) |
| `Seen=1` on an installation | both other sides start with that flag set | CONFIRMED (0x420670) |

### 1.5 Disclosing - CONFIRMED (0x420e60, 0x4302e0, 0x430140)

DiscloseTargets makes every object with Target=1 permanently level 2 for the enemies, DiscloseInstallations all buildings,
DiscloseVehicles all tanks and trucks of that federation. Defaults: DiscloseTargets=1, the others 0. CONFIRMED (0x492470)

### 1.6 "Enemy sensors are tracking you" - CONFIRMED (0x4267d0, 0x430140)

- Tested every 256 ticks (25.6 s), only while the player's tank is alive and the finish command (4.4) has not been given.
- Shown if any other side has the player at level 1 or 2 at that moment. Never shown if the player is visible because of disclosing.
- Sound `Alarm04` goes with it, unless one of the player's timers is less than 10000 ms old. GUESS: the time of the last hit taken (field not traced).

### 1.7 Sensor display on the HUD - CONFIRMED (0x422b70, 0x4267d0)

- Display radius = 102400 * r of the player's own tank, whatever the sensor mode.
- Shown: up to 100 objects within that distance that the player's side sees (level 1 or 2, so contacts of friendly towers and tanks count).
  Buildings only while alive. The list is rebuilt every 8 ticks.
- Player's sensors active: objects carry their direction (arrow), missiles are shown. Passive: plain dots, no missiles.
- Difficulty Easiest in single player: everything in range is shown, seen or not, and missiles always.

### 1.8 Target selection and lock on the main view - CONFIRMED (0x4265e0, 0x4265b0)

Candidates are the objects on screen that are within 102400 * r of the player's tank type and are seen by the player's side. The lowest score wins:

    score = |sx| + |sy - 1.90986 * p| + distance / 40960
            - 0.5   if it is a tank or truck
            - 100   if it is an enemy
            - 1000  if it is the enemy the player hit last

sx, sy: screen offset from the centre; p: the upward aim correction of the inside view in radians (8.6), 0 in level view without a target.
- A manually locked object wins outright while it is a candidate, and stays selected for 3000 ms after it stops being one.
- The "hit last" preference also ends 3000 ms after that object was last a candidate, or when it is gone.

### 1.9 Coverage picture on the map - CONFIRMED (0x432860, 0x434780, 0x414770)

- Spot radius on the map = 76800 * r, not 102400 * r. Sensor tower 153600; tanks 76800 * the r above. It does not change with the sensor mode.
  A tower without living section has radius 0. (map.md section 3 describes how a spot is drawn.)
- The program also keeps a 128x128 "federation map" per side. That is not sensor coverage: it marks places within range
  of known enemy weapons bunkers and is used by computer pilots to plan routes. CONFIRMED (0x4312a0, 0x4316f0). It is refreshed every 2000 ms.
- The red territory polygon is multiplayer only. In single player it is never computed, so nothing is tinted. CONFIRMED (0x421500, 0x42db90, 0x428370)
  Shape: convex hull of the centres of all living installations of that side; fewer than 3 points gives no polygon;
  the second point is ignored if closer than 70 units to the first. It is redrawn when the perimeter changes by more than 7. CONFIRMED (0x4286d0, 0x4289c0)

## 2. Buildings

### 2.1 Hit points and damage - CONFIRMED (0x48ed30, 0x413f20, 0x413d80, 0x43a810)

| Kind | Total hit points | Sections |
|---|---|---|
| sensor tower, weapons bunker, command center, missile launcher | 200 | 1 |
| depot: UDepot, MDepot, TDepot | 1200 | 4, 6, 4 |
| space transport: U, M, T | 800 | 4, 5, 4 |
| UVillage | 1050 | 8 |
| UIndustrial | 1200 | 8 |
| MEmperorBase | 1200 | 4 |
| TSpaceDef | 1050 | 7 |
| TProduction | 900 | 6 |

- Each section collects its own damage. It dies when damage * number of sections > total hit points (strictly greater).
- A normal shot hurts one section: the living one whose centre distance minus its model radius is smallest at the point of impact.
- Damage per hit starts from the weapon's damage number, then:

| Factor | When |
|---|---|
| 0.2 | rail gun and HV rockets against any building |
| random, evenly between 0.3 and 1.7 | missiles against buildings |
| 1.5 | the shooter is an installation |
| 2 | a twin shot (both barrels at once) |
| 0 | AT mines do nothing to buildings |
| 1000000 | long-range missile, on every living section whose surface is closer than 5120 units |

  The result is cut to a whole number. Plasma also weakens with distance: full up to half its nominal range, then falling to half at the full range.
- Difficulty factor in single player, only between the player's side and an enemy side (0x431e70, table 0x4dc880).
  A = shot at, or by, the player or a wingman; B = other friendly units. Damage taken is multiplied by the number, damage dealt is divided by it.
  A friendly installation that shoots uses column A.

| | Easiest | Easy | Normal | Hard | Hardest |
|---|---|---|---|---|---|
| A | 0.2 | 0.6 | 0.9 | 1.0 | 1.5 |
| B | 0.8 | 1.0 | 1.0 | 1.0 | 1.2 |

- After the finish command (4.4) buildings of the player's side can no longer be damaged.

### 2.2 When the whole building falls - CONFIRMED (0x413f20, 0x416c30)

After a section dies the rest dies at once if either rule is true:
1. No living section with a door is left (depots and space transports only).
2. (number of dead sections) * (share of section 0) >= 0.993. The original always uses the share of the first table row.
   Rows with share 0 (depots) never trigger this.

| Type | Falls after |
|---|---|
| UDepot | UDepot-1 and UDepot-2 are dead |
| MDepot | all 6 |
| TDepot | TDepot-1 and TDepot-2 are dead |
| USpaceship | any 3 |
| MSpaceship | MSpaceship-1 and -2, or any 3 |
| TSpaceship | TSpaceship-1 and -2, or any 3 |
| UVillage | any 7 |
| UIndustrial | any 3 |
| MEmperorBase | all 4 |
| TSpaceDef | any 2 |
| TProduction | any 3 |

The kill is counted once, when the last section is dead, and not at all for Decorative=1.

### 2.3 Explosion and change of model - CONFIRMED (0x413980, 0x413ae0)

- Effect "building" when a section dies, "regen" when it returns. Size = 1.9 * the largest of the intact model's three box sides.
  Centre: section position, height = ground + 0.2 * size. Not created if the camera is farther than 133120.
- The state changes at once; the visible model changes 750 ms later.

### 2.4 Regeneration - CONFIRMED (0x4142a0, 0x430e80, 0x430db0)

- Checked every 16 ticks, per section. A dead section returns with zero damage when more than 1500 ms and more than
  InstallationRegenTime * 1000 ms have passed since it died. Negative time (default -1): never. Buildings with Target=1: never.
- Tanks: if RegenerateTanks=1 a destroyed tank (not a truck, not the player in single player) is put in a queue. The queue is served
  once per second: a new tank of the same type and AI level appears inside a randomly chosen depot or space transport of its side that still
  has a living section with a door, and gets back its scenario group number. It then leaves through a door.
- If no such depot is left, the first own depot without Target=1 is marked to regenerate with time 0 (1500 ms rule only). The queue waits.

### 2.5 Weapons bunker - CONFIRMED (0x415b80, 0x4158d0, 0x4150a0, 0x414e00, 0x4388d0, 0x438a90)

| Item | Value |
|---|---|
| Choice of target | every 16 ticks: the nearest enemy tank or truck |
| Range | 61440 (60 cells) in the ground plane from the building's centre; "nearest" is by 3D distance from the muzzle |
| Stealth rule | a tank with working stealth equipment only within 61440 / factor (3D, from the muzzle): Earth 23631, Halon 30720, United 26713 |
| Line of sight | clear ray (1.2) from muzzle to target centre, needed for choosing and again for firing |
| Sensors | own; independent of what the side sees |
| Turning | 2.5 degrees per tick (25 degrees/s) for bearing and for elevation, both at the same time |
| Elevation limits | -50 to +50 degrees; bearing unlimited. Start position: the building's bearing, elevation 0 |
| Fire | once every 30 ticks (3 s), when the global tick number passes a multiple of 30, so all bunkers fire on the same tick |
| Fires only if | bearing error + elevation error < 8 degrees, horizontal distance to the aim point > 700, clear ray to the aim point |
| Direction of the shot | where the barrel points now, no random spread |
| Weapon | rail gun number 0 (damage 13, times 1.5 = 19.5 before difficulty), speed 61440 units/s, maximum range 102400 |
| Barrel | muzzle point 0 only, also for the twin-barrelled UTurret |
| Difficulty | only through the damage factor. Range, rate and aim are the same on all levels |
| No target | the turret stays where it is |

Lead: with flight time T = distance / 61.44 ms, the aim point is target position + target velocity * T * (1 + 0.5 * J).
J is random, evenly between -1 and 1, and is drawn again after each shot. Velocity is the movement during the last tick.
So a target that stands still is always aimed at exactly, and the error grows with sideways speed and distance.

Moving parts: the turret models have the animation parameters `Dir` = (turret bearing - building bearing) / 360 degrees, taken modulo 1, and
`Climb` = (elevation - lower limit) / (upper - lower limit). The pivots are inside the model. Muzzle points are the model's reference points.
Turning sounds MoveTurret09L (U), MoveTurret08L (M), MoveTurret06L (T): start below 35840 units, stop above 40960.

### 2.6 Missile launcher - CONFIRMED (0x4290b0, 0x415590, 0x415400, 0x43bae0, 0x429570, 0x429460)

- Requests from designators are handled once per second by the nearest living launcher of that side (smallest |dx| + |dy|). A launcher that is still turning is busy.
- Turning as in 2.5, elevation 0 to 90 degrees. The missile leaves at the first check with a total error below 1 degree. No other reload time was found.
- Flight time in ms = path length * 0.048828 (20480 units/s), at most 65535. The path climbs, flies level and dives.
  Level height = the higher of launcher height and target ground + 1500, plus 15000; raised if needed to 5000 above any ground on the way.
- While it flies the target point can be moved up to 39424 units away from the original point.
- Impact: every object whose centre is closer than its radius + 5120 is destroyed.
- Interception: if the straight ground line from launcher to target comes within 204800 units of a living enemy sensor tower, the missile is destroyed
  where the line enters that circle. If the launcher itself is inside the circle, immediately.

### 2.7 Doors of depots and space transports - CONFIRMED (0x416060, 0x416170, 0x4163e0, 0x416ae0, 0x4166a0, 0x4169e0)

- Door i of a section uses reference points 2i (inside) and 2i+1 (outside) and the animation parameter `Door<i>` (0 closed, 1 open).
  A leaving tank is placed on the inside point and faces the outside point. At most 8 doors per building.
- Speed 0.04 per tick: 2.5 s to open, 2.5 s to close.
- A door is free when it is closed (below 0.007) and has no user. A tank that wants to leave takes the first free door in a living section,
  otherwise it queues at a random door in a living section.
- The door is opened for the first tank in its queue, starts closing when that tank releases it, and is handed on after it has closed.
  The queue is checked every 16 ticks and whenever a door is released.
- Sound MoveTurret06L while a door moves, below 51200 units.
- When a section dies: tanks that use or wait for its doors are destroyed, and of the tanks parked inside one in N, N = number of living sections
  including this one, starting from a random tank. CONFIRMED (0x416c30)
- When a leaving or landing tank releases its door: 8.8 and 8.9. Positions of all door points: 8.5. Not traced: repair and refuelling in multiplayer.

### 2.8 Ground under a building - CONFIRMED (0x4133e0, 0x407380, 0x409a60, 0x4088d0)

1. A grid node (every 1024 units) is covered if it lies inside the rotated box (x and y limits of the intact model) of any section.
2. For each grid row the covered nodes become one span from the first minus 1 to the last plus 1. Gaps in between are filled.
3. Each row's span is widened to also contain the spans of the rows directly above and below. This adds one row at each end.
4. Average the original heights along the edge of this area: all nodes of the first and last row, and the two ends of the others.
   (The original reads the right end too far: one node beyond the area on the first and last row, two nodes beyond on the others.)
5. Height = average rounded to the nearest multiple of 64. All nodes of the spans get it. Terrain textures stay.
6. This height is stored for the building and is used for its z.

Building z = flattened height - lowest z of the intact model of section 0. CONFIRMED (0x413890)

## 3. Section layout

Applies to all types. CONFIRMED (0x48ed30 for the table, 0x4133e0 for the maths, 0x413890 for the height)

    section x = X + x cos(D) + y sin(D)
    section y = Y - x sin(D) + y cos(D)
    section bearing = D + rotation

- X, Y: `Coords`. D: `Dir`, whole degrees from -360 to 360, clockwise from north seen from above. Positive turns are clockwise for both D and the rotation column.
- Height: every section has the same z as the building (2.8). There are no height offsets.
- Wreck: same x, y and bearing. Same z too, except in buildings with a single section: there the wreck is put on the ground by its own lowest point.
- Single-section types (x = y = 0, rotation 0): USensor, UTurret, UCommand (model UCC), ULauncher, MSensor, MTurret, MCommand (MCC), MLauncher,
  TSensor, TTurret, TCommand (TCC), TLauncher. Wreck = model name + "-Wreck".

| Type | No. | Intact model | Wreck model | x | y | Rotation (deg) | Doors |
|---|---|---|---|---|---|---|---|
| UDepot | 0 | UDepot-3 | UDepot-3-Wreck | 0 | 1200 | 0 | 0 |
|  | 1 | UDepot-1 | UDepot-1-Wreck | -2850 | 1800 | 0 | 1 |
|  | 2 | UDepot-2 | UDepot-2-Wreck | 2850 | 1800 | 0 | 1 |
|  | 3 | UDepot-4 | UDepot-4-Wreck | 0 | -2250 | 0 | 0 |
| USpaceship | 0 | USpaceship-1 | USpaceship-1-Wreck | -1500 | 2250 | 0 | 2 |
|  | 1 | USpaceship-2 | USpaceship-2-Wreck | -1500 | 0 | 0 | 1 |
|  | 2 | USpaceship-3 | USpaceship-3-Wreck | 1500 | 2250 | 0 | 2 |
|  | 3 | USpaceship-4 | USpaceship-4-Wreck | 1500 | 0 | 0 | 1 |
| UVillage | 0 | Village-6 | Village-6-Wreck | 0 | 0 | 0 | 0 |
|  | 1 | Village-3 | Village-3-Wreck | -12000 | -6000 | 0 | 0 |
|  | 2 | Village-4 | Village-3-Wreck | 12000 | 0 | 0 | 0 |
|  | 3 | Village-5 | Village-3-Wreck | 6000 | -12000 | 0 | 0 |
|  | 4 | Village-2 | Village-2-Wreck | -6000 | 12000 | -45 | 0 |
|  | 5 | Village-2 | Village-2-Wreck | 6000 | 12000 | 0 | 0 |
|  | 6 | Village-1 | Village-1-Wreck | -6000 | -18000 | 45 | 0 |
|  | 7 | Village-1 | Village-1-Wreck | 18000 | -12000 | -45 | 0 |
| UIndustrial | 0 | Processing0 | Processing0-Wreck | 0 | 0 | 0 | 0 |
|  | 1 | Processing1 | Processing1-Wreck | 4800 | 3000 | -45 | 0 |
|  | 2 | Processing1 | Processing1-Wreck | 6600 | -1200 | -45 | 0 |
|  | 3 | Processing1 | Processing1-Wreck | 0 | -7200 | 0 | 0 |
|  | 4 | Processing2 | Processing2-Wreck | -3300 | 6900 | 0 | 0 |
|  | 5 | Processing3 | Processing3-Wreck | -5400 | 2100 | 0 | 0 |
|  | 6 | Processing3 | Processing3-Wreck | 0 | 8100 | 90 | 0 |
|  | 7 | Processing3 | Processing3-Wreck | 5100 | 4800 | 135 | 0 |
| MDepot | 0 | MDepot | MDepot-Wreck | 0 | 2250 | 180 | 1 |
|  | 1 | MDepot | MDepot-Wreck | 0 | -2250 | 0 | 1 |
|  | 2 | MDepot | MDepot-Wreck | -6000 | 2250 | 180 | 1 |
|  | 3 | MDepot | MDepot-Wreck | -6000 | -2250 | 0 | 1 |
|  | 4 | MDepot | MDepot-Wreck | 6000 | 2250 | 180 | 1 |
|  | 5 | MDepot | MDepot-Wreck | 6000 | -2250 | 0 | 1 |
| MSpaceship | 0 | MSpaceship-1 | MSpaceship-1-Wreck | -1820 | 0 | 0 | 3 |
|  | 1 | MSpaceship-2 | MSpaceship-2-Wreck | 1820 | 0 | 0 | 3 |
|  | 2 | MSpaceship-3 | MSpaceship-3-Wreck | 0 | -7540 | 0 | 0 |
|  | 3 | MSpaceship-4 | MSpaceship-4-Wreck | 0 | 6500 | 0 | 0 |
|  | 4 | MSpaceship-5 | MSpaceship-5-Wreck | 0 | 0 | 0 | 0 |
| MEmperorBase | 0 | HalonFort0 | HalonFort0-Wreck | 0 | 0 | 0 | 0 |
|  | 1 | HalonFort1 | HalonFort1-Wreck | -6000 | 3000 | 0 | 0 |
|  | 2 | HalonFort2 | HalonFort2-Wreck | 4500 | 4500 | 0 | 0 |
|  | 3 | HalonFort3 | HalonFort3-Wreck | 0 | -7500 | 0 | 0 |
| TDepot | 0 | TDepot-1 | TDepot-1-Wreck | 0 | -1500 | 0 | 3 |
|  | 1 | TDepot-2 | TDepot-2-Wreck | 0 | 1500 | 0 | 3 |
|  | 2 | TDepot-3 | TDepot-3-Wreck | -2700 | 0 | 0 | 0 |
|  | 3 | TDepot-4 | TDepot-4-Wreck | 2700 | 0 | 0 | 0 |
| TSpaceship | 0 | TSpaceship-1 | TSpaceship-1-Wreck | 1050 | 0 | 0 | 3 |
|  | 1 | TSpaceship-2 | TSpaceship-2-Wreck | -1050 | 0 | 0 | 3 |
|  | 2 | TSpaceship-3 | TSpaceship-3-Wreck | 0 | 3750 | 0 | 0 |
|  | 3 | TSpaceship-4 | TSpaceship-4-Wreck | 0 | -3300 | 0 | 0 |
| TSpaceDef | 0 | AstDefenceCenter | AstDefenceCenter-Wreck | 0 | 0 | 0 | 0 |
|  | 1 | AstDefence1 | AstDefence1-Wreck | -4900 | -2800 | 0 | 0 |
|  | 2 | AstDefence1 | AstDefence1-Wreck | 4900 | -2800 | -120 | 0 |
|  | 3 | AstDefence1 | AstDefence1-Wreck | 20 | 5640 | 120 | 0 |
|  | 4 | AstDefence2 | AstDefence2-Wreck | -4900 | -2800 | 0 | 0 |
|  | 5 | AstDefence2 | AstDefence2-Wreck | 4900 | -2800 | -120 | 0 |
|  | 6 | AstDefence2 | AstDefence2-Wreck | 20 | 5640 | 120 | 0 |
| TProduction | 0 | Production1 | Production1-Wreck | -8000 | 0 | 0 | 0 |
|  | 1 | Production2 | Production2-Wreck | 10800 | 0 | 0 | 0 |
|  | 2 | Production3 | Production3-Wreck | -4800 | 8800 | 90 | 0 |
|  | 3 | Production3 | Production3-Wreck | 4800 | 8800 | 90 | 0 |
|  | 4 | Production3 | Production3-Wreck | -4800 | -8800 | -90 | 0 |
|  | 5 | Production3 | Production3-Wreck | 4800 | -8800 | -90 | 0 |

Notes: Village-3, Village-4 and Village-5 share the wreck Village-3-Wreck. The three AstDefence1 and AstDefence2 pairs sit on the same spots.
The 120 degree steps of TSpaceDef fit the bearings of its three outer spots, which confirms the turning direction.

## 4. Mission logic

### 4.1 Update order - CONFIRMED (0x45da60, 0x4a1280, 0x4a1db0)

- Every 2000 ms one of the three federation commands is updated in turn, so each one every 6 s. At the start all three are updated.
- The scenario's Action triggers are tested on every drawn frame, for the player's federation. But the clock (IsPassed) and the knowledge about
  installations (IsSeen, IsIntact, IsFunctional for buildings) are those of the last federation update, so they can lag up to 6 s.
- The default end rules (4.3) are tested every 2000 ms, except the second way to win, which is tested with the triggers.
- In training missions neither default rules nor triggers are used.

### 4.2 Trigger rules - CONFIRMED (0x49b940, 0x4916c0)

All conditions must hold; `Or` separates alternatives.

| Condition | True when |
|---|---|
| IsPassed n | n seconds of mission time have passed |
| IsExecuting p / IsFinished p | plan p has groups assigned / is finished |
| IsIntact names, n | at least n (default 1) members of the named groups plus named buildings not known by the player's side to be destroyed |
| IsFunctional names, n | as above, but only groups that still have a usable weapon |
| IsSeen b | own building: seen by one of the other sides. Enemy building: seen by the player's side at some time, and not known to be destroyed |
| IsGroupAtLocation g, l, d | the first member of g is closer than d to l in the ground plane (default 50000) |
| IsGroupTogether g, d | g is not empty and all are within d of the first member (default 10000) |
| IsAttacking names, n | groups on an attack task have together at least n members |
| IsRank, IsMissionScore, IsCampaignScore | value reached or exceeded |
| IsTrue t | trigger t is true |

A name may end in `*` for "begins with"; up to 10 names. `Not...` reverses the result.

| Type | Behaviour |
|---|---|
| Disposable | stays true once true; for actions fires once |
| Permanent | stays true once true; its action fires on every test |
| Dynamic | tested anew every time |
| DynamicDisposable | tested anew; dead for ever after going false again; actions fire once |
| DynamicRamp | true only at the moment it changes from false to true |

### 4.3 Winning and losing

With a Win or Retreat action in the scenario, only the actions and the player's death decide. Without one, all of these apply. CONFIRMED (0x4203e0, 0x4a1db0)

- A federation is defeated when
  - it had objects with Target=1 at the start and none of them is alive ("All targets destroyed"), or
  - it had none, RegenerateTanks=0 and it has no living tank ("All tanks destroyed"). Trucks do not count as tanks.
- The player's federation defeated: mission lost.
- Fewer than two undefeated federations left, or a defeated federation has EndIfDefeated=1: mission won, unless it is already lost.
- Second way to win, tested every frame: every other federation has RegenerateTanks=0 and no group with a usable weapon left, and every enemy installation
  with Target=1 is destroyed as far as the player's side knows.
- Only federations with an installation, a vehicle group or the player take part. CONFIRMED (0x493910)
- Count detail: a vehicle entry with Target=1 adds one to the starting target count, whatever its Number. CONFIRMED (0x4210a0)

| Action | Effect (0x41fbd0) - CONFIRMED |
|---|---|
| Win | ignored if already won or lost. Marks the mission as won, so a later Defeat has no effect. After 4 s (40 ticks) the end message |
| Retreat | the same 4 s and message, but the mission is not marked: a later Defeat still counts and a later Win too. The player may finish now, and that counts as success |
| Defeat | ignored after Win. The battle ends at once as failed, with Param as the reason |
| Text, Voice | message, voice file |
| Activate | creates the listed installations and groups that were Inactive and do not exist yet |
| SetWaypoint | installation, group or location as the player's waypoint |

- End message: Param, or "Mission completed!" with IngameMissionCompleted.wav if Param is empty; then "Press 'F' to finish". CONFIRMED (0x433b50)
- The player's tank destroyed: about 2.5 s later the mission ends as failed. There is no respawn in single player. CONFIRMED (0x4267d0)

### 4.4 Finishing with F - CONFIRMED (0x4263d0, 0x426350, 0x433b50)

- Allowed after the end message, and only if no enemy tank on the threat list of the player's group has hit a member of that group during the last 15000 ms.
  The end message itself waits for the same condition. It is tested again every tick, so permission can be lost again.
- Not allowed: "Can't engage autopilot while still in battle!"
- Allowed: the result screen (success) appears immediately. In the background the autopilot flies to the nearest own depot or space transport that has a
  living door section and is not Decorative (smallest |dx| + |dy|). Without one the tank just stops.

### 4.5 Instant action - CONFIRMED (0x459150, scenario file)

It is the ordinary single scenario `Instant Action.sce` at difficulty Easiest. Nobody respawns: RegenerateTanks=0 for both sides. Default end rules apply.

### 4.6 Start positions - CONFIRMED (0x4210a0, 0x4209a0, 0x421500)

| Who | Where |
|---|---|
| Player | `Coords`, bearing `Dir` |
| Group without Base | first member on `Coords`; each next one further east by twice the model radius of the previous one; y unchanged; bearing 0. The row continues over several TankType entries |
| Group with Base | all inside that building; they leave through its doors (2.7) |
| Wingman n (1, 2, ...) with Location | exactly on that location |
| Wingman n without | player's `Coords` + (2000 * n, 0), always due east, not turned by the player's Dir; bearing 0 |

- Unnamed wingmen are Alpha, Beta, Gamma, Delta, Omega. At most 5 wingmen.
- The height is first written as 0, then set to 400 above the ground when the tank is created (8.10).

## 5. Scoring

### 5.1 Mission rating - CONFIRMED (0x45d150, 0x45d9f0)

"Enemy" means both other federations added together. For each row with a total above 0 add the weight to W and the points to S.
n is the number destroyed (not above the total), t the total.

| Row | Weight | Points |
|---|---|---|
| Own targets | 25 | 25 * (t - n) / t |
| Enemy targets | 2 | 2 * n / t |
| Wingmen | 20 | 20 * (t - n) / t |
| Enemy installations | 7 | 7 * n / t |
| Own installations | 15 | 15 * (t - n) / t |
| Own tanks | 10 | 10 * (t - n) / t |
| Enemy tanks | 15 | 15 * n / t |
| Own trucks | 3 | 3 * (t - n) / t |
| Enemy trucks | 3 | 3 * n / t |

    base             = 100 * S / W * 50 / NormalScore        (NormalScore: 100 if missing)
    difficulty bonus = base * 0.5 * level                    (Easiest 0, Easy 1, Normal 2, Hard 3, Hardest 4)
    saving bonus     = (base + difficulty bonus) / 2         never saved in this battle
                       (base + difficulty bonus) / 4         saved once
                       0                                     saved twice or more
    rating           = base + difficulty bonus + saving bonus, cut to a whole number

- So the difficulty bonus is 0, 50, 100, 150 or 200 percent.
- Totals include groups and buildings that are still Inactive. Buildings with Destroyed=1 or Decorative=1 are left out.
  Own tanks include the player and the wingmen. CONFIRMED (0x4210a0, 0x421ee0)
- A repeated kill of a regenerated object counts again, but n is limited to t. CONFIRMED (0x431fd0, 0x45d9f0)
- The number of saves is stored in the saved game. Loading takes the lower of the saved and the currently chosen difficulty. CONFIRMED (0x45bc40, 0x45b540)
- A failed mission shows the same figures, but nothing is recorded.
- The result screen shows the four parts of the base: targets, installations, tanks, vehicles (and wingmen), each scaled in the same way. CONFIRMED (0x465480)

### 5.2 Bonuses, medals, ranks - CONFIRMED (0x45d150, 0x44f3b0, 0x453bf0)

1. Before the `Bonuses` triggers are tested the three values are set: IsMissionScore = rating (without bonuses), IsCampaignScore = average including
   this rating, IsRank = current rank (0 Recruit, 1 Private, 2 Corporal, 3 Sergeant, 4 Lieutenant, 5 Captain, 6 Major, 7 Colonel).
2. Entries are tested in file order. Bonus adds its number to the rating, Medal gives a medal, Rank sets the new rank. If several Rank entries are true the last one counts.
   At most 10 bonus texts and 10 medals are kept.
3. Only after success: the rating (with bonuses) is added to the pilot's list, medals are added (100 at most), the rank is replaced, the next mission opens.

- There is no rank or medal rule in the program itself; everything comes from the scenario files.
- New pilot: Recruit, difficulty Normal.
- Medal order: Combat Star (First Degree, Marksman, Top Shot), Cross of Gratitude (First, Second, Third), Cross of Honor (Ruby, Emerald, Diamond),
  Torch of Freedom, Claws of Steel, Angel Wings.
- "Skip mission?" (campaign) counts as success with rating 0 and without bonus points; medals and ranks are still tested. CONFIRMED (0x45ebc0, 0x45ea90)

### 5.3 Campaign rating - CONFIRMED (0x453c70)

Average of all mission ratings so far, rounded to the nearest whole number: (sum + n / 2) / n with whole-number division.

### 5.4 Best list and multiplayer

- Single scenarios keep a best list sorted by rating, highest first. CONFIRMED (0x497750). Equal ratings: shorter time first. GUESS (field not traced)
- 0x470370 is the multiplayer game report, not the campaign rating. Weights per side: own targets 25, own installations 15, own tanks 10,
  enemy targets 2, enemy installations 7, enemy tanks 15; the results of all sides are scaled so that they add up to 100. CONFIRMED (0x470370)

## 6. Side finding: pilot skill and difficulty - CONFIRMED (0x41abc0, 0x418cd0)

Difficulty shifts the AILevel of computer pilots by -5, -3, 0, +2, +5 (Easiest to Hardest) for enemies of the player, and by the opposite amount for the player's side.

## 7. Not determined

- Repair and refuelling of tanks in multiplayer.
- The look of the "building" and "regen" effects.
- The missile lock rules of the weapon itself.
- Two counts in the model header (numbers 9 and 12) and the model's third data table; none is needed for positions or animation.

## 8. Reference points, cameras, leaving a base

### 8.1 Where reference points are stored - CONFIRMED (0x401000, 0x401130)

Not in the model's own entry but in the record **"Header Block"** of 3dmodels.dat: an i32 model count (149), then one 108-byte entry per model.
Entry number = the model's id in the archive directory. All offsets count from the start of that record.

| Offset in entry | Type | Meaning |
|---|---|---|
| +0x00 | f32 | radius |
| +0x04 | 3 f32 | smallest x, y, z |
| +0x10 | 3 f32 | largest x, y, z |
| +0x1c | 64 bytes | bit masks (8 x 8 bytes) |
| +0x5c | i32 | number of reference points |
| +0x60 | u32 | offset of the reference points |
| +0x64 | i32 | number of animation channels |
| +0x68 | u32 | offset of a list of u32 offsets of zero-terminated names (`Dir`, `Climb`, `Door0`, ...) |

A reference point is 16 bytes: u16 present (0 = this number is unused), u16 part number, 3 f32 position. The position is in the model's common rest
space, the same space as the vertices; the part number only says which part's animation moves it.

### 8.2 How a point follows its part - CONFIRMED (0x401590, 0x401aa0, 0x401b50, 0x44aa80, 0x44aff0, 0x44ad30, 0x44b6c0)

Part record, 50 bytes:

| Offset | Type | Meaning |
|---|---|---|
| +0x00 | u16 | number of keys |
| +0x02 | u16 | first key |
| +0x04 | u16 | flags: bit 0 = animate also when the channel value is 0; the other bits: 0 stop at the end, 1 repeat, 2 back and forth |
| +0x06 | u16 | channel number (index into the names of 8.1) |
| +0x08 | f32 | length L of the channel range |
| +0x0c | u16 | pivot (index into the vector list) |
| +0x0e | 4 x 8 bytes | four levels of detail |
| +0x2e | u16 | first child |
| +0x30 | u16 | next sibling |

Key record, 53 bytes: u8 kind of the segment that ends at this key (0 = smooth, anything else = straight line), then f32: time; tension, continuity,
bias (Kochanek-Bartels spline); translation x, y, z; rotation bearing (clockwise), pitch (up), roll in radians; scale x, y, z.
Number of keys in the file = (third offset - second offset of the model's table list) / 53, checked on 8 models.

1. Fold the channel value v into 0..L by the flag. Key time = v / L * time of the last key. One key = constant pose.
   At the two ends of a spline the tangent is half the difference over the end segment.
2. A part without keys, or with v = 0 and flag bit 0 clear, simply uses its parent's transform.
3. Otherwise p' = P + T + Rot * (S * (p - P)), with P pivot, T translation, S scale per axis. Repeat with the parent, up to the root.
   A scale of 0 or less hides the part.
4. The reference point goes through exactly this chain of its part, then through the object's placement (roll, pitch, bearing, then position).

Important: many models have a **constant** pose in their root or housing part (UTurret and MTurret are lowered by 900 and 1042.5; door parts of the
MSpaceship are shifted by 1820, of the TSpaceship by 1050, of the TDepot by 1500; TDepot-2 is turned by 180 degrees). Such a pose applies always, so raw positions from the file are wrong for these models. The tables below are already transformed.

Checked by calculation on UTB, MTH1, UTurret, UDepot-1, MDepot and USpaceship-1: muzzles lie at the guns, door points on either side of the doors.

### 8.3 Numbering on tanks - CONFIRMED (0x436f00, 0x4348b0)

| Weapon | Point |
|---|---|
| Hypervelocity rockets, rail gun | 0, 1 in turn (lowest bit of a shot counter) |
| Double shot | starts at the middle between 0 and 1 |
| Missiles | 2, 3 in turn (left, right) |
| Mines | 4 |
| Plasma | 5 |

- If a number is unused on that tank, the next lower one that exists is taken (1 becomes 0, 5 becomes 4, 3, ...).
- There are no points for the driver's eye, lights or engines. The eye is calculated, see 8.6.
- Oddity of the original data: UTS1 and UTS1+ have their point under the stern stored as 5 instead of 4. Any mines they carry therefore appear at point 3,
  the right missile mount. UTB, MTH1+, TTS+, TTB2, TTH, TTH+ and TTD lack point 4 too and fall back to 3; UTD falls back to 0.
- Bunkers always fire from point 0, although UTurret has two points.

### 8.4 Table: tanks - CONFIRMED (file data)

All tanks consist of one part without animation, so these are fixed in tank space (x right, y forward, z up). "-" = unused number.
Eye = the calculated inside camera position of 8.6.

| Tank | 0 | 1 | 2 | 3 | 4 | 5 | Eye | Radius |
|---|---|---|---|---|---|---|---|---|
| UTS1 | 1, 450, 116.5 | - | -218, 37.5, 173.5 | 214, 37.5, 173.5 | - | -0.5, -345, -173 | 0, 427.8, -76.4 | 633.4 |
| UTS1+ | 1, 450, 116.5 | - | -308, 103.5, 17.5 | 307, 103.5, 17.5 | - | -0.5, -345, -173 | 0, 427.8, -76.4 | 633.4 |
| UTS2 | 1, 382.5, 91 | - | -224, -67.5, 113.5 | 226, -67.5, 110.5 | -0.5, -427.5, -180.5 | - | 0, 451.8, -103.9 | 685.6 |
| UTB | 1, 510, 137.5 | - | -296, 40.5, 131.5 | 295, 40.5, 134.5 | - | - | 0, 494.8, -103.5 | 738.1 |
| UTB+ | 1, 510, 137.5 | - | -296, 40.5, 131.5 | 295, 40.5, 134.5 | -0.5, -427.5, -143 | - | 0, 494.8, -103.5 | 738.1 |
| UTH | -61.6, 472.5, 176.5 | 58.4, 472.5, 178 | -160.6, 82.5, 308.5 | 157.4, 82.5, 314.5 | 5.9, -502.5, -165.5 | - | 0, 474.4, -112.1 | 706.6 |
| UTD | 202, 292.5, 269.5 | - | - | - | - | -0.5, 712.5, 104.5 | 0, 529.2, -112.8 | 807.0 |
| MTS | 1, 315, 200.5 | - | -260, -52.5, 101.5 | 256, -52.5, 101.5 | -0.5, -285, -158 | - | 0, 472.2, -113.6 | 705.3 |
| MTB | -0.5, 540, 157 | - | -405.5, -90, 74.5 | 409, -90, 74.5 | -0.5, -615, -165.5 | - | 0, 625.6, -138.2 | 901.1 |
| MTH1 | -165.5, 420, 172 | 169, 420, 172 | -548, -15, -8 | 551.5, -15, -8 | -0.5, -397.5, -128 | - | 0, 543.3, -50.1 | 784.6 |
| MTH1+ | -165.5, 420, 172 | 169, 420, 172 | -548, -15, -8 | 551.5, -15, -8 | - | - | 0, 543.3, -50.1 | 784.6 |
| MTH2 | 52, -22.5, 307 | - | -458, -52.5, 22 | 469, -52.5, 22 | -0.5, -697.5, -248 | -15.5, 352.5, 164.5 | 0, 484.3, -213 | 889.2 |
| MTD | 70, 532.5, 182.5 | - | -320, 70.5, 263.5 | 316, 70.5, 263.5 | -0.5, -517.5, -158 | -66.5, 405, 190 | 0, 564.1, -117.8 | 836.6 |
| TTS | -2, 295.5, 143.5 | - | -266, -22.5, 104.5 | 265, -22.5, 104.5 | 4, -412.5, -120.5 | - | 0, 419.9, -102.7 | 642.2 |
| TTS+ | -2, 295.5, 143.5 | - | -266, -22.5, 104.5 | 265, -22.5, 104.5 | - | - | 0, 419.9, -102.7 | 642.2 |
| TTB1 | -0.5, 487.5, 142 | - | -83, -52.5, 269.5 | 79, -52.5, 269.5 | -0.5, -262.5, -173 | - | 0, 476.2, -124.2 | 690.5 |
| TTB2 | -0.5, 508.5, 157 | - | -380, -130.5, 68.5 | 376, -130.5, 65.5 | - | - | 0, 527.3, -99.8 | 757.2 |
| TTH | -74, 480, 202 | 76, 480, 202 | -83, -52.5, 329.5 | 79, -52.5, 329.5 | - | - | 0, 506.2, -114 | 734.4 |
| TTH+ | -74, 480, 202 | 76, 480, 202 | -83, -52.5, 329.5 | 79, -52.5, 329.5 | - | - | 0, 506.2, -129.3 | 734.4 |
| TTD | - | - | -83, -45, 337 | 79, -45, 337 | - | 4, 652.5, 119.5 | 0, 460.6, -99.5 | 680.6 |

The six truck types (Coupe, Cruiser, Freighter, Jeep, Transport, Truck) have no reference points.

### 8.5 Table: doors, bunkers, launchers - CONFIRMED (file data, calculated with 8.2)

Door i uses points 2i (inside) and 2i+1 (outside). Positions in section space; heading = direction inside to outside before the building's own bearing is added.
The points do not move when the door opens.

| Section | Door | Inside | Outside | Heading |
|---|---|---|---|---|
| UDepot-1 | 0 | -520.1, 177, -328.7 | -1539.1, 901.5, -328.7 | -54.6 |
| UDepot-2 | 0 | 440.2, 51.4, -328.7 | 1417.5, 831.1, -328.7 | 51.4 |
| MDepot | 0 | -15.2, 7.9, -19 | 0.7, -1554.1, -19 | 179.4 |
| TDepot-1 | 0 | -1271, -107.8, -928.7 | -1258.2, -1620.4, -928.7 | 179.5 |
| TDepot-1 | 1 | -53, -107.8, -928.7 | -40.2, -1620.4, -928.7 | 179.5 |
| TDepot-1 | 2 | 1208.5, -107.8, -928.7 | 1221.3, -1620.4, -928.7 | 179.5 |
| TDepot-2 | 0 | 1271, 107.8, -928.7 | 1258.2, 1620.4, -928.7 | -0.5 |
| TDepot-2 | 1 | 53, 107.8, -928.7 | 40.2, 1620.4, -928.7 | -0.5 |
| TDepot-2 | 2 | -1208.5, 107.8, -928.7 | -1221.3, 1620.4, -928.7 | -0.5 |
| USpaceship-1 | 0 | -864.3, 612.6, -699.1 | -2189.2, 1432.4, -699.1 | -58.3 |
| USpaceship-1 | 1 | -1373.6, -524.3, -686.7 | -2919.3, -118.4, -686.7 | -75.3 |
| USpaceship-2 | 0 | -1537.2, 468.2, -686.7 | -3141.8, 177.6, -686.7 | -100.3 |
| USpaceship-3 | 0 | 864.3, 612.6, -699.1 | 2189.2, 1432.4, -699.1 | 58.3 |
| USpaceship-3 | 1 | 1373.6, -524.3, -686.7 | 2919.3, -118.4, -686.7 | 75.3 |
| USpaceship-4 | 0 | 1537.2, 487, -686.7 | 3141.8, 177.6, -686.7 | 100.9 |
| MSpaceship-1 | 0 | -1302.9, 1502.2, -1361.7 | -3665, 1483.1, -1387.7 | -90.5 |
| MSpaceship-1 | 1 | -1302.9, -382.8, -1361.7 | -3665, -401.9, -1387.7 | -90.5 |
| MSpaceship-1 | 2 | -1302.9, -2202.8, -1361.7 | -3665, -2221.9, -1387.7 | -90.5 |
| MSpaceship-2 | 0 | 1302.9, 1502.2, -1361.7 | 3665, 1483.1, -1387.7 | 90.5 |
| MSpaceship-2 | 1 | 1302.9, -382.8, -1361.7 | 3665, -401.9, -1387.7 | 90.5 |
| MSpaceship-2 | 2 | 1302.9, -2202.8, -1361.7 | 3665, -2221.9, -1387.7 | 90.5 |
| TSpaceship-1 | 0 | 395.7, 642.4, -216.2 | 1953.8, 654.6, -216.2 | 89.5 |
| TSpaceship-1 | 1 | 395.7, -526.9, -216.2 | 1953.8, -514.6, -216.2 | 89.5 |
| TSpaceship-1 | 2 | 395.7, -1737.9, -216.2 | 1953.8, -1725.7, -216.2 | 89.5 |
| TSpaceship-2 | 0 | -394.3, 642.4, -216.2 | -1952.3, 654.6, -216.2 | -89.5 |
| TSpaceship-2 | 1 | -394.3, -526.9, -216.2 | -1952.3, -514.6, -216.2 | -89.5 |
| TSpaceship-2 | 2 | -394.3, -1737.9, -216.2 | -1952.3, -1725.7, -216.2 | -89.5 |

Bunkers and launchers at `Dir` = 0. `Dir` 0 to 1 is one full clockwise turn. The three columns are `Climb` 0, 0.5 and 1.

| Model | Point | Climb 0 | Climb 0.5 | Climb 1 |
|---|---|---|---|---|
| UTurret | 0 | -513, 647.1, 213 | -513, 699.3, 484.9 | -513, 637, 754.8 |
| UTurret | 1 | 507, 647.1, 213 | 507, 699.3, 484.9 | 507, 637, 754.8 |
| MTurret | 0 | -225, 805.2, 106.5 | -225, 772, 443.6 | -225, 865.7, 734 |
| TTurret | 0 | 0, 1157.2, 75 | 0, 1245.6, 382.1 | 0, 1252.9, 701.6 |
| ULauncher | 0 | -270, 636.7, 770.4 | -270, 341.3, 1738.4 | -270, -713.1, 2401.5 |
| ULauncher | 1 | 270, 636.7, 770.4 | 270, 341.3, 1738.4 | 270, -713.1, 2401.5 |
| MLauncher | 0 | 0, 867, 909.1 | 0, 536.3, 1602.5 | 0, -92.5, 1898.2 |
| TLauncher | 0 | 0, 1122.9, 1026.9 | 0, 365.9, 1925.8 | 0, -700.2, 2296.8 |

Drawn pitch of the gun part from Climb 0 to 1: UTurret -19.6 to +28 degrees, MTurret -13 to +30, TTurret -1 to +28, ULauncher -12 to +78, MLauncher +1 to +89, TLauncher -8 to +72.
The logical elevation of a bunker (2.5) is wider than what is drawn.

### 8.6 Inside camera - CONFIRMED (0x434f50, 0x4245f0, 0x423a70, 0x4244a0)

- Position: tank position + tank rotation applied to (0, 0.7 * largest y, smallest z + 50). That is low in the nose, below the gun.
- Bearing and pitch are the tank's; **roll is half the tank's roll**. Rigidly attached, no spring or delay; it uses the pose interpolated between ticks.
- Looking around with the hat: up to 45 degrees from straight ahead nothing changes. Beyond that the camera moves to tank centre + 0.5 * radius in the
  viewing direction, turned about the tank's own up axis, roll limited to 25 degrees either way.
- Aim correction, only when fully inside and a target is selected: the view is pitched up by atan((gun z - eye z) / (distance to target - target radius)), at
  most 5 degrees. It rises at 1.5 degrees per second and falls back at 0.5 degrees per second. Gun = point 0 for rockets and rail gun; for missiles point 2,
  but only if the target has working stealth equipment. This angle in radians is the p in the score of 1.8.
- Hit shake: an amplitude in degrees is added to bearing, pitch and roll, changes sign every tick and shrinks by 0.5 degrees per tick.
- The player starts in this view. (0x421ee0, 0x4226b0)

### 8.7 Outside camera - CONFIRMED (0x4245f0, 0x432290, 0x432490, 0x4267d0, 0x423a70)

E = inside eye, r = tank radius, p = tank pitch in radians.

- Take the direction d with the tank's bearing and pitch atan(p - 0.5236). Camera = E - 5 * r * d.
  In level flight that is **4.43 r behind and 2.32 r above E** (UTB: 3270 behind, 1710 above).
- Camera bearing = tank bearing, roll 0. Camera pitch = atan((E.z - camera z) / (horizontal distance + 5) + 0.3057), limited to 50 degrees either way;
  level flight gives 12.3 degrees down.
- Nothing checks for the ground: it can sink into a hill. Our engine raises it there, on purpose, and changes nothing where it is clear.
- Rigid as well: no spring, no delay. The roll of the tank is visible because the camera itself never rolls.
- Switching glides for 1 second: a blend value moves 0.1 per tick between 0 and 1; position, bearing (short way), pitch and roll are mixed linearly.
- The own tank is drawn only while the camera is farther than r from the tank's centre.
- Multiplayer only: after leaving a base a 4000 ms glide leads the view from the base to the tank. The distance shrinks linearly to 0, the camera
  looks at the eye point plus 10 degrees up, and it blends into the normal view during the second half. (0x424b70, 0x424a70)

### 8.8 Leaving a depot or transport - CONFIRMED (0x4166a0, 0x41a0c0, 0x41a190, 0x4352e0, 0x434e40, 0x437590, 0x430740, 0x416320, 0x4307c0, 0x4169e0, 0x41abc0)

1. **Request.** The tank takes the first free door in a living section, or queues at a random door in a living section (2.7).
2. **Placement, at once.** Still behind the closed door, the model origin is set exactly on the inside point (z too, no snapping to the ground), heading
   from the inside to the outside point, pitch and roll 0. It stays motionless. Several tanks queueing at one door stand in the same spot.
3. **Start.** When the tank is the door's user and the door is more than 0.993 open: 25 ticks after opening began.
4. **Run.** 14 ticks of 200 units (2000 units per second) straight ahead = 2800 units. Controls and weapons are dead. It makes no collision test of its
   own and does not hover; it is only lifted when the bottom of the hull would go below the ground. The outside point gives the direction only, it is not a stop.
5. **Release.** On the 15th tick (1500 ms) normal control begins, with a forward speed of 200 units per tick, and in the same tick the door is released and starts closing.
6. **Hover** then takes over as usual: the lowest hull points aim for 50 units above ground at 200 units per tick or more, rising to 400 at standstill:
   50 + 350 * (200 - speed) / 200.

One door serves a tank every 25 + 15 + 25 ticks plus up to 16 ticks until the queue is checked: 6.5 to 8.1 seconds.

**Groups with `Base=`.** The members start parked inside. When the group first gets an order other than "none" or "land", every member asks for a door in the same tick.
With no living door section the request is repeated every 16 ticks. So as many leave at once as there are free doors in living sections: UDepot 2,
MDepot 6, TDepot 6, every space transport 6. The rest follow in the rhythm above. Regenerated tanks leave the same way.

### 8.9 Landing - CONFIRMED (0x4354c0, 0x437590, 0x4307f0, 0x4168e0)

1. The tank asks for a door as in 8.8. Its goal heading is the door heading + 180 degrees.
2. It flies at throttle 0.5 to a point 5000 units from the inside point, on the outside of the door.
3. Within 1000 units of that point it brakes and turns, up to 5 degrees per tick, until it is within 5 degrees of the goal heading and its door is open.
4. Drive in: wanted speed 0.05 * distance to the inside point, limited to top speed; it rises by at most 20 units per tick each tick and falls at once. Sideways speed is
   multiplied by 0.85 per tick, bearing corrected by up to 0.3 degrees per tick, pitch and roll levelled by up to 0.5 degrees per tick.
5. Within 300 units (checked every 8 ticks) the door starts closing. Once it is closed the tank counts as parked.

### 8.10 Start height outside a base - CONFIRMED (0x435770, 0x434f50, 0x4302e0)

Applies to the player, wingmen and groups without Base. Take 8 points on the underside of the hull box (corners and middles of the edges, at the smallest z).
The tank is placed so that these are 400 units above the highest ground found below them, and its roll follows the sideways slope of the ground
(height and roll are worked out in three passes, each starting from the last).
400 is the hover height at standstill, so tanks do not drop or jump at the start. Sensors are passive at creation.
