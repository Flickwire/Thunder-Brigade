# Multiplayer: specification

Rules only; the network protocol is not described. Every item is marked CONFIRMED (read directly, with function address or file),
MANUAL (stated in the printed manual, not contradicted by the program) or GUESS.
World units: one terrain cell is 1024 units. The simulation runs 10 steps per second.

## 1. Overview

- 2 to 16 players on a LAN, up to 4 over the Internet of 1998 (MANUAL). The readme mentions 32. The program itself reserves 200 vehicle numbers for tanks. CONFIRMED (0x42f780 users)
- One player hosts. The host runs the only authoritative battle; the others send their movement, shots and requests. CONFIRMED (0x433b50, 0x4267d0, 0x4307f0)
- There are no computer pilots at all. A scenario with a flying tank or a non-combat vehicle is refused with an error. CONFIRMED (error texts used while loading, 0x421500 group)
- Players are split over up to three teams, the federations United System, Halon Empire and Earth Alliance.
- A battle cannot be saved, loaded, paused or restarted. CONFIRMED (0x459a60 builds a Game menu with Summary and Exit only; 0x45dbb0)
- Opening windows or losing the program focus does not stop time. CONFIRMED (0x45dbb0)

## 2. Setup screen

### Status line - CONFIRMED (0x46de30, table 0x4ef220)

| Text | Meaning |
|---|---|
| Disconnected | not in a game |
| Connecting | join in progress |
| Setup | joined, host still preparing |
| Battle | joined, battle is running |
| Server | this player is the host |

### Menus - CONFIRMED (text table 0x4f3dd0, 0x46e440), effects MANUAL unless noted

| Menu | Items |
|---|---|
| Game | New (host a game), Join, Lock Teams, Disconnect, Report (last battle), Exit |
| Pilot | Handle (own name), Team |
| Scenario | Load, Edit, Save, Summary |
| Buttons | Start, Exit, [.] centre on object, [i] object information, [+] and [-] zoom |

- Host: choose connection type, game name and optional password. Join: choose connection type, then a game from the list, password if needed. MANUAL
- The last used handle, game name, password, connection type, team and scenario are remembered in the registry. CONFIRMED (0x46d260)
- The very first default scenario is "(2P) Flonares Knifefight". CONFIRMED (0x46e440)
- Only the host, or someone not connected, may load or edit a scenario. The host's scenario is sent to everyone. CONFIRMED (0x46da90, 0x48dee0), MANUAL
- Before the battle, everyone may drag the objects of his own team on the map. Moves are shown to all. The map is frozen once the battle runs. CONFIRMED (0x46de30, 0x457240)
- Enemy territory is drawn as a red area on the map to avoid building inside it. MANUAL
- Each tank is joined by a dotted line to the nearest base of its team; it starts the battle inside that base. MANUAL
- Names and teams can be changed during setup. A team that the scenario does not use is listed in grey. MANUAL

### Lock Teams

- No more team changes. New players who join are placed in a fourth group "Unlisted" that can chat but cannot edit or fight. CONFIRMED (0x48dee0)
- Players who were already in are recognised by a computer number stored in the registry and get their old team back when they reconnect. CONFIRMED (0x48dee0, 0x4890a0)

### Start button - CONFIRMED (0x46d540)

| Situation | Result |
|---|---|
| not connected | error: create or join a game first |
| Unlisted player | error: not in any of the teams of this scenario |
| own team not used in the scenario | error: team is not used in this scenario |
| host, status Setup | the battle starts and "Battle started" is announced |
| client, battle already running | enters the battle at once (late joining is allowed) |
| client, host has not started | window "Waiting for server" with an Abort button; enters automatically when the host starts |

## 3. Player states in battle - CONFIRMED (0x4267d0, 0x437590, 0x4354c0, 0x424b70)

| State | Meaning | Next |
|---|---|---|
| landed | no tank; camera looks at the current base; tank selection window is open | choosing a tank: take-off |
| driving | normal play | L: landing. Tank destroyed: dying |
| landing | autopilot, no control | landed |
| dying | tank is gone; view stays 2.5 s, then fades out | landed (at a base that still has tanks) |

Everyone enters the battle landed. CONFIRMED (0x4224b0). Leaving the battle while driving loses the tank. MANUAL

### Tank selection window - CONFIRMED (0x4628a0, 0x462b40, 0x4261b0)

- Title "Select Tank". One line per tank type present in the base, with the number available in brackets.
- If the base is empty: "(no tanks in this base)". Last line: "Next Base", present only if there is another choice.
- "Next Base" goes to the next own base, in installation order and wrapping around, that has at least one tank.
- The first type is preselected; the selected line is white, others are B6B7B7. Font `BigHudFont`.
- A base can also be chosen by clicking its symbol on the map (see section 12); this also allows bases without tanks. CONFIRMED (0x426060)
- If two players ask for the last tank at the same time, the host gives it to the first request. The other stays landed. CONFIRMED (0x42de30)

### Take-off

- The tank appears at the pad of the chosen base in full condition, with full ammunition. Full condition: CONFIRMED (only the type is stored for a parked tank, 0x4307f0, 0x42de30)
- Sensors start in active mode for a new battle. CONFIRMED (0x4224b0)
- The camera flies from the base view into the tank. CONFIRMED (0x424b70); 4 s, see section 12
- Landing is not offered for the first 12 seconds after take-off. CONFIRMED (0x424b70)

### Landing - CONFIRMED (0x4267d0, 0x4253a0, 0x437590, 0x430740)

1. Offered when all hold: driving, 12 s have passed since take-off, an own base that is not completely destroyed is within 13312 units (13 cells),
   and that base lies in front of the tank (less than 90 degrees off its heading). The nearest such base is used. Checked every 8 steps.
2. The primary message "Press L to land" appears once when this becomes true.
3. L (or Misc menu, Land) starts the landing. Without permission the message is "Landing is not possible here".
4. The autopilot flies at half thrust to a point 5000 units in front of the pad, stops, turns to within 5 degrees,
   waits until the pad is free, then slides in. It is finished within 300 units of the pad.
5. The tank goes back to the base's stock. Repair, refuelling and rearming are complete and immediate, because only the type is kept. CONFIRMED (0x4307f0)

Changing tanks therefore means landing and choosing another type; there is no other way.

## 4. Loss and replacement

| Rule | Detail | Status |
|---|---|---|
| Destroyed tank | counts as lost for its team; it is gone unless RegenerateTanks=1 | CONFIRMED (0x431fd0, 0x430db0) |
| RegenerateTanks=1 | within 1 second a tank of the same type is parked in a randomly chosen own base that is not destroyed. The new tank is never a target | CONFIRMED (0x430db0, 0x430e80) |
| Same, but no base left | the tank waits; the team's non-target bases are rebuilt at once | CONFIRMED (0x430e80) |
| InstallationRegenTime | -1 never, 0 at once, otherwise seconds. Each destroyed part returns on its own when more than this time (and at least 1.5 s) has passed since it was destroyed. Checked every 1.6 s | CONFIRMED (0x4142a0) |
| Targets | installations marked as targets are never rebuilt | CONFIRMED (0x4142a0) |
| Tanks parked in a destroyed base | they are not counted as lost by the installation code and stay in the list | GUESS (0x413f20 has no handling for them) |

## 5. Teleporting

| Rule | Detail | Status |
|---|---|---|
| Scenario switch | AllowTeleport=1 for the player's own federation | CONFIRMED (0x423930) |
| State | driving, not during the take-off camera or a landing | CONFIRMED (0x423930) |
| Energy | battery full (within 0.007 of capacity) | CONFIRMED (0x423930) |
| Armor | only for tanks with self-repairing armor: all four plates full (within 0.007) and none waiting to be restored | CONFIRMED (0x423930) |
| Place | the tank must not be inside the territory of any other federation | CONFIRMED (0x423930, 0x42dc70) |
| Destination | any point of the map outside enemy territories; other places show the "no teleport" cursor and are ignored | CONFIRMED (0x462230, 0x41f940) |
| Cost | the whole battery is emptied | CONFIRMED (0x426260) |
| Arrival | speed is set to zero; a visual effect is shown at departure, and at arrival if seen from outside | CONFIRMED (0x426260) |
| Delay | none; the next jump has to wait for a full battery | CONFIRMED |

- Enemy territory is the convex outline around all standing installations of that federation. It needs at least three of them and is
  recalculated when one is lost or rebuilt. CONFIRMED (0x4289c0, 0x428640)
- Use: when allowed, the teleport button appears on the HUD. Clicking it or pressing E opens the map in teleport mode;
  a click on the map jumps. Closing the map cancels. CONFIRMED (0x4253a0, 0x45dbb0, 0x459740)
- The manual also lists a "Teleport" item in the Misc menu; the program builds no such item. CONFIRMED (0x459a60)

## 6. Spectator mode - CONFIRMED (0x4253a0, 0x422b70, 0x424f00, 0x45c390) unless marked

- Only while landed, with no take-off running. S or View menu "Spectator Mode" switches it on and off.
- F7 next, F8 previous host (the watched player). The menu items are disabled when there is nobody else to watch.
- Normally only players of the own team can be watched. When the own team has no tanks left, neither driving nor parked,
  and its tanks do not regenerate, all players can be watched.
- The name of the watched player is shown at the lower left. GUESS (text buffer read in 0x45e900, contents not traced)

## 7. Chat and system messages

- F11 writes to all, F12 to the own team; or click the chat box once or twice until the wanted prompt appears. ENTER sends. MANUAL.
  Prompts are "To All:" and "To Team:". CONFIRMED (0x4f3cc0). Note: the manual's key table swaps the two keys; its chat chapter says F11 all, F12 team.
- Colours: to all grey, to team white, system yellow. MANUAL
- The box is a tinted strip at the top of the screen, full width, in `ChatFont`; drag its lower edge to resize. CONFIRMED (0x454010), MANUAL
- At most 67 messages are kept; then the oldest are dropped down to 49. CONFIRMED (0x48c350)

System messages, CONFIRMED (0x48c4a0, 0x48d0c0, 0x48d2a0, 0x48d3b0, 0x48dee0):

| Event | Content |
|---|---|
| join, leave | name |
| change of name or team | old name and new name or team |
| tank destroyed | victim, "(target)" if it was one, and the killer's name or the federation whose weapons bunker did it |
| installation destroyed | federation, kind of building (sensor tower, weapons bunker, tank depot, building, missile launcher), "(target)", and by whom |
| all players in | sent once when every connected player has entered the battle |
| battle started, battle finished | |
| federation defeated | federation |
| new scenario received, host entered editor, teams are locked | |

## 8. Defeat and end of battle - CONFIRMED (0x4203e0, 0x45da60, 0x45ef20)

Checked by the host every 2 seconds. Only federations that the scenario uses take part.

- A federation is defeated when it had targets at the start and all of them are destroyed, or when it has no tanks left
  (neither driving nor parked) and RegenerateTanks=0 for it.
- The moment of defeat is recorded and announced. Its remaining players may go on fighting while the battle lasts.
- The battle ends when fewer than two federations are left, or as soon as one federation with EndIfDefeated=1 is defeated.
- Then all players return to the setup screen and see the game report. The host's game goes back to status Setup.
- If the host leaves, clients get "Connection to server lost" or "Game aborted by server". CONFIRMED (0x46de30, 0x46e440)

## 9. Game report and score - CONFIRMED (0x470370)

Columns for each federation and player: targets, installations and tanks lost; targets, installations and tanks destroyed; score.
For federations each value is shown with its total.

### Federation score

| Part | Weight | Value |
|---|---|---|
| own targets kept | 25 | share of own targets not lost |
| own installations kept | 15 | share not lost |
| own tanks kept | 10 | share not lost |
| enemy targets destroyed | 2 | share of all other federations' targets |
| enemy installations destroyed | 7 | share of all other federations' installations |
| enemy tanks destroyed | 15 | share of all other federations' tanks |

1. Add weight x value for all parts whose total is not zero.
2. Multiply by 74 and divide by the sum of the weights used in step 1.
3. Scale all federations so that their scores add up to 100. The number shown is cut to a whole number.

Order in the report: undefeated federations first, by score. Among defeated federations the one defeated earlier is listed higher
(the sort subtracts 256 points per millisecond of defeat time). This looks like an original mistake; it matters only with three sides.

### Player score

- A player who is alone in the federation gets the federation score.
- Otherwise the federation's parts are divided: "targets kept" and "installations kept" equally between its players;
  "tanks kept" in proportion to 1 - own tanks lost / federation tanks; each "destroyed" part in proportion to the player's share
  of what the federation destroyed.

## 10. Differences from single player

| Topic | Single player | Multiplayer | Status |
|---|---|---|---|
| Difficulty | 5 levels change damage, ammunition, sensors | none: damage factor 1, limited ammunition | CONFIRMED (0x43a810, 0x421500) |
| Wingmen, orders | yes | none | CONFIRMED (0x459a60, 0x4613d0) |
| Landing | not available to the player | yes, with full repair | CONFIRMED (0x4253a0) |
| Teleport, spectator, chat | no | yes | CONFIRMED |
| F key, "finish mission" | yes | no | CONFIRMED (0x459a60) |
| Player's death | mission failed | choose another tank | CONFIRMED (0x4267d0) |
| End check for "in a dogfight" | yes | no | CONFIRMED (0x426350) |
| Player's start tank | `#Player` section | section is present in the files but not used | CONFIRMED for files; "not used" GUESS |
| Rating list, saved battles in the file | yes | no | CONFIRMED (0x459150, files) |

## 11. The shipped scenarios (folder "Multiplayer Scenarios") - CONFIRMED (files)

The prefix in the file name is the suggested number of players; it has no technical effect.

| File | Planet | Sides | Tanks per side | Targets | Tank regen. | Building regen. | Teleport | Ends at first defeat |
|---|---|---|---|---|---|---|---|---|
| (2P) Flonares Knifefight | Flonares day | US, Earth | 6, 6 | 1 each (the depot) | no | never | no | no |
| (2P) Tank War | L-Brus | Halon, Earth | 6, 6 | none | no | 120 s | yes | no |
| (2P+) Night On Terenor | Terenor night | US, Earth | 11, 11 | 5 each | no | 480 s | yes | no |
| (2P+) Venetrop Mayhem | Venetrop | US, Halon | 12, 10 | none | no | 180 s | yes | yes |
| (3P) Enora World War | Enora | all three | 6 each | none | no | never | yes | yes |
| (4P+) Aquarion Conflict | Aquarion | Halon, Earth | 12, 12 | none | no | 600 s | yes | yes |
| (4P+) Terenor Conflict | Terenor day | US, Earth | 19, 18 | none | no | never | yes | yes |
| (9P+) Leejarna Empires | Leejarna | all three | 35 each | none | no | never | yes | yes |

- DiscloseTargets=1 and DiscloseInstallations=0 everywhere. DiscloseVehicles=1 only in Tank War.

Setting found only in multiplayer files, in each `#Federation` section: `AllowTeleport` (8 of 46 scenario files). CONFIRMED (files, 0x423930)
`EndIfDefeated` is present in all scenario files. The editor offers it for multiplayer only (MANUAL), but the single player goal check reads it as well. CONFIRMED (files, 0x4203e0)

## 12. Multiplayer details from the notes on other parts

### Camera, picture and sound

- After leaving a base, a 4000 ms glide leads the view from the base to the tank. The distance shrinks linearly to 0, the camera looks at the eye point plus 10 degrees up, and it blends into the normal view during the second half. CONFIRMED (0x424b70, 0x424a70)
- While landed, the camera looks at the current base. CONFIRMED (0x4267d0)
- After the player's death, the picture fades out and in again when the view changes. CONFIRMED (0x422b70, 0x44c500)
- Teleporting shows the `regen` sprite, with the sound `Teleport`, at the old and the new place. Its half-size is 2 times the tank model's radius, and its light reaches 3 times that radius. CONFIRMED (0x426260, 0x42d230)

### Territory

- Drawn as a red polygon for each of the two other federations, in multiplayer only. CONFIRMED (0x461b10, 0x428370, 0x421500)
- Shape: convex hull of the centres of all living installations of that side. Fewer than 3 points gives no polygon; the second point is ignored if it is closer than 70 units to the first. It is redrawn when the perimeter changes by more than 7. CONFIRMED (0x4286d0, 0x4289c0)

### Map in battle

- While landed, a click on one of the own bases chooses it as the take-off base; that base has the white brackets. CONFIRMED (0x426060, 0x4229c0)
- In teleport mode a click on a free place teleports. The cursor is `TELEPORTCURSOR` where allowed and `NOTELEPORTCURSOR` elsewhere. CONFIRMED (0x462030, 0x462230)
- No wingman lines and no orders. CONFIRMED (0x4613d0)
- The line about the object under the mouse sits 3 pixels under the chat box. CONFIRMED (0x461b10)

### Map in the setup screen (shared with the scenario editor)

- Same drawing as the battle map, with four edge scroll controls, plus dragging empty ground with the mouse (`DRAGCURSOR`). One scroll step is 2 % of the visible width or height. CONFIRMED (0x455ce0, 0x457240)
- [+] and [-] zoom, [.] centres on the selected object, [i] opens the information page about it. CONFIRMED (manual, 0x46e440)
- Information about the object under the mouse is written in white `SmallFont` inside the map. CONFIRMED (0x456bc0)
- Vehicles are joined to their nearest base by a dotted line. CONFIRMED (manual, 0x483e90)

### Menu bar in a multiplayer battle - CONFIRMED (0x459a60, text table 0x4f3cd0)

| Menu | Items (key) |
|---|---|
| Game | Summary (U), Exit (Ctrl+X) |
| View | Toggle View (I), Toggle Map (M), Spectator Mode (S), Next Host (F7), Prev Host (F8) |
| Options | Volume (F5), Detail Level, Video Mode, Fullscreen, Joystick Options, Use Joystick (F6) |
| Weapon | Rockets, Rail Gun, Missiles, Plasma, Designator, Mines (1 to 6) |
| Misc | Help (F1), Toggle Sensors (TAB), Lock Target (T), Land (L) |

- E has no menu item: it opens teleport mode. CONFIRMED (0x4253a0)
- Help shows its own page of key names for multiplayer. CONFIRMED (0x45c810)
- "Multiplayer Game" in the main menu has the shortcut M.

### Not yet known

- The network protocol, and how movement is smoothed between updates.
- How repair and refuelling look or sound while landed.
- What the text at the lower left in spectator mode contains.
