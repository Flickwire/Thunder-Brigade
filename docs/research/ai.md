# Computer pilots: specification

Every item is CONFIRMED (read directly, address given) unless it says GUESS. Rules are in our own words and maths.

## 0. Units, clocks, conventions

| Thing | Value | Where |
|---|---|---|
| Length | 64 game units (gu) = 1 m. One "range unit" below, written **U**, is 1024 gu = 16 m = one terrain cell | contact builder 0x41a440 |
| Simulation tick | **100 ms, not 200 ms**. The step function runs up to 5 ticks per frame, then drops the backlog | 0x433b50 |
| Game clock | milliseconds | 0x433b50 |
| Velocity | gu per tick (position minus previous position). gu/tick x 0.156 = m/s | 0x4327c0 |
| Heading | clockwise from map north: forward = (sin h, cos h), right = (cos h, -sin h) | 0x44a8c0, 0x44a920 |
| Pilot tick number | global tick + the tank's place in the object list, so pilots do not all think on the same tick | 0x433b50 |

Rates:

| What | Period |
|---|---|
| Pilot think step (steering, aiming, firing) | 4 ticks = 0.4 s. Controls hold in between, but the trigger is cleared every tick |
| Pilot state choice, contact list, sensor update, spotting, opportunity missile | 16 ticks = 1.6 s (state choice also at the first think after an order changes) |
| New random aim offset | 32 ticks = 3.2 s |
| Group update | 4 s (0x41eae0) |
| Team danger map | checked every 2 s, rebuilt only if the set of known enemy bunkers changed (0x4312a0) |
| Commander | one team every 2 s in rotation over 3 team slots, so each team every **6 s**; all three at mission start (0x45da60) |

There is no separate "reaction time" constant. Delay comes only from these periods.

Three layers: **commander (TOC)** gives a *command* to a **group**; the group picks a *group state* and gives each member an *order*; each **pilot** scores its *pilot states* and runs the best one.

Object kinds (field used all over the AI): 0 tank, 1 support vehicle, 2 vehicle that is passive (GUESS: "Inactive" vehicles), 4 armed bunker/turret, 5 base that tanks can land on. Object ids below 200 are vehicles, 200 to 699 installations, 700 means "none".

Weapon slots (order of the manual's keys): 0 HV rockets, 1 rail gun, 2 missiles, 3 plasma, 4 designator, 5 mines.

### Skill

`skill` = the scenario's AILevel, parsed as -10..10, default files use -8..3, mostly 0.

`adj` by difficulty: Easiest -5, Easy -3, Normal 0, Hard +2, Hardest +5. For pilots on the player's team the sign of `adj` is reversed. Below **s = skill + adj**. (0x417af0, 0x418cd0, 0x419080, 0x41abc0)

| Effect | Condition |
|---|---|
| Leads an unguided missile (see 3.3) | s >= 0 |
| Drops mines while backing away | s >= 0 |
| Drops mines while fleeing | s >= -5 |
| Weaves after hitting a mine | s >= -3 |
| Dodges incoming missiles | s >= 3 |
| Long paths avoid known enemy bunkers | skill >= -3 (no adj) (0x419c90, 0x42c1d0) |
| Leaves active sensors on all the time | skill <= -7 (no adj) |
| Aim error | continuous, see 3.3 |

## 1. Pilot (0x41abc0)

### 1.1 Orders

| No. | Order | Given by |
|---|---|---|
| 0 | Wait | group |
| 1 | Move to point | group |
| 2 | Fight | group |
| 3 | Fight, stay close to the group's objective | group |
| 4 | Land on pad N of a base | group |
| 6 | Attack this vehicle | player, map |
| 7 | Attack this building | player, map |
| 8 | Fly to / Sentry | player, map |
| 10 | Group fire | player |
| 11 | Cover leader | player |
| 12 | Cease fire | player |
| 13 | Fire at will (default for wingmen) | player |

Orders 5 and 9 were not seen in use. A wingman in the player's group whose order is 0 is switched to 13. (0x41abc0, text table used by 0x41a300)

### 1.2 Contact list (0x41a530, 0x41a440)

A pilot does not choose from everything it can see. It uses its **group's** target list (section 2.2). Each contact has: distance `u` in U (horizontal), bearing, `los` (terrain sight line clear), weight `w`.

- Orders 0, 1, 4: the list is empty, so the pilot cannot pick a fight.
- Orders 2, 3: all group targets, with the group's weights.
- Orders 6, 7: the ordered target first, w = 1, if alive and nearer than 92160 gu (1440 m; distance here is |dx|+|dy|+|dz| minus both radii). For order 7 this range limit is dropped once the pilot is already attacking that building. Then group targets within 75 U (1200 m).
- Order 8: group targets within 75 U.
- Orders 10 to 13: group targets whose distance from the **leader** is at most 102400 gu (1600 m).
- Order 10: the player's current target is added first with **w = 2**.
- Order 11: for vehicles, w is replaced by max(0, 2.3 - age/15 s), where age is the time since that vehicle last hit the leader.

`building mode` (true/false):
- Orders 2, 3: true if the list has at least one building **and** no vehicle with `los` nearer than 30 U (480 m).
- Order 10: true if the player's target is a building.
- Order 7: true if the ordered building is in the list and no contact on the group list is nearer than 30 U.
- Otherwise false.

If the target of order 6/7 is gone, or the pilot has no usable weapon for it, the order becomes 13 and a message plays ("Target destroyed / Returning to formation", "No weapons to attack ..."). For order 6 "no usable weapon" means none of slots 0 to 3.

### 1.3 State choice

Each state gives a score. Start with WAIT at **0.007**; a state wins only if its score is strictly higher than the best so far, tested in the order below. No random choice, no minimum time in a state. A state without a group is always WAIT.

`T(weights)` means: pick the contact with the largest value of the given expression; remember it as this state's target.

| State | Score | Handler |
|---|---|---|
| WAIT | 0.007 | |
| FOLLOW_LEADER (members 1..5, never the leader) | order 1: **1**. Orders 9+ or order 2 without building mode: **3** if there are no contacts or the order is Cease fire; otherwise **4 x clamp((D - 15360)/25600, 0, 1)**, D = distance to leader (gu, |dx|+|dy|+|dz| minus radii). Else 0 | 0x4198e0 |
| MOVETO | order 1 and leader: 1, else 0 | 0x419190 |
| STAY_CLOSE | order 3: 0.3 + (distance to objective centre - objective radius) x 1.17187e-5 (that is +1 per 85333 gu), else 0 | 0x419630 |
| WINGMAN_FLY_THERE | order 8: **2** until arrival, then 0.3 + distance to the point x 1.17187e-5 | 0x419470 |
| WINGMAN_APPROACH_TARGET | order 6 or 7: 0 if the first contact is the ordered target, else 2 | 0x419260 |
| ATTACK_BUILDING | building mode and contacts: **0.7**. Target = max over buildings of w - 0.02 u + (0.6 if los) | 0x417eb0 |
| CHARGE | not building mode: **w + 0.7** of the target. Target = max over vehicles of w + 0.7 - 0.05 u | 0x418940 |
| ESCAPE_BACKWARDS | not building mode, see 1.4 | 0x418e50 |
| ESCAPE | not building mode, see 1.4 | 0x418b50 |

What follows from the numbers: a wingman on Fire at will (w = 0.5 for spotted enemies) breaks off a fight to rejoin at about 23000 gu (360 m) from the leader; on Group fire (w = 2) at about 510 m; on Cover leader at up to 540 m for a fresh attacker, 310 m otherwise; Cease fire always follows.

### 1.4 The two escapes

Shields have four sections, 0..3. "Ratio" = current/maximum. A section can be knocked out for a time. (Section 0 being the front is a GUESS.)

ESCAPE_BACKWARDS, for each enemy **tank** contact (the player is skipped once flying home at mission end):
1. `demolisher` = I have no plasma cannon and that tank has one. Otherwise the contact needs `los`.
2. a = 1 - 0.05 u; must be >= 0 (within 320 m).
3. b = 1 - (2/pi) x |angle between the enemy's heading and the direction from it to me|; must be >= 0 (enemy faces me within 90 degrees).
4. value = w + 0.6 + min(a, b), plus 1 if `demolisher`.

Take the best. Score is that value if its `demolisher` flag is set, or if the lowest ratio of sections 1, 2, 3 is <= 0.3 (a knocked-out section counts as 0). Exception: if section 0 is knocked out while section 2 is not, score 0. Otherwise 0.

ESCAPE: target = max over enemy tanks with u <= 34 (544 m) of w + 0.75 - 0.05 u. No such tank: 0. Otherwise:
- **w + 0.75** if the lowest ratio among the working sections is <= 0.3 **and** the flight budget is not used up;
- **0.014** otherwise (only beats WAIT).

Flight budget: time spent in ESCAPE so far must be <= time spent in other states, and <= 150 ticks (15 s) in total. Neither counter is ever reset, so a pilot gets 15 s of fleeing in its life.

### 1.5 What each state does

Autopilot = path follower of section 1.7. "Sensors" = active (on) or passive (off).

| State | Start | Every think step | Sensors |
|---|---|---|---|
| WAIT | stop autopilot | controls neutral | off |
| FOLLOW_LEADER | aim for formation slot (1.6) | refresh slot every 16 ticks; if parked, brake; drop mines at pursuers (3.6) | off |
| MOVETO | autopilot to the point, arrival radius 6144 gu (96 m) | drop mines at pursuers. On arrival: order = 0, tell the group | off |
| STAY_CLOSE | autopilot to objective centre, x shifted by 7000 + 2000 x member index gu, radius 6144 | every 64 ticks recompute; drop mines at pursuers | off |
| WINGMAN_FLY_THERE | autopilot to point, radius 6144 | every 64 ticks: if nearer than 71680 gu (1120 m) announce "Destination reached" and become Sentry (sensors on; contacts now outrank flying). Drops mines only before that | off, then on |
| WINGMAN_APPROACH_TARGET | autopilot to the target's position, radius 6144 | every 128 ticks recompute; drop mines at pursuers | off |
| ATTACK_BUILDING | find firing position (1.8) | see 1.8 | off |
| CHARGE | stop autopilot | aim and fire (3); throttle below. No path finding, no terrain avoidance | **on** |
| ESCAPE_BACKWARDS | stop autopilot | aim and fire, throttle -1; every 16 ticks if s >= 0 and mines left: drop a mine | off |
| ESCAPE | stop autopilot | steer directly away from the enemy (aim at self + (self - enemy)), throttle +1, no shooting; if s >= -5, mines left and the enemy is within 25600 gu (400 m): drop a mine | off |

CHARGE throttle (0x418a00): predict both tanks 2000 ms ahead, d = predicted distance. Throttle = clamp( forward . ((d - 8192)/d x offset) / 3072, -1, 1). So the pilot tries to hold **128 m**, backs up when closer, and uses full throttle beyond 48 m of error. There is no circling or strafing in normal combat.

### 1.6 Formation (0x41a020, 0x4199b0)

V shape behind the leader. For member index i = 1..5, rank k = floor((i-1)/2) + 1: **3000 k gu back** and **3000 k gu to the side** (47 m per rank); odd i on the right, even i on the left.

- v = leader speed / 100 (gu/tick), m = min(distance to leader, distance to slot)/20480. If v < 1 **and** v + m < 1: park (stop autopilot, brake).
- Otherwise aim for the leader's position predicted T ahead plus the slot offset, T = clamp(100 x slot distance / own speed, 1500, 30000) ms, arrival radius 7 gu.
- The slot offset turns with the leader's current heading.

Leader: the player if in the group; otherwise the **slowest** member, also when the old leader dies (0x41ce20, 0x41cef0). Groups hold at most 6.

A speed factor of 0.8 is set for leaders with followers (0x4191c0), but nothing reads it.

### 1.7 Steering and path finding

**Aiming turn** (0x4177e0), N = think period in ticks (4), dh and dp = heading and pitch error in radians:
- turn = clamp(3.21101 x dh / N, -1, 1); a full turn input is 0.218 rad per tick, so this removes 70 % of the error over one think period.
- pitch = clamp(2.86479 x dp / N, -1, 1).

**Route** (0x42c240, 0x42c1d0, 0x42bfd0):
- Straight-line distance <= 40960 gu (640 m), or start and end within one cell of the 128 x 128 grid: no search, a single way point (the goal).
- Otherwise A* on a 128 x 128 grid with 8 neighbours, 1000 node steps per call (one call per think step), braking while it searches. Way points are fed to the follower up to 4 at a time, arrival radius = the diagonal of one terrain cell (about 1450 gu; a search cell is 2 x 2 terrain cells).
- Step cost = L x (1 + 3 c) + danger. L = 32 straight, 32 sqrt(2) diagonal. c = clamp((climb angle - 15 deg)/25 deg, 0, 1). Downhill costs L. Heuristic uses 32 per cell.
- danger (only skill >= -3) comes from the team danger map: each **known enemy bunker** adds 160 to its own cell and 160 x (1 - 0.7 d/61440) to each cell within d <= 61440 gu (960 m) that it can see (so 48 at the edge), capped at 255 (0x4312a0). The map is also re-read every 32 ticks: if it changed, the route is planned again.

**Follower** (0x42c520, 0x42cc10, 0x42c9d0, 0x42c8a0):
- Every 8 ticks, look up to 2 way points further ahead. Simulate the drive to the furthest one; accept it if every skipped way point is passed within 0.8 of its radius; else try one nearer.
- If the way point is within about 63 degrees of the nose: throttle 1, turn = 0.5 x clamp(predicted sideways miss / way point radius, -1, 1). Otherwise turn fully toward it and brake.
- If the tank gets further from the way point than when it started plus one radius, the way point list is cleared and refilled from the rest of the route.
- The only hill avoidance is the slope cost. There is no avoidance of moving tanks except below.

**A goal that shifts** (0x42bed0, 0x42c520) by less than a quarter of its distance is kept for later. It is taken up once the tank is within four times the shift, or when it reaches the old goal.

**Arrival** (0x42bc50, 0x41abc0, 0x434460): within the radius of the last way point the autopilot is switched off and all controls are let go. The tank **coasts**; it does not brake.

**Braking** (searching, way point off the nose, parked) is a throttle value of -10, which the handling code turns into velocity x 0.89 that tick in place of thrust; strafing still applies (0x42cc10, 0x437590).

**Collisions**:
- If it touched another tank less than 10 ticks ago and that tank has the higher id: strafe straight up at full input (0x41abc0).
- Only inside the **player's** group: if own speed > 100 gu/tick, compare with each member. If relative speed >= 100 gu/tick and they already overlap, or on present courses their closest approach is less than the sum of radii, strafe up and stop turning (0x41abc0). The look-ahead limit is 800 ticks (80 s), so in practice none; 800 ms may have been meant (GUESS).

### 1.8 Attacking a building (0x418100, 0x418750, 0x417f30)

Aim point: the origin of the building's first undamaged section, the point the section's model is placed by (0x4133e0, 0x413890). Weapon range, the sight line and the firing-position rays are all measured to it. If all sections are gone (the side has not seen it fall, 2.3), drive to the building's centre.

Weapon, first that fits: plasma if the point is within 0.8 x plasma range; designator if a friendly launcher can hit the point (range 92160 gu = 1440 m); plasma unless the target is a bunker; missiles (range 92160); plasma. Rockets and rail gun are never used on buildings. Nothing fits: report "no weapon". When every member reports this the group drops the command; a player's wingman announces it and returns to formation.

Firing position search:
- If already within weapon range with a clear sight line to the aim point: stop here.
- Outer limit R = max(current distance, building radius + 3072), at most the weapon range. Inner limit r0 = building radius; 64512 gu (1008 m) for a bunker (and if the pilot is nearer than that, R = 86016 gu, 1344 m, before the weapon range limit); at least 15360 with the designator. If r0 >= R, r0 = 0.
- Rays from the building: bearing toward the pilot, then +-18 degrees, +-36 ... to +-180. On each, distances r = 5120, 7120, 9120 ... up to R. Keep points whose ground lies less than 70 gu below the sight line.
- cost = (R - r) + r x |angle|; if under 3072, use 6144 - cost (forces a real move).
- Going through them in that order (minus before plus), a point replaces the best so far if its danger-map value is lower **or** its cost is lower (0x418623). So a nearer spot wins however dangerous it is, which may not have been meant. Points at r <= r0 count as danger 256. Stop early once the best is danger-free and angle x R exceeds its cost.
- Drive there, arrival radius 6144. The follower has no way points in the first think step, so it steers for one step before it can arrive (0x42c520), however near the goal is. On arrival the controls are let go; there is nothing to call at that point (0x418720 only runs when the state starts). At the next think step it brakes and aims, and if it's lined up but can't see, looks for another spot and sets off in the same step. As the best spot is often about 48 m closer, less than the arrival radius, this brings a pilot on bit by bit until it can see.
- Every 32 ticks, also on the way: if this spot is good, stop here. If it isn't, only a change of weapon starts a new search.

**The aimed section falls** (0x418750): a parked pilot judges its spot again on the next think step, measured to the new aim point, and drives to
another at once if it is no good. One that is still driving does so in the step after it arrives.

While parked: brake, aim with tolerance = building radius, no random error. Every 32 ticks check again. After **3 shots that hit no object** (or burst within 1024 gu of the muzzle, GUESS), or when the sight line is blocked, search again for a different spot. With the designator it stays put until 2 s after the called missile lands.

A blocked sight line only counts once the pilot faces the aim point (0x4177e0). **Missiles shot down by a satellite** don't count as misses, and the functions that tell a player about it are empty for computer pilots (table at 0x4dbf90). So they call for another, for as long as there is a launcher: the original never gives up either.

## 2. Group (0x41e480, 0x41cfd0, 0x41eae0)

### 2.1 Commands and group states

| No. | Command | Behaviour |
|---|---|---|
| 0 | Wait | WAIT, always, even when attacked |
| 1 | Land (nearest own base) | LAND. Done when all members are docked |
| 2 | FlyAlong(path) | FLY_ALONG. Starts at the path point nearest the leader, or the next one if the leader is already past it. Done at the last point |
| 3 | FlyTo(point) | same as 2 with one point |
| 4 | DestroyInstallation(list) | done when none is left that is alive or not yet known dead (2.3) |
| 5 | ProtectInstallation(list) | done when all are gone and seen to be (2.3) |
| 6 | LocateInstallation | stored but never acted on: the group just waits |
| 7 | DestroyGroup | done when the group is dead |
| 8 | ProtectGroup | done when the group is dead |
| 9 | LocateGroup | as 6 |
| 15 | Land(installation) | the named building is **not** stored: the nearest own base is used, orders are given once, and the command does not end while that base stands |
| 16 | FlyTo(installation) | point = the building's x + its radius, same y |

No shipped scenario uses the Locate commands.

Group state rules, checked every 4 s and on each command change. `attackers` and `targets`: see 2.2. "Fight back" is a per-group flag: on for groups with at least one tank, off for vehicle-only groups; plans can change it.

| Command | State |
|---|---|
| 1, 2, 3, 15, 16 | attackers present: FIGHT if fight back, else TAKE_COVER. Otherwise LAND or FLY_ALONG |
| 4, 7 | nearest target within limit: **FIGHT**. Else attackers present: FIGHT or TAKE_COVER as above. Else APPROACH. Limit 81920 gu (1280 m); for command 4: 122880 (1920 m) to enter, 184320 (2880 m) to stay. Command 4 is dropped if no member has a usable weapon |
| 5, 8 | FIGHT_STAY_CLOSE if already in it, or if there are any targets or attackers, or if the leader is within objective radius + 81920 gu. Else APPROACH |

| Group state | Orders to members |
|---|---|
| WAIT | 0 |
| FIGHT | 2 |
| FIGHT_STAY_CLOSE | 3 |
| FLY_ALONG | 1 with the current path point; the next point is issued when the **leader** arrives |
| APPROACH | 1 toward the objective. If the objective is within 30 U (480 m) and in sight: 0. Otherwise the point is the objective itself, pulled back toward the leader by 5 U and then 15 U as long as that spot still sees the objective. Repeated when the leader arrives, and every 4 s for commands 7 and 8 while any target member is known to the team |
| TAKE_COVER | 1 toward a hiding place, repeated every 4 s. Looks around the latest attacker at bearings within +-90 degrees of the leader's side (18 degree steps), distances 7168 to distance + 30720 gu in steps of 4000, for ground hidden by more than the leader's height; picks the one nearest the leader. Fallback: 40960 gu away, 45 degrees off the line of retreat |
| LAND | order 4 for tanks within 20480 gu (320 m) of the base, else order 1 to the base. Support vehicles only drive there. Pads are given by the base (0x41cae0) |

Objective centre for a building list = average position, radius = the diagonal of the largest offsets from it on each axis. For a target group = its nearest member, where members the team currently knows count as 10 times nearer.

### 2.2 Target list (at most 10)

Two parts: `targets` (from the command) first, then `attackers`, newest first, in the remaining places.

| Source | Weight w |
|---|---|
| DestroyGroup: every member | 1 |
| DestroyInstallation: first 7 buildings | 1.5 for bunkers, else 1 |
| A **vehicle** damages the protected object; bunkers are ignored (0x4304f0, 0x41dcc0) | 1 |
| Protect commands, every 4 s: known enemies within objective radius R + 81920 gu | 1 - (distance - R)/81920. Existing entries lose 0.16 per update, are raised again to this value, and are removed below 0. At most 9 |
| `attackers` | 0.5 |

An enemy **tank**, and nothing else (not a bunker), becomes an attacker (0x41de40) when:
- it damages a member (0x41dca0), or
- it is within **15360 gu (240 m)** of any member at that member's 16-tick check. No sight line needed. Not done under order 3.

Attackers are forgotten **15 s** after the last such event, at the next 4 s update. The player is ignored, by all lists, once on the automatic flight home at mission end (player flag set in 0x4263d0).

So a group that is only travelling leaves the player alone unless hit or approached within 240 m.

Groups never split or merge.

### 2.3 What a side knows about buildings

Each building has, for each side, a "believed standing" flag (0x4142a0, 0x413f20). It is set or cleared to match the truth only while that side sees the building, checked every 16 ticks and when a section dies. `Seen=1` sets it from the start for both other sides (0x420670). So a building that falls out of sight stays standing for that side:

- a group keeps it on its DestroyInstallation list; a dead one is dropped once the team sees it or the flag is clear. A ProtectInstallation list drops it only when seen dead (0x41e390);
- the commander keeps it in its attack task (0x49e4c0, 0x4a1280);
- a bunker stays on the danger map (0x4312a0).

Where the truth is used instead (0x413cb0, "any section standing"):

- **A player's order** to attack a building is taken without any check (0x41a260). The pilot drops it at its next state choice, saying the target is
  destroyed, once the building has truly fallen, seen or not (0x41a530). The map lists the order as "Attack building" until then.
- **A plan's command** names every building listed, fallen or not (0x49f3d0); the group's list then drops them by the rule above. So a building that
  fell unseen is still gone after. FlyTo(installation) does not look at all: it flies to where the building was (0x41cfd0).

### 2.4 Going into a base (order 4)

The group gives order 4 to a tank within 320 m that is neither leaving a base nor already on the way in (0x41cae0). The tank takes a door at once (the
first free one in a standing section, else a place in the line at a random one, 0x4166a0) and its order becomes 0. From then on no order, fight or dodge
touches it until it is inside (0x437590, 0x41abc0); a new order only brings it out again.

Positions and speeds of the run are in world.md 8.9 (0x437590). To the point 78 m out from the door it steers as the path follower does, at throttle
0.5, braking while the point is off the nose; arrival is within 16 m. It then brakes (and overshoots at speed) and turns until it faces the door within
5 degrees and the door is open; then it is run straight in from wherever it is. The door starts closing within 5 m, and once shut the tank is parked.

## 3. Shooting

### 3.1 Vehicle targets: weapon (0x4176e0)

First that has ammunition and whose range fits: plasma (0.8 x its range: 192 m or 320 m by type), HV rockets (30720 gu = 480 m), rail gun (480 m), missiles (102400 gu = 1600 m). None: hold fire.

### 3.2 Ammunition and energy

Computer pilots use the same weapon code as the player: ammunition is limited, rail gun and plasma draw energy, reload times apply (0x436f00, 0x435de0). The "unlimited ammo" switch of the Easiest level is tested for the player only. They refill by landing. The commander sends them home indirectly: a group with no useful weapon has strength 0, can only be Idle, and Idle means Land.

### 3.3 Aim and fire (0x417af0, 0x4177e0)

Accuracy factor K by difficulty (0x431e70):

| | Easiest | Easy | Normal | Hard | Hardest |
|---|---|---|---|---|---|
| friendly side is the player or a wingman | 0.2 | 0.6 | 0.9 | 1 | 1.5 |
| friendly side is another allied unit | 0.8 | 1 | 1 | 1 | 1.2 |

Enemy shooting at the player's team: K from the table. Player's team shooting: 1/K. Others: 1. The same factor multiplies **damage** (0x43a810).

- x = clamp(K - 1 + 0.1 x skill, -1, 1)
- E = 1 - x if x >= 0, else 1 + 1.5 |x|. (E: 0 perfect, 1 normal, 2.5 worst.)
- Error size **R = E x (0.0174533 x distance + 3 x |target velocity - own velocity|)**, that is 1 degree plus 3 ticks of relative motion.
- Two random numbers in [-1, 1], renewed every 32 ticks. The first times R shifts the aim point sideways along the map axis (x or y) with the **smaller** offset to the target; the second times R shifts it in height.
- **Lead: none** for rockets, rail gun and plasma: they aim at the present position. Only for missiles against a target that missiles cannot home on, and s >= 0: aim at the position after the missile's flight time.

Fire when all hold:
1. the point straight ahead at the target's distance is within (target radius + R) of the aim point;
2. clear sight line to the target;
3. at least **3.5 s** since one of its own shots hit a team mate (0x41aba0).

There is no burst or pause logic: it fires at each think step the weapon allows.

### 3.4 Missiles

- Fired as slot 2 in CHARGE, they carry **no lock** and fly straight.
- **Opportunity shot** (0x41abc0), every 16 ticks, the only guided use: it did not fire this step; has **more than 6** missiles; order is not Cease fire; not in WAIT unless the group fights back. Any enemy object within 40960 gu (640 m), within **30 degrees** of the nose, that can be homed on, with a clear sight line. This works in every state, also while travelling or waiting. It takes the first one its search of the area comes across, not the nearest (ours takes the nearest). The search also covers a second kind of object besides vehicles; which one is not known.

### 3.5 Dodging

- Missile: s >= 3 (at skill 0 only on Hardest for enemies, as the manual says), from 3 s before the expected impact, unless the tank is one missiles cannot home on. Only acts in think steps where it is **not aiming**, so never during CHARGE. Strafe full right or left, switching every 64 ticks. In the first 32 of each 128 ticks also climb by strafing up; otherwise full throttle and full turn, switching side every 32 ticks.
- Mine: s >= -3, for 4 s after a mine hit it: strafe full right or left, switching every 64 ticks. This replaces missile dodging.

### 3.6 Mines at pursuers (0x417570)

Every 16 ticks while travelling, if not firing: a group target within 25600 gu (400 m), whose velocity toward me and my velocity away from it are both >= 150 gu/tick along the line between us.

## 4. Commander (TOC), main routine 0x4a1280

**The 1998 game writes every decision of its commanders to `tbrigade.log`**: tasks made and dropped, who is assigned to what, plan steps, group states and
take-offs. The first update of all 37 missions was compared line by line with ours. All but four of about 380 assignments are the same, in nearly the
same order; three of the four are swaps between equal groups, and one (Terenor Recon, TGroup11) is not explained. Things that log or a second reading put right:

- Everything is gone through **backwards**: groups and buildings that come last in the mission file come first.
- At the first update no sensor has looked yet, so only what a side gives away (Disclose...) is known, groups inside a base included.
- A group with `Base=` starts inside it even if it also has coordinates (25 missions).
- A plan for a named group that isn't in play yet is only added when that group appears.
- Scores are compared at full precision with a best kept as a 32-bit float, so which of several equals wins depends on rounding. Travel times are rounded to the nearest second.
- A building that joins an attack, or starts one, brings along all enemy buildings within 100000 gu that no attack has yet, **known or not**.
- Orders are given once, when a group comes to a task or the task's buildings are added to. Until then it carries on with what it was doing.
- A plan keeps its place when it is interrupted: the next group takes up the step it was at. When it has run through once its named group is let go, even if it repeats: then any group may take it, or nobody if it was a FixedGroup.
- A plan makes its group fight back unless it says FightBack(0), trucks too.
- The player's share also counts the Fly Around task and every live plan, at 1 each, before it is scaled down.
- Idle and Fly Around are scored by vehicles, not groups. An attack counts the player's group in full.
- The strength type with launcher support is never used, so designators count for nothing.

A team has one only if its scenario section has #TOC.

### 4.1 Tendencies and defaults (0x4939c0, key table 0x4f3010)

| Key | Default | Key | Default |
|---|---|---|---|
| Idle | 1 | Vengeance | 2 |
| Patrol | 5 | Target | 1 |
| Recon | 3 | AttackVehicles | 1 |
| DefensiveAttackTanks | 6 | AttackPlayerOverpower | 130 (%) |
| OffensiveAttackTanks | 5 | AttackCpuOverpower | 130 (%) |
| AttackBuildings | 5 | | |

### 4.2 Tasks

Each task has: weight W, position P, need N (1 / strength wanted), cap C, distance factor Q, strength type.

| Task | Created | W | N | C | Q | Strength type | Order given |
|---|---|---|---|---|---|---|---|
| Idle | start | Idle | | | | | Land |
| Fly Around (support vehicles only) | start | Idle | | | | | 4.5 |
| Patrol | start, one per cluster of own buildings: joined within 150000 gu (2344 m) of the cluster centre, at most 16 | Patrol | 1/(1 + 600 (n/3 + 5e-6 x diagonal of the cluster)) | 2 | 0.9 | tanks | 4.5 |
| Locate (group) | an attack task ends because the group went out of sight and Recon > 0 | Recon | 1/(1 + enemy strength) | 1 | 1 | tanks | FlyTo the last known point |
| Attack (group) | the team sees any member of an enemy group | 4.3 | 1/(1 + enemy strength) | Overpower/100 (player's group: AttackPlayer..., else AttackCpu...) | 1 | tanks | DestroyGroup |
| Attack (buildings) | known living enemy building, not decorative; clusters within 100000 gu (1562 m), at most 16. If that team's installations regenerate, only buildings marked Target | AttackBuildings + 0.5 x Target per marked building | n/(1 + sum of the buildings' toughness value; GUESS: hit points) | 1.3 n | 1 | buildings | DestroyInstallation |
| Scripted plan | scenario | Importance | 0.0025 | 2 | 0 | tanks | its commands |

n = buildings in the task. Patrol tasks end when fewer than 4 buildings remain and none is a Target.

Attack (group) ends when the group is dead, or when it was not seen in this update **and nobody is assigned**. Groups already assigned keep chasing.

### 4.3 Weight of Attack (group) (0x49e8c0)

- Enemy group has no tank: W = AttackVehicles.
- Otherwise, with distances = larger + smaller/3 of |dx|, |dy|: d1 to the nearest own living building, d2 to the nearest own building marked Target.
  - f = min(1, d1/100000)
  - W = Defensive x (1 - f) + Offensive x f
  - if d2 < 100000: W += Target x (1 - d2/100000)
  - W += Vengeance x min(1, (ln(h + 1) + 2 a)/7). h = number of hits this enemy group has scored (0x49c7f0, called for the shooter's group from 0x4304f0); a = time since its last hit / 120 s, and 0 when that is over 120 s. So the term grows for two minutes after a hit and then drops. That looks like a slip in the original (GUESS); keep or fix it knowingly.
  - W += 0.5 x Target if a member is marked Target.

### 4.4 Group strength (0x49c810)

Sum over members. `sh` = shield sections (0..4) not hit within the repair delay, whatever is left of them, x shield value of the chassis. Weapon terms use the weapon tables.

| Slot | Against tanks | Against buildings (both types) |
|---|---|---|
| base | 500 + 0.6 sh | 0.3 sh |
| HV rockets | damage x min(count, 40) | |
| rail gun | damage x guns x energy supply / energy per shot | |
| missiles | 0.5 x damage x min(count, 10) | damage x count |
| plasma | | 10 x damage |
| designator | | +1000, only in the type "buildings with launcher support" |
| mines | 0.125 x damage x min(count, 10) | |

No tank weapon in the whole group: strength against tanks = 0. No missiles or plasma: strength against buildings = 0.

Travel time of a group: 0.1 / leader speed (gu/tick) seconds per gu.

### 4.5 What tasks tell their groups

- Patrol (0x49db00): if a visible enemy group's attack task is within 180000 gu (2812 m) of the patrol centre, send groups at it with DestroyGroup. Each group takes the target with the fewest tanks already sent, then the nearest; a target is full at more than 1.5 tanks per enemy. A group keeps its target as long as no other group is on it. Otherwise, when a group has nothing to do: pick a random cluster building (50 % of the time only among Target buildings, if any) and FlyTo a random point within +-50000 gu (781 m) of it on each axis.
- Fly Around (0x49d310): needs 2 or more own buildings. Each group waits 10 s after arriving, then goes to a random other own building (skipping destroyed ones if two or more stand).

### 4.6 Score of a task

G = groups on the task, plus **always the player's group** if the team has it (its strength times `share`). For each group g:

- t = max(15, floor(Q x (|dx| + |dy|) x travel time per gu)) seconds, from the leader to P
- c = max(0.15, strength x N x (0.75 + max(0, 125 - t)/480))

With n = number of groups in G, S = sum of c:

**score = W x max(0, min(S, C) - 0.1 (n - 1) + 2 n / (sum of t) + 10 / (smallest t))**; 0 if S = 0. (0x49cfb0)

Exceptions:
- Attack (group): S is first replaced by 0.25 S + 0.75 x (tanks in G / tanks in the enemy group) (0x49ebb0).
- Idle: 0.1 x W x groups on it. Fly Around: 0.2 x W x groups on it.
- Plan with a named group: 3 if that group is on it, else 0. W is not used.

`share`: q = max(5000, Q x (|dx| + |dy|)) from the player's group to P; share = max(0, (100000 - q)/95000). If all shares add up to more than 1, scale them to 1. Purpose: allies do not pile onto what the player is already near.

### 4.7 Matching groups to tasks (0x4a0bc0, 0x4a0b10)

Repeat up to **20 times per update**:
1. Over all active tasks and allowed groups, find the single move (group leaves its task, joins another) with the largest change in total score.
2. If the total change is above **0.05**, do it.
3. If not, look for the best group to refill the task that just lost one, add its change, and go on in a chain (each group moves once) until the sum passes 0.05; then do all moves at once. If no move is left, stop for this update.

A group that is given a new task starts it afresh. A group whose present task is no longer allowed goes to Idle.

Allowed (0x49c700), in this order:
- the group has a tank but its strength in the task's type is 0: no;
- plan with a named group: only that group;
- plan whose DefaultGroup is dead: any group that passes the rules below. Whose FixedGroup is dead: nobody;
- W < Idle tendency: no (so Idle is also a threshold);
- Fly Around takes only vehicle-only groups; those take nothing else;
- a group reserved by plans may take another task only if W is above the highest Importance of its plans. Shipped plans use 10, so reserved groups stay reserved.

When DefaultGroup/FixedGroup's plan ends for good, the reservation is lifted.

### 4.8 Plans (0x4a0160, 0x49f290, 0x49f3d0)

Entry in #TOC: Trigger, Plan, Importance (0..10), optional DefaultGroup or FixedGroup.

`IsFinished(plan)` is true when **any** entry running that plan, in any team, has got to the end of it (0x49b940; the name may end in `*`). The mark is set at the end of every pass, repeating plans included, and is not cleared (0x49f3d0). Only scripted tasks are ever marked.

A plan that has **no group**, trigger `Default` and exactly **one** command DestroyInstallation or DestroyGroup is turned into a normal Attack task with W = Importance (it can then hold several groups). Every other plan is a scripted task for one group. Such a task is named "Attack ..." and not after the plan (0x4a0160, 0x49e700), and is never marked, so neither IsFinished nor IsExecuting of the plan's name is ever true of it. No shipped mission asks about one.

Active only while its trigger is true. Trigger types: Disposable = true once, stays true, plan runs once. Permanent = stays true, plan repeats. Dynamic = checked each time, repeats. DynamicDisposable = checked each time, dead after it turns false, runs once. DynamicRamp = true only at the moment it turns true.

At each commander update, the next command is given when the group's command has ended (command 0) and any wait is over:

| Plan command | Meaning |
|---|---|
| Wait(n) | wait n seconds; no number: 24 hours |
| Wait(trigger) | wait until that trigger is true |
| Land, FlyAlong, FlyTo, Destroy..., Protect... | as in 2.1 |
| Destroy/Protect/LocatePlanGroup(plan) | acts on the group now running that plan, in any team |
| FightBack(0 or 1) | sets the flag for the **following** commands. Plans start with 1. "(not fight back)" is only the log text for 0: when attacked, take cover instead of fighting |
| Repeat | go back to the first command |

A command whose target does not exist is skipped at once. After the last command: runs-once plans are finished for good; others begin again on the next update if the trigger is true.

During Wait a group does not defend itself (group WAIT), apart from opportunity missiles.

## 5. Wingmen

- Formation commands go to every member of the player's group whose order is 0 or 9+. Members with a map order (6, 7, 8) ignore them. None left: "There are no wingmen in formation" (0x425310, 0x41a230).
- Map click (0x41a260): vehicle: order 6; building: order 7; ground: order 8; the player's arrow: order 13 (return).
- Behaviour is fully given by the scores in 1.3:

| Order | Effect |
|---|---|
| Fire at will | group targets at their own weights; leash about 360 m from the leader |
| Group fire | the player's target at weight 2, others still possible; leash about 510 m; attacks a building if the player targets one |
| Cover leader | weight up to 2.3 for whoever hit the leader, fading over 34 s; others only when very near |
| Cease fire | always follow. No opportunity missiles. Still drops mines at pursuers |
| Attack | approach until within 1440 m, then CHARGE or ATTACK_BUILDING |
| Fly to | passive sensors, no fighting (score 2 beats a spotted enemy's 1.2; a fresh low-shield escape can still win), mines at pursuers |
| Sentry | active sensors, fights group targets within 1200 m, drifts back to the point |

- Wingmen learn of enemies only through the group list (damage, or an enemy tank within 240 m of any member, or the player's target with Group fire).
- The player's group is never commanded by the TOC.

## 6. Open points

- Which shield section is front/left/right/rear.
- Meaning of object kind 2.
- How the team decides an enemy is "known" (sensors, stealth, memory time) was only used here, not studied (0x4336f0, 0x433180).
- Nothing was checked by running the game; all of this comes from reading the program.
