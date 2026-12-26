# Weapons, projectiles, damage, energy and tank handling: specification

CONFIRMED = read directly in the original program (function address given). GUESS = inferred.
Unless a line says GUESS, everything below is CONFIRMED at the address named in the line or in its section heading.

## 0. Units

- Tick = 100 ms, 10 per second (0x433b50). At most 5 ticks are caught up at once. NOT 0.2 s.
- 64 game units = 1 m. The weapon tables use a coarser design unit U = 1024 game units = 16 m (0x4388d0, 0x439a60).
- Forward = (sin yaw * cos pitch, cos yaw * cos pitch, sin pitch); yaw grows to the right, pitch up is positive,
  positive roll puts the right side down (0x44a8c0, 0x44a920).
- Random numbers come from one shared generator, next = previous * 69069 + 17009 (32 bit).
- Conversions to integer round toward zero.

## 1. Weapons

### 1.1 Tables (data 0x4ec1a8 to 0x4ec327; read by 0x4388d0, 0x43a810, 0x41b960, 0x435de0)

Damage is in armour points (section 2). Speeds and distances are converted to metres.

Rail gun (energy is per barrel)

| type | damage | speed m/s | energy | reload ms | carried by |
|---|---|---|---|---|---|
| 0 | 13 | 960 | 12 | 300 | Sentinel; every weapons bunker |
| 1 | 23 | 1440 | 15 | 500 | Centurion, Chieftain x2, Chieftain XP x2 |
| 2 | 26 | 1440 | 9 | 400 | Charon, Throttler I x2, Throttler II x2 |
| 3 | 16 | 1120 | 10 | 300 | Sting, Talon, Claws, Fangs x2 |

HV rocket: damage 6 (types 0, 1) or 10 (type 2). Top speed 960 m/s, reached after 640 m. Starts at 240 m/s, constant
acceleration 675 m/s2 for 1.07 s. Reload 200 ms. No energy.

Missile (reload 1700 ms, no energy)

| type | damage | top speed m/s | start speed m/s | reached after m | turn radius m | carried by |
|---|---|---|---|---|---|---|
| 0 | 25 | 640 | 160 | 208 | 224 | Scout, Sentinel |
| 1 | 50 | 320 | 80 | 320 | 320 | Scout XR, Centurion, Chieftains, Torch |
| 2 | 25 | 480 | 120 | 208 | 224 | Strifer, Charon |
| 3 | 80 | 320 | 80 | 320 | 320 | Throttlers, Warden, Annihilator |
| 4 | 35 | 480 | 120 | 208 | 224 | Pike, Sting, Claws |
| 5 | 60 | 320 | 80 | 320 | 320 | Pike 2, Talon, Fangs |

Plasma (reload 1700 ms)

| type | damage | speed m/s | range m | lifetime ms | energy | carried by |
|---|---|---|---|---|---|---|
| 0 | 400 | 240 | 240 | 1000 | 240 | Torch |
| 1 | 160 | 320 | 400 | 1250 | 60 | Warden |
| 2 | 500 | 240 | 240 | 1000 | 300 | Annihilator |
| 3 | 300 | 240 | 240 | 1000 | 350 | Shredder |

Mine: damage 20 / 30 / 20 / 50 for types 0 / 1 / 2 / 3. Reload 800 ms.
Designator: reload 1700 ms and only one missile of yours in flight at a time.

Speed profile (0x4389d0): start speed u = a quarter of top speed V, but never less than the top speed of the fastest
vehicle that has appeared in the mission. Constant acceleration (V^2 - u^2) / (2 s) over the distance s in the table,
then constant V. Rail and plasma fly at constant speed. Gravity never acts on projectiles.

### 1.2 Firing (0x436f00, 0x435de0, 0x41b960)

- The trigger is tested once per tick, after movement. One "time of last shot" is shared by all weapons; the reload of the
  weapon now selected is measured from it. Switching weapon therefore does not avoid the wait.
- Barrels fired = min(barrels working, 2, floor(stored energy / energy per barrel)) for the rail gun; 1 for all others.
  With energy for one barrel only, a twin gun fires one barrel. With less, nothing happens.
- Two barrels fire as ONE hit of double damage, starting midway between the muzzles. The hit test is run along both barrel
  lines and either one counts.
- Single shots alternate between mount 0 and mount 1 (rockets, rail) or mounts 2 and 3 (missiles) using a shot counter.
- One round is used per rocket, missile or mine. On Easiest the player's own tank uses no rounds (energy is still paid).
- A shot (not a mine) whose path would be blocked within 16 m of the muzzle is not fired and costs nothing.
- When a weapon runs out or is destroyed, the first usable one is selected in the order rocket, rail, missile, plasma,
  designator, mine.
- There is NO random spread. The path is exactly the tank's yaw and pitch.

### 1.3 Hit rule for rail, rocket, missile and plasma (0x439a60, 0x439720)

The result is decided at the moment of firing, not in flight.

1. Build the path: a straight line 1600 m long (plasma: its range), or the missile path of 1.4.
2. Cut it at the first contact with terrain (sampled every 2000 units).
3. For every vehicle and building except the shooter, assume it keeps its current velocity in a straight line (position minus
   position one tick ago). Find the earliest time at which projectile and object meet. First the bounding sphere, then the
   real model shape. Friends are tested like enemies.
4. Store the target, impact time, plate (section 2.2) and one random byte. Damage is applied when the flight time ends.

Consequences: changing course after a rail bolt or rocket has been fired does not avoid it, and the drawn projectile is bent
to end on the target (0x43d6d0, 0x43eb70). Missiles behave differently, see 1.4.

Easiest only, for shots by the player's own tank at other federations: no shape test. A path passing within
(bounding radius + margin) of the centre hits, with margin = min(distance * 0.05236, 1.5 * bounding radius). 0.05236 rad is
3 degrees. Buildings get this only if their radius is below distance * 0.1047 (6 degrees).

### 1.4 Missile lock and flight (0x4265e0, 0x439a60, 0x438ad0, 0x43d6d0, 0x43eb70)

- Lock needs no time. The player's target is the best on-screen object that own-side sensors detect and that is within the
  tank's own sensor range. Score (low wins) = |horizontal offset| + |vertical offset| + distance/40960; vehicles get -0.5,
  other federations -100, the most recently hit enemy a further -1000. A manually chosen target beats all of them.
- Only enemy vehicles can be homed on. A vehicle with at least one working stealth unit cannot (0x435da0). No lock or
  such a target: the missile flies straight like a rocket, 1600 m.
- With a lock, the meeting point is worked out by repeated estimates (at most 9, stopping when the time changes by under
  50 ms), assuming the target keeps its velocity. The path is a circular arc of the table's turn radius, starting along the
  tank's nose, then a straight line to that point. There is no limit on the turn angle.
- There is no steering after launch. The missile explodes at the meeting point even if the target has turned away.
  Exception: the player's missiles on Easiest follow the target fully and never miss.
- Damage by distance d between the explosion and the target centre when it arrives, R = target bounding radius:
  factor = 2 - d / (1.2 R), kept between 0.15 and 1 (0x435900). So full damage out to 1.2 R, and never less than 15 %, however
  far off, because the message always goes to the vehicle chosen at launch. No other vehicle is hurt; there is no splash.

### 1.5 Plasma (0x43eb70, 0x43e6e0, 0x43a810)

- Direct hit: damage * (1 + ramp) / 2, where x = flight time / lifetime and ramp = 1 for x up to 0.5, then 2(1 - x), 0 beyond
  1. Full damage in the first half of the range, half damage at the very end. Buildings use the same rule.
- Passing damage: each time the shot's age crosses a multiple of 500 ms before impact, every vehicle except the shooter and
  the direct target is checked, friends included. With d = closest distance during that step, f = 1 - d / (R + 1800 units),
  1800 units = 28 m. If f > 0 the vehicle takes damage * f, multiplied by the direct-hit factor above and once more by the
  same kind of factor using the age at the previous check (normally 1).

### 1.6 Mines (0x43aff0, 0x43b300, 0x43b500)

- Dropped from mount 4. Falls from the lowest point of the dropping tank: height lost = 0.001962 * t^2 units, t in ms
  (61 m/s2), until it touches the ground. Touching a building while falling sets it off harmlessly.
- No arming delay. Goes off when any tank or civilian vehicle of a different federation comes within
  (its bounding radius + 2196 units, 34.3 m) at any point of its movement in that step.
- Only the vehicle that triggered it is hurt, with full table damage spread over all four plates (section 2.2). No splash.
- Goes off by itself, harmlessly, at 30 s. Mines never damage buildings.

### 1.7 Designator and long-range missile

- Aim point: straight ray along the tank's yaw and pitch, first terrain or building within 1600 m, terrain step 1500 units
  (0x436a90).
- Launcher: the working launcher of the same federation with the smallest |dx| + |dy| to the aim point (0x4294e0). If none, the
  request is dropped with a message. The launcher turns 25 degrees/s in both axes and fires when within 1 degree (0x415590,
  0x4150a0). No reload was found.
- While the missile hasn't left, the request is looked at again once a second (0x4290b0): with the launcher gone it passes to the
  nearest of the rest, which has to turn first; with none left, or its owner gone, it is dropped, the player being told as above.
- Path (0x43bae0): cruise height = the higher of launcher height and (ground at target + 1500 units), plus 15000 units, raised so
  that it is at least 5000 units above all ground on the way (sampled every 1000 units). Climb and descent sections average
  20 degrees or steeper and are at least 2000 units long horizontally. Targets nearer than 3000 units are pushed out to 4000.
- Flight time in ms = path length in units * 0.048828, so 320 m/s on average, capped at 65.5 s. Speed starts at a quarter of
  the final speed and rises over the first 20480 units of path (320 m) (0x43c2f0).
- Guidance, every 8 ticks (0x436c90, 0x429460, 0x43d4c0): the target point moves toward the present laser spot by at most 2400
  units (47 m/s). This holds only while the designator is selected and working and the spot is within 560 m of the first
  aim point. Otherwise the point drifts off diagonally by 2400 units in x and in y per step. A move is refused if the path to the
  new point would hit ground. The change is blended in proportion to distance flown.
- Effect at impact (0x4290b0, 0x43a810, 0x413d80): 1,000,000 damage, no falloff, no difficulty scaling, to every vehicle and
  every building part whose surface is within 5120 units (80 m), friend or enemy.
- Interception (0x429570): if the straight ground track enters the circle of 204800 units (3200 m) around any working
  sensor tower not belonging to the firing side, the missile is destroyed at the first crossing. If the launcher itself is
  inside, it is destroyed almost at once. The point is moved so that it is at least 15360 units of path (240 m) after launch
  and before impact.

### 1.8 Weapons bunker (0x415b80, 0x4158d0)

Rail type 0. Every 1.6 s it picks the nearest enemy vehicle within 960 m with a clear line over terrain; a vehicle with
working stealth only within 960 m / its stealth factor. Fires every 3 s if the barrel is within 8 degrees of the aim and
the target is more than 700 units away. Turns 25 degrees/s, elevation limited to +-50 degrees. It leads the target with a random
timing error of up to half the bolt's flight time either way. Damage 13 * 1.5 = 19.

## 2. Damage

### 2.1 Amount of one hit (0x43a810)

table damage -> plasma time factor (plasma) -> * 2 for a double barrel -> * 1.5 if the shooter is a building
-> * difficulty factor (section 5) -> round down. Mines and long-range missiles as in 1.6 and 1.7.
Then in the tank (0x435900): missile distance factor or plasma passing factor, rounded down.

Friendly fire: full damage, no difficulty factor. No damage to the player's whole side once the end-of-mission autopilot has
started (0x4263d0, 0x413d80, 0x435900).

### 2.2 Which plate (0x439a60, end)

Take the impact point relative to the target centre and its bearing from the target's nose, in fractions of a turn.

- Rail and rocket, one plate: front within 36 degrees of the nose, rear within 36 degrees of the tail, else right or left
  (108 degrees each).
- Missile and plasma, the two nearest plates. In the front or rear sector: that plate plus the side the impact is on. In a
  side sector: that side plus front or rear, whichever half the impact is in.
- Mine and long-range missile: all four.

Plate order in all data: front, right, rear, left.

### 2.3 Plates (0x41bbd0)

- Damage is divided equally among the plates hit. The FRONT plate loses only half of its share, so it is worth twice its
  listed points.
- If a plate falls to zero or below, the part it could not absorb passes to the equipment (for the front plate, measured after
  the halving). A hit on an already empty plate passes entirely (front: half).
- Any hit that leaves a plate at zero restarts that plate's 15 s repair delay. Other hits do not.

### 2.4 Equipment (0x41bbd0)

Passed-through points add up in one counter. Each time it reaches 30 (3 for civilian vehicles) that amount is taken off and one
item is drawn at random. Weights, counting only what is still present:

| item | weight | effect of being drawn |
|---|---|---|
| power plant | 1, or 0.3 if one or none is left | one lost |
| engine | 1, or 0.3 if one or none is left | one lost |
| sensor | 1 | one lost |
| stealth unit | 2 | one lost |
| rockets | 0.4 | all rounds lost |
| rail gun | 0.4 | one barrel lost |
| missiles | 1 | all lost |
| plasma cannon | 1 | lost |
| designator | 1 | one lost |
| mines | 1 | all lost |

All draws of one hit use the same random byte b: walk down the list in this order until the running weight exceeds
total * b / 254.9. With b = 255 nothing is lost.
The counter returns to zero when a plate finishes repairing and all four are at 95 % or more. Lost items never come back
in the field.

### 2.5 Death (0x41bbd0, 0x41c0d0)

Item count = plants + engines + sensors + stealth units + number of weapon kinds with anything left (a twin gun counts 1).
remaining % = 100 * (items left - min(1, counter/30)) / items at start.
The tank dies when remaining % < T + 0.07, where T is a whole number from 0 to 49 drawn at random for EACH tank when it appears.
So a tank dies when between 51 % and 100 % of its equipment is gone, 75 % on average. This is tested only on hits that pass
through a plate.

### 2.6 Effect of lost items

- Top speed = type speed * (0.5 + 0.5 p) * (0.4 + 0.6 e); p = share of plants left (with none left: 0.5 / number at start),
  e = share of engines left (0x434f50, 0x435900). With no engines the tank still moves at 40 %.
- Plants: energy production and capacity, section 3.
- Sensors: at zero the active sensor switches off and cannot be switched on (0x435900, 0x435d20). Losing one of two has no
  effect found.
- Stealth: while at least one unit works, detectability is divided by the stealth factor and missiles cannot lock on. At zero
  both are lost.
- Weapons: not selectable.

### 2.7 Repair (0x41b630)

- Only tanks with a repair cost in the table below. Each plate below maximum whose 15 s delay is over gains 2 energy units per
  second; all such plates repair together. Full plate = the listed cost, so seconds to full = cost / 2 and
  points/s = plate points * 2 / cost.
- Each plate being repaired uses 2 energy/s. Repair comes before charging. If production is lower than the need, the battery
  is drained; when empty, production is shared equally among the plates.
- Shown health = 0.4 * average plate fraction + 0.6 * equipment fraction (counter included) (0x41bfe0).

### 2.8 Buildings (0x413d80, 0x413f20)

- Each part has (building points / number of parts). Only the working part nearest the impact is hit (long-range missile: every
  part in range).
- Rail and rocket * 0.2. Missile * random 0.3 to 1.7. Plasma * 1. Mine 0.
- A part is destroyed when its damage exceeds its share. The whole building then collapses if (parts destroyed * weight of the
  FIRST part) >= 0.993, or, for depots and transports, if no working landing bay is left.
- Points / parts / first weight: sensor tower, bunker, command centre, launcher 200 / 1. Tank depots 1200 / 4 (Halon 6), weight 0,
  so only the landing-bay rule applies. Transports 800 / 4, 5, 4 parts, weight 0.444 US, 0.375 Halon, 0.4 Earth.
  Large bases by table row: 1050 / 8 (0.154), 1200 / 8 (0.4), 1200 / 4 (0.222), 1050 / 7 (0.6), 900 / 6 (0.4).
- Parts can be rebuilt after a time set per federation in the scenario (at least 1.5 s; negative = never) (0x4142a0).

### 2.9 No other damage

Only four routines deliver hits: projectile, plasma passing, mine, long-range missile (callers of 0x4304f0). So there is no
collision damage, no damage from terrain, and no damage from exploding vehicles. Civilian vehicles use the tank rules.

## 3. Energy (0x41b420, 0x41b630, 0x41b3e0)

- Net production per second = 0.1 * (plants * plant power - engines * engine use - stealth units * stealth use), using the
  ORIGINAL counts, then multiplied by plants left / plants at start (with none left: 0.5 / plants at start).
  Losing engines or stealth does not free any energy.
- Capacity = plant capacity * plants left (0.5 with none left). Stored energy is cut to it at once. A tank starts full.
- Consumers: rail, plasma, plate repair, and teleporting in multiplayer (empties the battery, 0x426260). Moving, climbing,
  sensors, missiles, rockets, mines and the designator cost nothing beyond the fixed deduction above.
- Empty battery: rail and plasma do not fire, repair slows to production. Movement is not affected.

### Vehicle table (data 0x4eb650, 0x4ebe28)

Plate = points per plate; cost = energy to repair one plate from zero (0 = no repair). Speed in units/tick; m/s = value * 10/64.
Rounds: R rocket, L rail barrels, M missile, P plasma, D designator, N mine, written as count:type.

| vehicle | speed | m/s | plate | cost | plants | engines | capacity | net/s | stealth factor | weapons |
|---|---|---|---|---|---|---|---|---|---|---|
| SMV Scout | 621 | 97.0 | 20 | 100 | 1 | 1 | 100 | 3.0 | 2.6 | R50:0 M10:0 D2 N10:0 |
| SMV Scout XR (2 sensors) | 425 | 66.4 | 20 | 100 | 1 | 1 | 200 | 23.0 | 2.6 | R100:0 M30:1 |
| MAV Sentinel | 364 | 56.9 | 46 | 140 | 1 | 1 | 100 | 10.0 | - | L1:0 M20:0 D1 N20:0 |
| MAV Centurion | 459 | 71.7 | 46 | 140 | 1 | 1 | 200 | 15.0 | - | L1:0 M40:1 |
| HMV Chieftain | 352 | 55.0 | 46 | 140 | 1 | 1 | 200 | 15.0 | - | L2:1 M60:1 |
| HMV Chieftain XP | 330 | 51.6 | 66 | 300 | 1 | 1 | 400 | 25.0 | - | L2:1 M60:1 |
| MDP Torch | 218 | 34.1 | 46 | 140 | 1 | 1 | 400 | 25.0 | - | M30:1 P1:0 |
| Strifer | 425 | 66.4 | 26 | 0 | 1 | 1 | 120 | 4.0 | 2.0 | R200:1 M20:2 D1 N30:1 |
| Charon | 425 | 66.4 | 53 | 0 | 1 | 1 | 120 | 6.0 | - | L1:2 M50:2 D1 N60:1 |
| Throttler Mk I | 347 | 54.2 | 53 | 0 | 1 | 1 | 120 | 6.0 | - | L2:2 M20:3 D1 N60:1 |
| Throttler Mk II | 341 | 53.3 | 33 | 160 | 2 | 2 | 240 | 18.0 | - | L2:2 M30:3 |
| Warden | 392 | 61.3 | 33 | 160 | 2 | 2 | 240 | 12.0 | - | R300:1 M20:3 P1:1 N60:1 |
| Annihilator | 235 | 36.7 | 53 | 0 | 3 | 2 | 360 | 37.0 | - | R300:1 M100:3 P1:2 N60:1 |
| SF 60 Pike | 498 | 77.8 | 13 | 70 | 1 | 1 | 135 | 7.0 | 2.3 | R150:2 M20:4 D1 N30:2 |
| SF 69 Pike 2 | 431 | 67.3 | 13 | 70 | 1 | 1 | 135 | 7.0 | 2.3 | R300:2 M20:5 D1 N5:3 |
| SF 42 Sting (2 sensors) | 476 | 74.4 | 13 | 70 | 1 | 1 | 135 | 7.0 | 2.3 | L1:3 M30:4 D1 N10:2 |
| BCC 110 Talon | 431 | 67.3 | 33 | 90 | 1 | 1 | 135 | 6.5 | - | L1:3 M30:5 |
| BCC 120 Claws | 369 | 57.7 | 33 | 90 | 1 | 1 | 135 | 9.0 | - | L1:3 M40:4 D1 N30:2 |
| HF 200 Fangs | 291 | 45.5 | 53 | 200 | 2 | 1 | 270 | 26.5 | - | L2:3 M30:5 N30:3 |
| D3 Shredder | 179 | 28.0 | 33 | 90 | 3 | 1 | 405 | 46.5 | - | R200:2 P1:3 |

Every tank has 1 sensor unless noted; those with a stealth factor have 1 stealth unit.
Civilian vehicles: plate 5, no repair, 1 plant, 1 engine, 1 sensor, 3 points per item. Speeds: Heli Coupe 448, Hover Cruiser 168,
Grav Freighter 196, Grav Jeep 280, Civil Transport 224, Grav Truck 212.
Own sensor range in m (0x490030, table 0x4f2160): Scout XR 2215, all other Earth tanks 1231, all Halon tanks 1477, Pike, Pike 2 and
Sting 1846, other US tanks 1108.

## 4. Handling (0x437590, one call per tick, order as listed)

V = current top speed in units/tick, a = 0.05 V.

1. Yaw += 0.218 rad * steer. Full steer = 125 degrees/s, whatever the speed or vehicle.
2. Roll (0x435e80): compare height above ground at the points one bounding radius to the right and left. e = (right - left) / (2 radii).
   If the mean of the two heights is above 300 units, blend from "level with the ground" to "level with the horizon", finished at
   1000 units. Roll per tick = (e + 0.436 * steer) / 8, limited to 3 degrees per tick and refreshed every second tick. Rate fades
   from 20 degrees of roll to zero at 25, the hard limit. So full steer banks 25 degrees into the turn.
3. Pitch: rate moves 45 % per tick toward 4 degrees * pitch input (40 degrees/s at full input). Fades from 40 degrees to zero at the hard limit 50.
4. Drag: all velocity * 0.978 (0.222 per second).
5. Thrust, unless fewer than 11 ticks have passed since appearing or colliding:
   forward velocity += a * throttle (+1, 0, -1) along the nose, including its vertical part; sideways += a * strafe along the
   tank's right axis. Full thrust = 0.5 V per second. Reverse is as strong as forward.
   Forward and reverse held together = brake: velocity * 0.89 per tick extra.
   With the slide key held, vertical velocity += a * climb input (pitch keys: nose-down key climbs; mouse: up climbs).
6. Speed cap on the 3D speed: if above V, scale to max(V, 0.9 * speed at start of tick). Below 0.05 V an extra * 0.978.
7. Hover (0x437350). Clearance c = 50 units, plus 350 * (1 - speed/200) below 200 units/tick: 400 units (6.25 m) at rest, 50 units
   (0.8 m) at 31 m/s and faster. It is measured at 8 points of the belly (corners and edge midpoints of the model box), turned
   with the tank. For each point and each look-ahead n = 1, 2, 4, 8, 16 ticks:
   need = -(point height after n ticks - c - ground there) / n.
   up = largest need. pull = 0.05 * mean of all needs, but not above 0. Vertical velocity += max(pull, up).
   With the slide key held the mean uses n = 1 only and has 3000 units (47 m) added, so nothing pulls down below 47 m.
   There is no fixed ceiling. The balance point under full climb, simulated from this rule on flat ground, is about 55 to 61 m.
8. Hopping over buildings (0x437160). Tanks do not collide with buildings; they are lifted over them. For the building with the
   greatest demand: H = its height, g = horizontal gap between the bounding circles, s = max(closing speed, 0.25 * horizontal speed),
   D = s * H / 150. Demand = H if g <= 0, else H * (D - g) / D. Looked for when g < (speed + 8a) * H / 150 + 18 * speed.
   If the demand above the ground 4 ticks ahead exceeds the tank's underside there, vertical velocity += a quarter of the shortfall.
   If vertical velocity passes 195 units/tick (30 m/s), the whole velocity is scaled down to that.
9. Auto-level, not with the slide key, only when moving above 4 units/tick: wanted pitch = angle of the steepest rise from the tank
   to the ground at 500, 1000, ... below 5000 units ahead in the direction of travel, times cos(travel direction - yaw), limited to
   50 degrees; 0 near a building. Each tick pitch moves toward it by 15 % * (1 - 0.9 k), k = max(1 - speed/(0.3 V), hold).
   hold = 1 until 3 s after the last pitch input above 0.4, falling to 0 at 7 s.
10. Position += velocity. Then firing, then vehicle collisions.

Vehicle collision (0x436770, 0x435ff0): only between vehicles, when the bounding spheres and then the 8x8x8 shape grids overlap.
Let n be the horizontal direction to the other one tick ago and w the closing speed along n. The tank gets -max(1.3 w, 30 units/tick)
along n, its height goes back to the previous tick, vertical velocity becomes 0, and thrust is off for the next 11 ticks. Each tank
does this for itself. Sound only, no damage (0x425ac0).

Mass: none. Vehicles differ only by top speed.

Map edge: no wall, warning or push-back was found in the step or in the player code. Beyond the map the ground repeats the height of
the outermost cell (0x432c30). GUESS that nothing elsewhere handles it.

### Player controls (0x4267d0, 0x425a10)

- Keyboard steer: a first value moves 15 % per tick toward the key (+-1) and drops to 0 on release; the steer moves 22 % per tick
  toward that value.
- Keyboard pitch: moves 28 % per tick toward the key, 0 at once on release.
- Mouse, cursor position x, y from 0 to 1: steer = 0.8 * (2x - 1) limited to +-0.5, so at most 62 degrees/s; pitch = 3 * (1 - 2y)
  limited to +-1. No smoothing.
- Slide key: steering becomes strafe, pitch becomes climb. No turning meanwhile.
- Joystick: dead zone 0.6 * setting, power curve by the sensitivity setting; steer smoothing 12 % per tick, 28 % when reversing,
  followed by the same 22 % stage; the pitch value is squared.

## 5. Difficulty (0 Easiest, 1 Easy, 2 Normal, 3 Hard, 4 Hardest)

All nine readers of the setting were checked. Damage and aim factors apply in single player only.

1. Damage factor (0x431e70, table 0x4dc880), only when shooter and victim are of different federations and one of them is the
   player's:

| level | 0 | 1 | 2 | 3 | 4 |
|---|---|---|---|---|---|
| A: tanks in no scenario vehicle group | 0.2 | 0.6 | 0.9 | 1.0 | 1.5 |
| B: other own-side vehicles and buildings | 0.8 | 1.0 | 1.0 | 1.0 | 1.2 |

   Damage received is multiplied by the factor; damage dealt is divided by it. Own-side bunkers, as shooters, use row A.
   Row A means a tank object whose group number is -1. That it covers exactly the player and the wingmen is a GUESS from the
   wingman-lost message at 0x41aab0.
2. Easiest: the player's own tank has unlimited rounds (0x421500), relaxed hits (1.3), missiles that never miss (1.4), and the
   sensor display shows every object in range (0x422b70).
3. Pilot skill shift: -5, -3, 0, +2, +5, added to the skill of enemy pilots and subtracted for the player's side.
   - skill >= 3: dodges missiles in the last 3 s before impact, unless it has working stealth (0x41abc0).
   - skill >= -3: weaves sideways for 4 s after a mine hit (0x41abc0).
   - skill >= -5: drops mines while fleeing, with the follower within 400 m (0x418cd0).
   - skill >= 0: drops mines in one more manoeuvre (0x419080), and leads the target with missiles that cannot lock (0x417af0).
4. Aim error (0x417af0): k = damage factor of that shooter against that target - 1 + 0.1 * unshifted skill, limited to +-1.
   Multiplier m = 1 - k for k >= 0, 1 + 1.5 |k| for k < 0. Error size = m * (3 * relative speed per tick + 0.01745 * distance).
   A random offset of up to that size, sideways and in height, is drawn every 32 ticks.

## 6. Check against the measurements

| measured | program | |
|---|---|---|
| rail about 950 m/s | 960 (type 0) | agrees for Sentinel and bunkers; US tanks 1120, others 1440 |
| rocket about 350 m/s, rising | 240 rising to 960 | agrees |
| missile about 325 m/s | 320 (types 1, 3, 5) | agrees |
| plasma 240 m/s, under 300 m | 240 m/s, 240 m | agrees (Warden: 320 m/s, 400 m) |
| drag 0.22/s | 0.222 | agrees |
| thrust 0.505 V/s | 0.5 | agrees |
| climb 0.406 V/s | 0.5 with key ramp and drag; simulated about 0.4 in the first second | agrees |
| settling 0.75/s | simulated 0.73 | agrees |
| Talon regains 1 % in 4.5 s | 4.5 s with one plate repairing | agrees |
| plate returns after 17 s | 15 s delay | the rest may be the time until it shows; GUESS |
| dies at 71 % lost | random per tank, 51 to 100 % | one sample of a random value |

## 7. Not determined

- Refuelling and repair after landing, and the landing autopilot constants (states 2 to 5 in 0x437590 give some of them).
- How the scenario sets pilot skill, and its range.
- Percentages of the score bonus for difficulty.
- Whether a second sensor does anything outside the damage and switch code.
