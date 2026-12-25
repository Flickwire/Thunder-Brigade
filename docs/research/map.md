# Battle map, briefing map and setup map: specification

Every item is marked CONFIRMED (read directly, with function address or file) or GUESS.
World units: one terrain cell is 1024 units. x grows to the right on the map, y grows upwards. Screen is 640x480.
One drawing library (0x4843a0 to 0x487030) serves three users: the in-battle map (0x461b10, 0x462230), the briefing map
(0x44fd70, 0x450600, 0x450650) and the scenario setup or editor map (0x456020 to 0x457d80).

## 1. Background picture

| Item | Detail | Status |
|---|---|---|
| Source | `Planets/<planet>.lcs`, record "Map Info" (152 bytes, tag "0PAM") plus JPEG records that it numbers | CONFIRMED (0x485e00) |
| Header | tag; level count (4); picture rectangle in cells: left, bottom, right, top (Terenor: -640, -512, 704, 704); then for each level: first record number, a 1, border tile width, border tile height | CONFIRMED (0x485e00, 0x485ef0, terenor.lcs) |
| Records of one level | first two records are a JPEG table header and one border tile; then 128x128 pixel JPEG tiles, row by row | CONFIRMED for first record, border tile and tile size (0x4861e0, 0x486450); row order GUESS (0x485770) |
| Border tile | 64, 32, 16, 8 pixels square on levels 0 to 3. It is repeated over everything outside the picture rectangle | CONFIRMED (0x4866e0) |
| Level 0 | one pixel per cell (1024 units). Each further level halves the resolution | CONFIRMED (0x4866e0) |
| Relief | it is painted into the JPEGs; the program adds no hill shading of its own | CONFIRMED (0x485770) |
| Colour depth | after decoding each channel is cut to 6 bits, and a 6-bit grey average (R+G+B)/3 is kept beside it | CONFIRMED (0x485770) |

## 2. Zoom

| Zoom value | Units per pixel | Picture used | Icon size | Status |
|---|---|---|---|---|
| 3 | 128 | level 0 enlarged 8 times | large | CONFIRMED (0x4845f0, 0x485770) |
| 2 | 256 | level 0 enlarged 4 times | large | CONFIRMED |
| 1 | 512 | level 0 enlarged 2 times | large | CONFIRMED |
| 0 | 1024 | level 0 | large | CONFIRMED |
| -1 | 2048 | level 1 | medium | CONFIRMED (0x4838f0) |
| -2 | 4096 | level 2 | small | CONFIRMED |
| -3 | 8192 | level 3 | small | CONFIRMED |

- Rule: units per pixel = 128 x 2^(3 - zoom). Enlargement blends neighbouring pixels (average of two, repeated). CONFIRMED (0x4845f0, 0x485770)
- Largest zoom is always 3. The smallest is the largest value at which the whole border area of the scenario fits the map window,
  but never below 1 minus the level count (-3). CONFIRMED (0x485320)
- The border area is the scenario's `Border` path (campaign files); without one it is the whole picture rectangle. CONFIRMED (0x4613d0, 0x4501f0, 0x4846f0)
- In battle the map starts at zoom 0, or at the smallest allowed value if that is larger. The chosen zoom is remembered
  for the rest of the battle. CONFIRMED (0x4613d0, 0x461900, 0x461970)
- Conversion: pixel x = round((worldx - left)/units - 0.5), pixel y = round((top - worldy)/units - 0.5), then shifted so that
  the map centre is in the middle of the window. CONFIRMED (0x484500, 0x484880)

## 3. Shading of sensor coverage and enemy area - CONFIRMED (0x484880, 0x486d70, 0x4b1d83, 0x4b1cd8)

Every pixel gets a brightness value v from 0 (not covered) to 63 (fully covered).

- Start with v = 63 everywhere if the map is "fully disclosed", otherwise 0.
- For each object of the viewer's federation with a sensor radius above 0, add a round spot:
  with d = distance from the object divided by its radius, the spot is 63 for d up to 0.5 and falls evenly to 0 at d = 1.
  Spots add up and stop at 63.
- Final colour with 6-bit inputs c (channel) and L (grey average), 8-bit outputs:

| Case | Red | Green | Blue |
|---|---|---|---|
| general | R*v/16 + g | G*v/16 + 1.5*g | B*v/16 + g |
| v = 63 | R*4 | G*4 | B*4 |

  where g = L * (31 - v/2) / 32. So uncovered land is a dark grey picture with a slight green tint, about one quarter
  as bright as normal, and covered land is in full colour.
- Inside enemy federation territory the red channel of the result is multiplied by 3 (limited to 255). This gives a red tinted polygon.

| Item | Detail | Status |
|---|---|---|
| Fully disclosed in battle | when every enemy federation in the scenario has both DiscloseInstallations and DiscloseVehicles on | CONFIRMED (0x461b10) |
| Fully disclosed in briefing | always | CONFIRMED (0x44fd70) |
| Territory polygons in battle | one polygon for each of the two other federations, in multiplayer only. In single player the outlines are never calculated, so nothing is tinted | CONFIRMED (0x461b10, 0x428370, 0x421500) |
| Shape of a territory polygon | convex outline around that federation's standing installations (at least three); recalculated when one is lost or rebuilt | CONFIRMED (0x4289c0) |
| Border area | is marked in the same mask but gives no visible change in the final colour | CONFIRMED (0x4b1d83) |
| Spot radius | 76800 units x the sensor range value of the type. It does not depend on active or passive mode. Zero for objects without working sensors | CONFIRMED (0x432860, 0x434780, 0x414a30) |
| Range values, sensor tower | 2.0 (radius 153600) | CONFIRMED (0x48ed30) |
| Range values, tanks | SMV Scout XR 1.385; SF 60, SF 69, SF 42 1.154; all Halon tanks 0.923; other Earth tanks including SMV Scout 0.769; Talon, Claws, Fangs, Shredder 0.692; other vehicles 0.3 | CONFIRMED (0x490030, start data 0x4f2164) |

## 4. Symbols (`MapBitmaps` in Wrapper.dat, 498 frames) - CONFIRMED (0x4838f0, 0x48ed30, 0x490030, sprite sheet viewed)

Frame number = colour set + (39 if highlighted) + 13 x size (0 large, 1 medium, 2 small) + type.

| Type | Meaning | Picture |
|---|---|---|
| 0 | command center | flag |
| 1 | tank depot | hangar with a tank |
| 2 | space transport | rocket |
| 3 | sensor tower | dish |
| 4 | weapons bunker | twin gun |
| 5 | missile launcher | launcher on legs |
| 6 | any other building (village, processing center, Emperor base, space defense, production site) | house |
| 7 | stealth tank | low hull |
| 8 | battle tank | hull with turret |
| 9 | heavy tank | large hull |
| 10 | demolisher | rounded hull |
| 11 | other vehicle | cab shape |
| 12 | long range missile | yellow dot |
| 13 | waypoint | green flag, frames 396 to 398 (large, medium, small), highlighted 399 to 401 |
| 14 | the player | triangle pointing in the driving direction, 16 directions |
| 16 | path point | no symbol, only its line |

| Colour set | First frame | Fill colour | Label colour |
|---|---|---|---|
| viewer's own side | 0 | green | 1B7B00 |
| known enemy building outside sensor range | 78 | blue grey | 4D6B78 |
| enemy, United System | 156 | orange red | D33100 |
| enemy, Halon Empire | 234 | red | B80000 |
| enemy, Earth Alliance | 312 | dark crimson | 980039 |

- Highlighted sets are lighter versions of the same colour. They are used for the object under the mouse.
- Player triangle: frame 402 + 32 x size + direction, highlighted 418 + 32 x size + direction. Normal is light grey, highlighted is white.
  Direction 0 points up; numbers go clockwise in steps of 22.5 degrees (rounded).
- Target mark: a filled red disc behind the symbol, frames 390 to 392 (31, 20 and 13 pixels). Not used for the player.
- Selection mark: white corner brackets around the symbol, frames 393 to 395 (35, 25, 15 pixels).
- Symbols are centred on the object. Each symbol has a see-through edge; a pixel counts for the mouse only if it is not transparent. CONFIRMED (0x483840)
- Name label: in `SmallHudFont`, centred directly under the symbol, in the label colour. Only wingmen and human players have one,
  and only at zoom 0 or higher. CONFIRMED (0x4838f0, 0x483530)
- Paths: consecutive points are joined by a white dotted line (one pixel drawn, one left out). CONFIRMED (0x483e90)

Drawing order: picture with shading, target discs, path lines, enemy buildings, own buildings, enemy vehicles, own vehicles,
the player, then the 3D inset. CONFIRMED (0x484880)

### Which objects are shown in battle - CONFIRMED (0x4229c0, 0x422b70)

- Own objects: always. Enemy vehicles: only while seen by own sensors.
- Enemy installations: in enemy colour while seen by own sensors; grey if already known (seen before, or disclosed) but not seen now.
- Waypoints (`FlagsPath`) and the route line (`LinePath`) of the briefing are also shown on the battle map. CONFIRMED (0x421500)
- Long range missiles of the own side in flight. CONFIRMED (0x422b70)
- At most 700 objects.

## 5. In-battle map screen

| Element | Place and look | Status |
|---|---|---|
| Opening | M key, View menu, or the map button on the HUD. The battle keeps running and the tank keeps reacting to keys | CONFIRMED (0x45c450, 0x45dbb0) |
| Closing | M key, View menu, or a click on the 3D inset | CONFIRMED (0x462230) |
| Map area | the full 640x480 screen, always centred on the player. There is no scrolling and no dragging | CONFIRMED (0x461b10) |
| 3D inset | normal battle view at 160x120, left edge 16, bottom edge 16 pixels above the bottom (x 16 to 175, y 344 to 463). Reads as the same camera, without HUD | CONFIRMED (0x45dbb0, 0x484140) |
| Click area of the inset | x 14 to 177, y 343 to 467 | CONFIRMED (0x462230) |
| Zoom in button | `GameMapZoomIn`, 32x32, x 592 to 623, y 432 to 463. Key + | CONFIRMED (0x461b10, 0x4613d0) |
| Zoom out button | `GameMapZoomOut`, directly left of it, x 560 to 591. Key - | CONFIRMED |
| Button at a zoom limit | disabled | CONFIRMED (0x461970) |
| Info line | white `SmallFont` text at x=10, y=10 for the object under the mouse. In multiplayer 3 pixels under the chat box, in training 6 pixels under the text panel | CONFIRMED (0x461b10) |
| Info text | installations: type name only. Vehicles: type name, followed by the pilot name in brackets if the vehicle has one. Player: type name and own pilot name ("Player" if none) | CONFIRMED (0x461b10) |
| Primary and secondary messages | shown as on the main view | CONFIRMED (0x45dbb0, 0x45e900) |
| Mouse cursor | visible while the map is open | CONFIRMED (0x45dbb0) |

If symbols overlap, the mouse picks in this order: player, own vehicle, enemy vehicle, own building, enemy building;
among equals the one listed last. CONFIRMED (0x462230)

### Wingman status lines (single player only) - CONFIRMED (0x4625e0, 0x4626e0, 0x462780, 0x41a300)

- One line per living wingman, in `SmallHudFont`, left edge x=198, stacked so that the lowest line ends 12 pixels above the bottom.
- Three columns: name, health in percent (1 to 100, rounded), current command. Column 2 starts 10 pixels after the widest name,
  column 3 another 10 pixels after the width of "100%".
- Colour C0C0C0 normally, white under the mouse.
- Command texts: "Formation," followed by fire at will, group fire, cover leader or cease fire; or attack tank, attack vehicle,
  attack building, fly to, sentry.

### Giving orders - CONFIRMED (0x462230, 0x41f9c0, 0x41a260, 0x462030)

1. Left click on a wingman's symbol or status line selects that wingman (white brackets). Clicking another wingman moves the selection.
2. The next click gives the order and ends the selection:

| Click on | Order | Cursor shown |
|---|---|---|
| a visible enemy vehicle | attack tank, or attack vehicle for other vehicles | ATTACKCURSOR |
| an enemy building (also a grey one) | attack building | ATTACKCURSOR |
| the player's triangle | return to formation, fire at will | RETURNCURSOR |
| anything else, including own buildings | fly to that point; turns into "sentry" on arrival | FLYTOCURSOR |

3. A click inside the 3D inset closes the map. Closing the map clears the selection.

### Multiplayer extras

- While landed, a click on one of the own bases chooses it as the take-off base; that base has the white brackets. CONFIRMED (0x426060, 0x4229c0)
- In teleport mode a click on a free place teleports. The cursor is TELEPORTCURSOR where allowed and NOTELEPORTCURSOR elsewhere. CONFIRMED (0x462030, 0x462230)
- No wingman lines and no orders. CONFIRMED (0x4613d0)
- See multiplayer.md for the rules.

A hidden developer mode exists in which the whole map is visible and Alt+click moves the player. It is off in normal play. CONFIRMED (0x462230, 0x426060)

## 6. Briefing map

| Item | Detail | Status |
|---|---|---|
| Place | x=41, y=57, 310x382, between two 6 pixel wide decorative stripes at x=33 and x=353 | CONFIRMED (Wrapper.dat page "Briefing") |
| Page data | `MapLocation` or `MapCoords` gives the centre, `MapZoom` the zoom value of section 2 | CONFIRMED (0x450b90, .sce files) |
| Changing pages | zoom changes at once; the centre glides at max(remaining distance, 100000) units per second, so it starts fast and slows down | CONFIRMED (0x450650) |
| First page | centre jumps directly to its place | CONFIRMED (0x450b90) |
| Coverage | whole map in full colour | CONFIRMED (0x44fd70) |
| Objects shown | installations only: all own ones; enemy ones that are marked as seen, or disclosed by DiscloseInstallations, or are targets with DiscloseTargets. Decorative and inactive ones never | CONFIRMED (0x44fd70) |
| Enemy buildings marked as seen | drawn in blue grey | CONFIRMED (0x44fd70) |
| Vehicles, player position | not shown | CONFIRMED (0x44fd70) |
| `FlagsPath` | a green flag at each point | CONFIRMED (0x44fd70) |
| `LinePath` | white dotted line through the points | CONFIRMED (0x44fd70) |
| Mouse | no scrolling, zooming or object information | CONFIRMED (no handler; page turning only) |

## 7. Map in the Multiplayer Setup screen and the Scenario Editor

- Same drawing. Four edge scroll controls plus dragging empty ground with the mouse (DRAGCURSOR). One scroll step is 2 % of the visible width or height. CONFIRMED (0x455ce0, 0x457240)
- Buttons and keys: [+] and [-] zoom, [.] centres on the selected object, [i] opens the information page about it. CONFIRMED (manual, 0x46e440)
- Own objects can be dragged with the mouse. In multiplayer this is allowed until the battle starts. CONFIRMED (0x457240, manual)
- Information about the object under the mouse is written in white `SmallFont` inside the map. CONFIRMED (0x456bc0)
- Vehicles are joined to their nearest base by the same dotted line. CONFIRMED (manual, 0x483e90)
