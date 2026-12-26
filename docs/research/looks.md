# Looks and sounds of weapons, explosions, shadows: specification

CONFIRMED = read directly in the original program or its data (function address given). GUESS = inferred.
Unless a line says GUESS, everything below is CONFIRMED at the address named in the line or in its section heading.

## 0. Units and the short version

- 64 units = 1 m, 1 cell = 1024 units, 1 tick = 100 ms. x east, y north, z up. Times in ms.
- Models: x right, y forward, z up. "Half-size" of a picture = half the width of its square, in units.
- Every flying shot leaves a chain of textured strips along its path: a short orange flame at the front, white smoke behind.
  Rail gun and rocket show ONLY this chain. A missile has the chain plus a small model. Plasma is a row of blue balls. A mine is a model.
- Rail and rocket hits show nothing at all: sound only. Missile hits, mines, dying tanks and buildings have an animated picture.
- There is no muzzle flash, debris, wreck of a tank, dust, spray, engine glow or laser beam. Proof by counting: moving pictures are drawn from 2
  places only (0x431850 explosions, 0x43eb70 plasma), models from 8 places (0x403d90), explosions are created from 7 places (0x431b40).
- Nothing is additive. All see-through things use ordinary mixing: result = colour * opacity + background * (1 - opacity).

## 1. See-through and animated materials of models (0x402890, 0x403200, 0x401aa0, 0x4a4e2e, 0x4a4ca9)

A material record is 18 bytes:

| Offset | Type | Meaning |
|---|---|---|
| 0, 2 | u16 | width, height |
| 4 | u16 | bit 0: not lit. The other bits / 2 = kind: 0 solid, 2 mixed with the background |
| 6 | u16 | number of frames N |
| 8 | u16 | first texture reference; frame f uses reference first + f |
| 10 | u16 | folding of the channel value, as in world.md 8.2 (value / 2: 0 stop, 1 repeat, 2 back and forth) |
| 12 | u16 | channel number |
| 14 | f32 | length L of the channel range |

- Frame = round(value / L * (N - 1)). Value 0 gives frame 0.
- Kind 2: the lowest byte of each 8-byte palette entry is the TRANSPARENCY in 32nds: 0 = solid, 32 = invisible. Such faces are drawn after the solid
  ones, hide nothing behind them, and get neither light nor haze.
- Faces with a lower detail level: a level record is u16 threshold, tree start, first face, face count (from offset 0x0e of the part). The highest level whose
  threshold is <= q is used, q = (depth - radius) / (half the picture size in pixels * focal factor) (0x401f50, 0x402260).

All models with special materials (data scan):

| Model | Material | Frames | Channel | Kind |
|---|---|---|---|---|
| RailgunShort | 8 x 40 | 32 | Toss1 | not lit, mixed |
| RailgunLong | 8 x 160 | 32 | Toss1 | not lit, mixed |
| RailgunComplex | 16 x 160 | 32 | Toss1 | not lit, mixed |
| RailgunComplex | 32 x 32 (second) | 32 | Toss2 | not lit, mixed |
| MH1 | 16 x 82 flame | 3, L = 0.2 | Fire | not lit, mixed. The program never sets `Fire`, so always frame 0 |
| Coupe 4, Cruiser 7, Freighter 0 to 2, Jeep 0 and 1 | bluish glass | 1 | - | mixed, opacity 0.4 to 1 |

## 2. The trail chain: rail gun, HV rocket, missile (0x43d6d0, 0x43e220, 0x43ab00, 0x43ab80, 0x43eb70)

### 2.1 The three strip models

| Model | Shape | Length |
|---|---|---|
| RailgunShort | one upright rectangle in the y-z plane, z -100 to +100, seen from both sides | y 0 to 1000 |
| RailgunLong | the same | y 0 to 4000 |
| RailgunComplex | four rectangles from the centre line out to 100 units at 45, 135, 225 and 315 degrees (an X seen from behind), plus one 200 x 200 square across the path at y = 0 with the round puff (Toss2) | y 0 to 1000 |

Texture v runs along the path (0 at the start). In the Complex texture u = 1 is the centre line.

What the 32 frames show (looked at): the flame, colour about (240, 162, 91), enters at v = 0 and runs to v = 1 by frame 8 for Long, by frame 2 to 3 for Short and
Complex. Behind it grey smoke becomes a thin white line (about 210 grey, 40 to 60 units wide, opacity up to 0.75), which widens to the full 200 units and fades.
Frame 31 is empty. The flame is about 500 units long. The puff grows from frame 1, is largest and densest about frames 8 to 12, gone by frame 25.

### 2.2 Laying the chain

- The path is cut into pieces from the muzzle on, at most 50. Each piece starts where the last one ended. A piece that would pass the end of the path is
  not made, so up to 1000 units before the end stay empty. Paths under 2 units: none.
- Model for a piece, decided when it is laid out:
  1. RailgunComplex if its start is nearer than **10240 units** (10 cells) to the camera.
  2. else RailgunLong if it lies on the straight part (start >= end of the turning arc) and start + 4000 <= path length.
  3. else RailgunShort.
- Not stretched and not scaled. y axis along the chord from the piece's start to the path point at start + length.
- Roll: Complex 0. Short and Long are turned about the path so that the flat side faces the camera: the width runs along (path direction) x (camera - start of piece).
  The roll is fixed at the moment the shot reaches the piece and is not changed afterwards.

### 2.3 Timing of one piece

d = distance flown by the shot now, s = start of the piece, both along the path. **The number 4000 is used for all three models.**

| Phase | Value of Toss1 and Toss2 |
|---|---|
| d <= s | not drawn |
| 0 < d - s <= 4000 | p = 0.25 * (d - s) / 4000 |
| later | p = 0.25 + 0.75 * (now - time when the shot passed s + 4000) / D |
| p > 1 | piece gone |

- **D = 700 ms for rail gun and rocket, 2000 ms for missiles** (small and long-range).
- After the impact the clock of the chain runs F times faster: time = impact time + F * (now - impact time). F = 1 if 30 or fewer pieces were drawn in the
  last frame (all shots together), else 1 + (n - 30) / 30, at most 6 (0x433b50). The chain is removed when that clock passes impact + D.
- d follows the speed profile of combat.md 1.1.

### 2.4 Bending to a moving target (0x43eb70, 0x43e220)

- If the shot will hit something, u = how far the target has strayed from its predicted position (for missiles only the player's own on Easiest; other missiles never bend).
  A point at distance a on a path of length A is moved by u * a / A.
- Only pieces not yet reached are laid out again, at most once every (distance from the camera to the target in units / 102.4) ms and at the impact.
- If a moved piece would cross the ground, the previous shape is kept.

### 2.5 Two barrels

- The path runs from the midpoint of the muzzles. Every piece is drawn twice, shifted by + and - half the vector between muzzle 0 and muzzle 1.
  Both are parallel all the way, also at the target.
- A single shot starts at the muzzle it left. If the ground blocks the way from the muzzle (tested for both barrels of a twin shot), the start position stored with the shot is used instead.

### 2.6 When nothing is shown

If the nearest point of the straight line muzzle to target is 70 cells (71680 units) or more from the camera when the shot is made, no chain, model, sound or
missile explosion appears for it (0x43d6d0).

## 3. Models of missiles, mines, long-range missile

| Weapon | Table address | Models | Size y from, to |
|---|---|---|---|
| missile type 0 to 5 | 0x4ec228, 24 bytes each | TH1, TH2, MH1, MH2, UH1, UH2 | TH1 0 to 122, TH2 0 to 136, MH1 -495 to 186 (with flame), MH2 0 to 177, UH1 0 to 124, UH2 0 to 141 |
| mine type 0 to 3 | 0x4ec2b8, 8 bytes each | TM1, MM1, UM1, UM2 | about 150 to 185 wide, 37 to 68 high |
| long-range missile, side 0, 1, 2 | 0x4dcd40 | UR1, MR1, TR1 | 429, 515, 479 long |
| rail gun 0x4ec1a8, rocket 0x4ec1f8, plasma 0x4ec2d8 | | no model | |

- **Missile** (0x43eb70): origin at path point d + 500, so it flies at the tip of the flame. Nose along the path tangent there, roll 0, no spin, scale 1. Normal light and
  haze (only the MH1 flame is not lit). Gone at the impact.
- **Mine** (0x43aff0, 0x43b500): identity orientation (nose north, level), always. No spin, no tilt on slopes, no blinking. Height: falls by combat.md 1.6, then rests
  with its origin on the ground. Drawn within 51200 units (50 cells) of the camera.
- **Long-range missile** (0x43c2f0, 0x43c880): model origin at path point d + 500, looking at path point + 10, roll 0. The path itself is in combat.md 1.7. Chain as in section 2 with D = 2000 ms,
  up to 64 pieces at a time. Complex within 10240 units of the camera; Long on the climb and on the dive, if that part is longer than 12000 units
  and the next 4000 units stay inside it; else Short. Level flight uses Short throughout.
- Radar: missiles (kind 0x0f) and long-range missiles (kind 0x0c) are on the sensor display; rail, rocket, plasma and mines are not.

## 4. Plasma (0x43eb70 last part, 0x43d6d0)

Seven balls strung out along the straight line of the shot, all made of the `plasma` picture (19 frames), always facing the camera.

- age = ms since the shot, T = lifetime (combat.md 1.1: 1000, Warden 1250), x = age / T, dist = distance flown now.
- For s = 0, 0.15, 0.30, 0.45, 0.60, 0.75, 0.90:

| | |
|---|---|
| exists | from x = s on, while phase <= 1 |
| phase | (x - s) * f. f = random between 0.75 and 1.25, one value per ball, fixed for the shot |
| frame | phase * 19 (mixing as in 5.2) |
| position | muzzle + direction * dist * (0.2 + 0.8 * s) |
| half-size | 1800 * (1 - 0.7 * w), w = max(0, 1 - 2 s): 540, 918, 1296, 1674, 1800, 1800, 1800 |

- So all balls run forward with the shot, small ones near the gun, big ones ahead, and each flares up and dies in about one second.
- After the end of flight or a hit the balls glide on: dist keeps growing with time t' = min(t, 1000 ms), as if t' - t' * t' / 2000 ms had passed, so 500 ms more at most.
  Everything is gone when no ball is left, at the latest at x = 2.24. **No explosion at the hit.**
- Light: radius 3000, at 0.75 * dist, strength 1 up to x = 0.7, then 1.7 - x, 0 from 1.7 on. See section 6.
- Colour: bright white core, blue halo about (110, 120, 180), outermost (107, 127, 238).

## 5. Explosions (table 0x4dc790, 20 bytes each; 0x431b40, 0x431950, 0x431850)

### 5.1 The twelve kinds

Half-size is what the game passes. "x r" = times the radius of the vehicle model (world.md 8.4), already including the table factor.

| Kind | Picture | Trigger | Half-size | Light radius | Sound |
|---|---|---|---|---|---|
| misc | RExplosion | any tank or truck dies, except the player's (0x435d90); also a mine destroyed in the air more than 2000 above ground (800) | 2.6 r | 3.9 r | ExplEnemyTank3 |
| player | RExplosion | the player's tank dies (0x424fe0) | 2.6 r | 3.9 r | ExplPlayersTank4 |
| building | building_explosion | a section dies (0x413980) | 1.9 * longest box side of the intact model | 1.5 x half-size | ExplBuilding1 |
| regen | regen | a section returns (same size rule as building) | 1.9 * longest side | 1.5 x | Teleport |
| regen | regen | a tank teleports, multiplayer only: at the old and at the new place (0x426260, 0x42d230) | 2.0 r | 3.0 r | Teleport |
| mine | ground | mine goes off (0x43b500) | 800 | 1200 | ExplMine |
| hittarget | none | rail or rocket hits a vehicle or building | - | - | ExplHitTarget |
| hitground | none | rail or rocket ends less than 500 above the ground | - | - | ExplHitGround |
| (nothing) | none | rail or rocket ends higher | - | - | - |
| misstarget | RExplosion | missile that was fired AT a target explodes, hit or near miss (the name is misleading) | 1500 | 2250 | ExplMissTarget |
| missground | ground | missile without target ends less than 500 above the ground | 1500 | 2250 | ExplMissGround2 |
| missair | RExplosion | missile ends higher | 1500 | 2250 | ExplMissAir |
| missair | RExplosion | long-range missile shot down | 3000 | 4500 | ExplMissAir |
| surfmiss-center | building_explosion | long-range missile hits | 5120 | 15360 | ExplSSImpact |
| surfmiss-side | building_explosion | the same, 4 pieces at x +-3413, y +-3413, each on the ground, each delayed by its own random 0 to 250 ms | 4096 | none | - |

- Position: the point of the hit (moved along with the target, 2.4), the vehicle's origin, the mine's origin. Building: section x, y; height = ground + 0.2 * half-size.
- Not created farther than **133120 units** (130 cells) from the camera. Fixed in place, does not follow anything.
- Order of a building's death: the picture starts at once, the wreck replaces the model **750 ms** later (0x413ae0), in the thick of the fire.
- Water: no special effect. A hit on water is treated like any ground.

### 5.2 The pictures (`Header Block` of sprites.dat, 12 bytes each: f32 natural half-size, f32 seconds, i32 frames)

| No. | Name | Natural half-size | Duration | Frames | Per frame | Pixels |
|---|---|---|---|---|---|---|
| 0 | RExplosion | 1600 | 2.3 s | 40 | 57.5 ms | 100 |
| 1 | building_explosion | 1600 | 4.0 s | 32 | 125 ms | 226 |
| 2 | plasma | 1800 | 1.0 s | 19 | 52.6 ms | 150 |
| 3 | regen | 1800 | 3.2 s | 30 | 106.7 ms | 120 |
| 4 | ground | 1800 | 1.8 s | 21 | 85.7 ms | 150 |

- Drawing (0x4041a0, 0x405320): a square of half-width and half-height = half-size around the projected position, parallel to the screen, never rolled.
  The whole pixel square maps to it. No light, no haze.
- Time to frame: t = round(4 * frames * age / duration), at most 4 * frames - 1. Frame t / 4 is mixed with the next one in quarter steps (t mod 4) / 4; the last frame alone.
  Played once.
- Depth: the whole square is tested with one depth = depth of the centre minus half-size (at least 16). So ground and objects within half-size in front of the centre do not cut it.
- **Palette bytes are B, G, R, opacity** (0 to 32), not R, G, B (0x4a38ea). FORMATS.md is wrong here. The grey display pictures hide the mistake, but explosions would come out blue and plasma red.
- Columns run from the bottom up, like the display pictures. Check: the base of building_explosion is then 0.2 half-sizes below the centre, which is exactly ground level.

Visible part, as a fraction of the half-size (opacity above 1/4), and colours, mean over the picture:

| Picture | Early | Middle | Late |
|---|---|---|---|
| RExplosion | white, +-0.2 (frame 0); yellow-white, +-0.5 (5) | (248, 210, 136), +-0.55 (10); dark smoke with glowing core, +-0.6 (20) | faint grey smoke +-0.4 (30) |
| building_explosion | orange (217, 164, 87), x +-0.42, y -0.25 to +0.24 (4) | x +-0.55, y -0.29 to +0.36 (8) | black smoke, y -0.15 to +0.54 (24) |
| ground | white flash, x +-0.48, y -0.17 to +0.49 (2) | y -0.11 to +0.52 (5) | rising grey smoke (10 to 16) |
| regen | pale green-white star (195, 254, 225), x +-0.6, y +-0.4 | x +-0.75 | shrinks in the last 4 frames |

## 6. Light of explosions and shots (0x40b6f0, 0x40acf0, 0x40aa30, 0x40a710, 0x40bc40, 0x4aa102, 0x4a9f03)

- Ground brightness is a level 0 to 63 and above: colour = texture * (level + 1) / 64, each channel cut at 255. Daylight gives level A = round(63 * light percentage of the mission).
- A light with radius R adds 63 * strength * v to the level: v = 1 up to 0.5 R, falling in a straight line to 0 at R. Distance is 3D from the light to the
  ground point. The sum of all lights is limited to -A and +127. So an explosion doubles the brightness in full daylight, and is relatively much stronger at night. White light only.
- It is worked out at the grid points (every 1024 units) and interpolated.
- Strength over time for explosions: 1 - 1.5 * age / duration, so dark after two thirds of the picture.
- Models get it too (0x40ba50): each light within R adds a lamp with strength 0.5 * strength * distance / R (yes, growing with distance), from the direction of the light.
  Distance and direction are 3D from the light to the model's origin, one value for the whole model. Shadows (negative) are left out. This includes the headlights
  of other tanks: the light sits 7168 ahead with radius 7168, so a tank's own front is lit by it at full strength.
- **The sun and at most 3 lamps count.** First the player's headlight (7.2), if on and it reaches the model. Then the lights in the order of the list that the ground
  drawing builds each frame (0x40b3d0): only lights of strength above 0.5/63 whose square touches the view, sorted by the near edge of that square along the
  camera's heading, floor(depth - ceil(2 R + 3) / 2 + 1) with depth and R in cells; the older light first on a tie. Not the nearest to the camera or to the model.

Light on models (0x40ba50, 0x40b930, 0x402a80, 0x402260), a = A / 63, n = normal, k = direction in which the light travels:
brightness = 0.4 a + 0.39 a * (1 - n.k) for the sun, plus strength * (1 - n.k) for each lamp, at most 1. Sun travels along (-0.577, -0.577, -0.577) in the
axes of section 0, that is, it stands north-east at 35 degrees height.

- n is the face's normal as stored in 3dmodels.dat (first u16 of the face / 2 is its index among the vectors); it points out of the face. k is turned into each
  part's own space with the matrix that places the part.
- Checked in screenshots: the same side of a depot seen at the four compass headings is dim when it faces south or west, and full when it faces north or east.

## 7. Shadows and headlights (0x434480)

### 7.1 Shadow

- A soft round dark spot on the ground: a negative light. **Radius 1536 units (1.5 cells), full darkness inside 768, then a straight line to nothing at 1536.**
- Strength -0.5 * a. In full daylight the ground under a tank has half its brightness.
- Exactly below the vehicle's origin. **Height does not matter**: same size and darkness for a tank on the ground or 60 m up. Same for all types and headings.
- Who: all tanks and trucks **except the player's own**, also in the outside view. Buildings, mines, missiles: none. Buildings only flatten the ground.
- Fades with the distance c to the camera in the ground plane: full up to 17 cells, then (900 - c * c) / 611 with c in cells, nothing from 30 cells on.
- Only if a >= 0.51. No detail setting changes it.

### 7.2 Headlights

- Other tanks and trucks with ACTIVE sensors: light with radius 7168, full inside 0.8 of that, centred 7168 units ahead of the vehicle along its nose, height ignored,
  strength 1 - a. Fades with distance to the camera: full to 60 cells, 0 at 80 cells ((6400 - c * c) / 2800). Off when the strength is below 0.1, so in daylight nothing is seen. (0x434480, 0x435d20)
- The player with active sensors (0x4267d0, 0x40b3d0, 0x40adc0): ground level is raised to 63 in the middle of the view up to 400/32 = 12.5 cells ahead, falling to nothing at 25 cells.
  Width of the lit band: half the picture near the camera, growing to 0.9 at 12.5 cells, with soft edges of 0.17 of the picture width. Models get a lamp along the view direction (with
  pitch) of strength 0.5 * (1 - a) with the same fall-off, by the depth of the model's origin, with no side limit. There is no other lamp at the eye.
- No other glow, no dust, no spray.

## 8. Laser designator

- No beam, no spot, nothing in either view (no drawing code exists for it, see section 0). `LaserDot` belongs to the menus.
- What the player gets: sound WeapLaserSet when the request is fired (0x425fa0, 0x436f00), and the aiming mark changes (0x422b70, 0x44e220):

| State while the designator is selected | Mark |
|---|---|
| ready | `desig_frame`, frames 0 to 3 on top of each other |
| request sent, launcher still turning | all 5 frames and the text "--" |
| missile in flight | all 5 frames and the seconds left: remaining ms / 1000 cut to a whole number, plus 1 |

- Seen in the original at 640x480: the mark takes the crosshair's place (no crosshair besides) at the middle of the screen, in the outside view too.
  The sprites sit at their own offsets from there, in the grey of the instruments (the crosshair alone is red). The text is `NumHudFont`, same grey,
  its right end against (+70, -29), above the line of frame 4.
- The number beside the crosshair is 100 while the designator works, also just after firing and with a missile on its way. The rail gun and
  the plasma cannon show 100 when they can fire and 0 when they can't, nothing between (0x44d840, 0x435de0).
- Ready does not depend on a launcher: with none, firing only says "No missile launchers available". A destroyed designator is deselected
  like any weapon (0x435900), so it has no mark of its own.
- Sound WeapLaserCount2 (4.9 s) at the target starts 3710 ms before the impact; it is a countdown that ends with the hit. It is cut off if the missile is shot down.

## 9. Hits and death as seen by the player

- Hit: no flash, no coloured screen, no glow on armour, for nobody. Only the shake of world.md 8.6: amplitude 0.5 degrees for rail and rocket, 1.8 for missile, mine and long-range missile,
  none for plasma. A new hit takes the larger value. Random sign for each axis, sign flips on each tick, -0.5 degrees per tick: 1 tick or 4 ticks. (0x425c70, 0x423a70)
- A tank dies at the start of the next tick after the fatal hit: explosion, and the model disappears in the same frame. No wreck, no debris, no damage look before. (0x437590, 0x431d60)
- Death of the player's tank (0x424fe0, 0x4267d0):
  1. Engine sound stops. The model is gone.
  2. Inside view: the camera jumps to one model radius behind the tank's centre along its nose, keeping the tank's bearing, pitch and roll. Outside view: it stays where it is.
     From then on it does not move.
  3. `player` explosion at the tank. From the inside view one looks into it from 1 radius away.
  4. After the 26th tick (2500 ms passed) the mission ends as failed. No fade out in single player.
- Fade in (0x422b70, 0x44c500): at the start the picture and instruments come up from black, 15/256 per tick, 18 ticks. Messages are not dimmed. In multiplayer the same fade out and in is used on changing the view after death.

## 10. Sounds

### 10.1 Rules (0x40f8b0, 0x40fe80, 0x410180, 0x410080)

- Header in sound.dat, 27 bytes: u8 stereo, u8 16-bit, u8 loop, u32 frames, u32 rate, u32 60000, **i32 base volume in 1/100 dB at offset 15, f32 distance m at offset 19**, 4 bytes unknown. (The engine now reads the distance at 22, which gives nonsense.)
- Volume in dB of a sound in the world: base - 3 - 20 * log10(d / m) for d > m, else base - 3. Never cut off by distance, only below -100 dB.
- Behind the listener: up to 6 dB less. With angle w from the side axis (0 = exactly right or left, 90 = straight behind): -6 * w / 90.
- Balance: q = 0.125 + 0.75 * (angle from right through front or back to left) / 180. Balance in dB = 20 * log10(1/q - 1); positive makes the left quieter, negative the right.
  Exactly right: 17 dB. Front and back: 0.
- With 3D sound hardware the card does it, for 3 or 4 sounds, factor 1/d too, with Doppler effect; 1 unit = 1 cm there.
- The 10 loudest play, the rest are paused (loops) or dropped.
- Sounds without a place (own shots, HUD): base volume, centre.
- The player's own shots play without a place while the camera is within 5000 units of the tank (0x43d6d0, 0x43aff0).

### 10.2 List

m = distance of full volume. "path" = made only if the shot's line passes within 70 cells of the camera (2.6).

| Event | Sound | m | Start, stop, loop |
|---|---|---|---|
| rail, one barrel | WeapRail1 | 5000 | path |
| rail, two barrels | WeapRail2 | 5000 | path |
| rail, weapons bunker | WeapRail3 | 5000 | path |
| rocket | WeapHVR | 5000 | path |
| missile | WeapSmartM8 | 5000 | path |
| missile in flight | MissileFly01 | 10000 | path; loop, moves with the missile, ends at the impact |
| plasma | WeapPlasma2 | 10000 | path |
| mine dropped | WeapMineC | 1000 | within 20480 |
| long-range missile starts | WeapSurfMiss8 | 20000 | always |
| long-range missile in flight | MissileFly01 | 10000 | always; loop |
| long-range missile, last 3.7 s | WeapLaserCount2 | 25000 | always |
| explosions and hits | see 5.1 | 5000, ExplSSImpact 25000 | within 133120 |
| own engine | see below | - | loop |
| turret, launcher turning | MoveTurret09L (U), 08L (M), 06L (T) | 9000 | loop; start below 35840, stop above 40960. Volume -30 dB + 30 dB * turning speed / 2.5 degrees per tick (at most 0 dB); when turning stops it sinks 2 dB per tick and ends at -30 dB (0x4150a0) |
| depot door moving | MoveTurret06L | 9000 | loop; start below 51200, ends with the movement (0x4163e0) |
| Earth sensor tower | MoveRadarLoop | 2000 | loop; start below 40960, stop above 46080 (0x4148e0) |
| vehicles collide | Collis01 if w > 0.35, Collis02 if w > 0.1, else Collis03 | 5000 | w = closing speed / 600 units per tick, at most 1. Volume 15 * (w - 1) dB; others' crashes 10 dB less, only within 20480 and in front of the camera (0x425ac0, 0x436770) |
| designator fired | WeapLaserSet | - | no place (0x425fa0) |
| weapon selected | WrapperWeaponSel2 | - | no place (0x425f60) |
| tracked by enemy sensors | Alarm04 (-20 dB) | - | no place, world.md 1.6 |
| a missile is fired at the player and the player's sensors are active | Alarm05 | - | once, at the launch, no place (0x43d6d0, 0x425280) |
| teleport, regeneration | Teleport | 5000 | within 133120 |

The Earth sensor dish (`TSensor`, channel `Default`) turns once every 4096 ms, clockwise, while the tower lives (0x414720).

### 10.3 Engine (0x4224b0, 0x4267d0)

Only the player's own tank has an engine sound. Other vehicles are silent.

| Sound | Base volume | Tanks |
|---|---|---|
| Engine03 | -20 dB | SMV Scout, Strifer, Pike, Pike 2 |
| Engine05 | -15 dB | SMV Scout XR, Charon, Sting |
| Engine06 | -7 dB | Sentinel, Centurion, Throttler I, Talon |
| Engine01 | -10 dB | Chieftain, Chieftain XP, Throttler II, Warden, Claws |
| Engine02 | 0 dB | Torch, Annihilator, Fangs, Shredder |

- Load y = length of (forward or reverse throttle, sideways, climb input), at most 1. The value e moves toward y by at most 1/15 per tick.
- Volume = base + 20 * log10(0.4 + 0.6 e) dB. Playback speed = 0.8 + 0.4 e.
- Depends on the controls, not on the real speed. Ends when the tank dies.

## 11. Not determined

- Whether the player's display is switched off during the 2.5 s after death.
- The exact moment when a tank waiting inside a depot loses its shadow (the same flag that hides its model, field +0x7c).
- The meaning of the u32 60000 in the sound header (GUESS: ms a sound stays in memory).
