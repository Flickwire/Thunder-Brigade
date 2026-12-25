# Screens, menus, controls, messages, films and saving: specification

Every item is marked CONFIRMED (read directly, with function address or file), MANUAL (printed manual or readme, not checked in the program) or GUESS.
All menu screens are 640x480. Positions are pixels from the top left. Picture names refer to `Wrapper.dat`; a picture record starts with
size, width, height, x, y, colour depth, and the stored x,y is its place on the screen where not zero. CONFIRMED (Wrapper.dat)

## 1. Films (folder Movies)

| When | Order | Status |
|---|---|---|
| Program start | `Imagic.avi`, `Bluemoon.avi`, `Intro.avi`, then main menu | CONFIRMED (0x46c6f0) |
| `Imagic.avi` skipped with Esc, Enter, Space or a click | `Bluemoon.avi` is left out | CONFIRMED (0x46c6f0, 0x4790e0, 0x46ca40) |
| `DisableIntro=1` in tbrigade.ini, or command line `nointro` | no films | CONFIRMED (0x46c6f0, 0x48aa30) |
| After the debriefing of the last (30th) mission, on Next | `Outro.avi`, then the Campaign screen | CONFIRMED (0x44fc30, 0x44f3b0) |

- A film is looked for in `Movies` in the game folder, then in the CD folder named in the registry. CONFIRMED (0x479120)
- Films are only these four. Missions have no films of their own. CONFIRMED (folder, text references)
- A key or click ends the current film. GUESS
- A credits picture screen exists (0x46cab0) but no place that opens it was found.

Command line words: `nointro`, `nostream`, `nosfx`, `nocd`, `log`. Settings in tbrigade.ini: EnableLogging, DisableIntro, DisableCDAudio, DisableSounds,
Disable3DSound, DisableVoiceover, and one for page flipping. CONFIRMED (0x48aa30)

## 2. Main menu - CONFIRMED (0x46c6f0, 0x46c3e0, 0x46c480, 0x46bf00)

- `MainScreenBackground` with `MainScreenText` (293x204 at 205,94) on top. A red laser dot (`LaserDot`) follows the mouse and marks the choice.
- Entries by mouse height and by key:

| Entry | Mouse y | Key |
|---|---|---|
| Training Mission | below 130 | T |
| Instant Action | 130 to 161 | I |
| Campaign | 162 to 198 | C |
| Single Scenario | 199 to 232 | S |
| Multiplayer Game | 233 to 267 | M |
| Exit to Windows | 268 and more | E |

- Choosing plays `WrapperMainSelect` and changes screen after 0.8 s.
- Instant Action loads `Single Player Scenarios\Instant Action.sce` directly, on difficulty Easiest (MANUAL). Training: see training.md.

## 3. The "holo" menu screens (Campaign, Single Scenario)

Shared look, CONFIRMED (0x4521c0, 0x477960, 0x466920, 0x4668d0):

- Background `HoloScreen`, animated `HoloAnim` (80x80 at 155,59). Four information lines at the upper right.
- Menu list at x=340, y=200 in `BigFont`; sub-menus at x=350, y=200. Entries can be disabled.
- Sounds: `WrapperMenuMove` on moving, `WrapperMenuSelect` on choosing, `WrapperMenuBack` on going back.
- Lists (load, save, ratings) use arrows `HoloSBUpArrow`, `HoloSBDownArrow`, thumb `HoloSBVerThumb` and an exit cross `HoloExit`. Ratings list at x=121, y=200, 400 wide, 8 lines.

### Campaign screen - CONFIRMED (0x4521c0, 0x4529f0, 0x452af0, 0x452ce0, 0x478430)

Information lines: PILOT (short rank and name), RATING (average of all finished missions, rounded), MISSION (name of the next mission), DIFFIC.

| Entry | Effect | Enabled when |
|---|---|---|
| Play Campaign | sub-menu: Play Mission, Replay Mission, Difficulty Level, Exit | always |
| - Play Mission | briefing of the next mission | fewer than 30 missions done |
| - Replay Mission | goes back one mission; its rating is dropped, rank and medals return to what they were before it | at least one mission done |
| - Difficulty Level | Easiest, Easy, Normal, Hard, Hardest | always |
| New Campaign | asks for a pilot name (up to 31 characters); rank Recruit, mission 1, difficulty Normal. The automatic save is overwritten at once | always |
| Load Campaign | list of saved campaigns | at least one exists |
| Save Campaign | list of saves plus an entry for a new name | always |
| Decorations | Decorations screen | always |
| Mission Ratings | list of finished missions with rating in percent | at least one mission done |
| Exit To Main Menu | saves automatically, then main menu | always |

Mission order: the 30 names in `campaign.ini`, one per line; each is a file in `Campaign Scenarios`. CONFIRMED (0x453cc0, 0x44f3b0)

### Scenario Setup screen - CONFIRMED (0x477960, 0x478250, 0x478b40)

Information lines: scenario name; "A vs B" or "A vs B & C" with the federation names (player's first); number of wingmen; difficulty.

| Entry | Effect |
|---|---|
| Play Scenario | sub-menu: Start Game, Load Game (battles saved in this scenario), Difficulty Level, Exit |
| Load Scenario | list of files in `Single Player Scenarios` |
| Edit Scenario | scenario editor |
| Scenario Ratings | list for this scenario, disabled if empty |
| Exit To Main Menu | |

- First scenario ever shown: "Venetrop Domination". The last one and the difficulty are remembered in the registry. CONFIRMED (0x477960)
- No briefing before the battle; the scenario text is in the Summary window. MANUAL
- Rating list: the best 10. Higher rating first; equal ratings: shorter time first. It is stored inside the .sce file and
  entries count only while the scenario content is unchanged. CONFIRMED (0x497650, 0x497750, 0x497510)

## 4. Briefing, debriefing, decorations

Page layouts, CONFIRMED (Wrapper.dat page descriptions; behaviour 0x450de0, 0x450b90, 0x44fc30, 0x44f3b0):

| Element | Briefing | Debriefing |
|---|---|---|
| Background | planet picture named in the mission file (`BackgroundImage`) | same |
| Buttons at y=40 | Exit x=47, Voice x=163, Start x=293 | Exit x=47, Voice x=105, Decorations x=176, Next x=297 |
| Stripes | x=33 and x=353, y=33 | same, with `DebriefIcon` (260x123) at 353,33 |
| Map | 41,57, size 310x382 (see map.md) | none |
| Heading | `MissionHeading` at 328,74 | - |
| Text | 364,145, size 248x238 | 44,60, width 304 |
| Back, More/Start | row at 360,387, width 249 | row at 47,8, width 297 |

- Briefing: a mission has several pages. Back is hidden on the first page. More is shown on all but the last page; the last page shows Start instead.
- Debriefing: the last page shows Next (next mission's briefing) in place of More. The first page also contains the texts for medals and promotion.
- Each page has a voice file; it starts 1 second after the page appears. The Voice button switches voices off and on; the choice is remembered. CONFIRMED (0x450b90, 0x46a820)
- Highlighted words are links to pages about planets, tanks and buildings (picture or turning 3D model 320x240, description, own voice file). There Exit goes back one page. CONFIRMED (0x4690d0, page list)
- Music: track set 1 in briefings; the menu tune elsewhere. CONFIRMED (0x44f3b0); exact tracks not determined.
- Decorations: `DecorationsBackgroundImage`; medals on the tinted panel, shoulder badge at 312,395; names appear for the item under the mouse. CONFIRMED (0x451ca0, Wrapper.dat), MANUAL

## 5. After a battle

### Rating formula - CONFIRMED (0x45d150, 0x45d9f0)

| Part | Weight | Value (0 to 1) |
|---|---|---|
| own targets | 25 | share not lost |
| wingmen | 20 | share not lost |
| own installations | 15 | share not lost |
| own tanks | 10 | share not lost |
| own other vehicles | 3 | share not lost |
| enemy targets | 2 | share destroyed |
| enemy installations | 7 | share destroyed |
| enemy tanks | 15 | share destroyed |
| enemy other vehicles | 3 | share destroyed |

1. Raw = 100 x sum(weight x value) / sum(weights), using only parts whose total is above zero.
2. Base = 50 x Raw / NormalScore. `NormalScore` is a value of the `#Player` section in the mission file.
3. Difficulty bonus = Base x 0.5 x D, with D = 0 Easiest, 1 Easy, 2 Normal, 3 Hard, 4 Hardest.
4. Saving bonus = (Base + difficulty bonus) x 0.5 without saving, x 0.25 with exactly one save, else 0.
5. Rating = sum of 2 to 4 as a whole number, plus rating bonuses granted by the mission's `#Bonuses` triggers (victory only).

Medals and promotions also come from `#Bonuses` entries whose trigger is true at the end. The pilot rating is the average of all mission ratings.

### Windows - CONFIRMED (0x465480, page descriptions, 0x45dbb0)

| Window | Rows | Buttons |
|---|---|---|
| Mission Failed / Scenario Failed | reason; wingmen, targets (scenario only), tanks, installations, other vehicles: destroyed and lost "x of y"; time m:ss | Replay, Load, Exit |
| Mission Report | same rows with a rating column, bonuses, total mission rating, new pilot rating, time | OK (debriefing), Save, Replay |
| Scenario Report | same, total rating, current top rating | Replay, Exit |

- Rows whose total is zero are left out (wingmen, targets, other vehicles).
- Bonus lines show the bonus in percent and in points. The difficulty line is missing on Easiest; the saving line says "not saving" or "saving once".
- A rating among the best 10 leads to a question for the player's name on return to the Scenario Setup screen. Instant Action from the main menu has no top rating.
- The player's death ends the battle as a defeat 2.5 seconds later. CONFIRMED (0x4267d0). Other goals: see the end of section 9.

## 6. In-battle menu bar

- Opened with ESC or F10, or by moving the mouse into the top edge of the screen (bar height minus 4 pixels). It closes when the mouse leaves and no menu is open. CONFIRMED (0x460630, 0x460780)
- The battle goes on while only the bar is open. Any window opened from it stops the battle in single player, never in multiplayer. CONFIRMED (0x45dbb0)

### Items - CONFIRMED (0x459a60, text table 0x4f3cd0)

| Menu | Item | Key | Single player | Multiplayer | Training |
|---|---|---|---|---|---|
| Game | Save | F2 | x | | |
| | Load | F3 | x | | |
| | Restart | F4 | x, at once, no question | | |
| | Pause | P | x | | |
| | Finish Mission | F | x, enabled after victory | | |
| | Summary | U | x | x | |
| | Exit | Ctrl+X | x | x | x |
| View | Toggle View | I | x | x | x |
| | Toggle Map | M | x | x | x |
| | Spectator Mode | S | | x | |
| | Next Host, Prev Host | F7, F8 | | x | |
| Options | Volume | F5 | x | x | x |
| | Detail Level: Low, Medium, High | | x | x | x |
| | Video Mode: list of modes | | x | x | x |
| | Fullscreen | | x | x | x |
| | Joystick Options | | x | x | x |
| | Use Joystick | F6 | x | x | x |
| Weapon | Rockets, Rail Gun, Missiles, Plasma, Designator, Mines | 1 to 6 | x | x | x |
| Wingmen | Fire at Will, Group Fire, Cover Me, Cease Fire | W, G, V, C | only if the scenario has wingmen | | |
| Misc | Help | F1 | x | x | x |
| | Toggle Sensors | TAB | x | x | x |
| | Lock Target | T | x | x | x |
| | Land | L | | x | |

- Letter keys work in upper and lower case, and also while Alt is held for strafing. CONFIRMED (0x4253a0)
- E without a menu item: teleport (multiplayer). CONFIRMED (0x4253a0)
- Alt+F12 in a campaign battle asks "Skip mission?"; OK ends the mission as won with rating 0. CONFIRMED (0x45ebc0, 0x45ea90)

### Windows

| Window | Content | Status |
|---|---|---|
| Pause | "Game Paused" with OK; opens by itself when the program loses the focus (single player) | CONFIRMED (0x45c0d0, 0x45dbb0) |
| Volume | sliders Effects and Music, 0 to 100, effective at once | CONFIRMED (0x45c510) |
| Joystick Options | Fire, Thrust, Reverse thrust, Strafe, Select weapon, Toggle sensors (click the field, press a button; one button has one job); sliders dead zone and sensitivity | CONFIRMED (0x462dd0, 0x48b020) |
| Help | one page of key names, different for single and multiplayer | CONFIRMED (0x45c810) |
| Summary | page 1 mission text; for scenarios page 2 statistics of the sides; last page progress and time | CONFIRMED (0x45c260, page descriptions) |
| Save, Load | list of 7 lines | CONFIRMED (0x45bef0, 0x45b9f0) |

Detail level is stored as 50, 75 or 100. First start: measured processor speed below 150 MHz gives 50 and 512x384; below 186 MHz 75 and 512x384;
up to 245 MHz 75 and 640x480; faster 100 and 640x480 with 24 bit colour. CONFIRMED (0x48a2b0, 0x45cd80)

## 7. Controls in battle

| Action | Keyboard | Mouse | Joystick (default) | Status |
|---|---|---|---|---|
| Turn, nose up and down | arrows (Up = nose down) | move | stick | CONFIRMED (0x426510, 0x4267d0) |
| Forward | A | middle button | button 2 | CONFIRMED (0x426510), MANUAL |
| Backward | Z | - | button 4 | same |
| Forward and backward together | brake | | | CONFIRMED (0x4267d0) |
| Strafe sideways, up, down | Alt + arrows | Alt + move | button 3 + stick | same |
| Fire | Space | left button | button 1 | same |
| Weapons | 1 to 6 | click tab | "select weapon": next working weapon | CONFIRMED (0x4267d0) |
| Sensors active or passive | TAB | click switch | free button | CONFIRMED |
| Lock or release target | T | menu | - | CONFIRMED (0x4253a0) |
| Map | M | click map button | - | CONFIRMED |
| Look left, right, back | - | - | hat | CONFIRMED (0x4245f0) |

- The arrow keys always switch the mouse and the joystick control off. Right click switches mouse control on and off; F6 the joystick. The secondary message "Keyboard" or "Joystick" confirms a joystick change. CONFIRMED (0x4267d0, 0x45eaa0)
- Input is smoothed in steps of 0.1 s. Turn keys: the wanted turn value moves 15 % toward the key each step and drops to 0 on release; the applied value then moves 22 % toward the wanted one. Pitch keys: 28 % per step, 0 on release. CONFIRMED (0x4267d0)
- With mouse control off and no mouse movement for 10 s the mouse pointer disappears. CONFIRMED (0x45dbb0)
- Quirk: because of a mix-up of key codes the original also accepts numeric pad 1 as forward and F11 as backward. CONFIRMED (0x426510)

## 8. Camera views

| View | Detail | Status |
|---|---|---|
| Inside | from the tank, default | CONFIRMED (0x4224b0) |
| Outside | behind and slightly above; I key. The change is a 1 second glide | CONFIRMED (0x4267d0); exact distance not determined |
| Hat | within 45 degrees of front: normal; 45 to 135: left or right; beyond: back. The name (Left view, Right view, Rear view) is written at x=10, 20 pixels above the bottom; HUD instruments are hidden | CONFIRMED (0x4245f0, 0x45e900, 0x422b70) |
| Map | see map.md | |
| Destroyed | stays at the place of destruction | CONFIRMED (0x4267d0) |
| Landed (multiplayer) | looks at the base | CONFIRMED (0x4267d0) |

## 9. Messages on the HUD

Two lists, CONFIRMED (0x421500, 0x42fee0, 0x42fe00, 0x45e900), both in `BigHudFont`, newest at the bottom, up to 5 lines:

| List | Place | Each line stays |
|---|---|---|
| primary | centred, bottom edge 40 pixels above the middle of the screen | 5 s |
| secondary | x=10, y=3 (under the chat box or training panel) | 2 s |

Colours come from `PrimaryMsgColor` and `SecondaryMsgColor` of the mission file. CONFIRMED (0x4f2f54, 0x459150)

| Message | List | When | Voice or sound | Status |
|---|---|---|---|---|
| "<weapon> selected" | S | weapon changed | `WrapperWeaponSel2` click | CONFIRMED (0x425f60) |
| no rockets, missiles or mines left; rail gun, plasma or designator not functional | S when selecting, P when firing | weapon unusable | | CONFIRMED (0x4253a0, 0x425fa0) |
| "Enemy sensors are tracking you" | S | checked every 25.6 s while an enemy sees the player | `Alarm04` | CONFIRMED (0x4267d0) |
| "Keyboard" / "Joystick" | S | control device changed | | CONFIRMED |
| <side> armor plate depleted | P | a plate reaches zero | | CONFIRMED (0x425c70) |
| partial damage to <device>; <device> destroyed | P | hit on power plant, engine, sensor, stealth, rail gun, plasma, designator, rockets, missiles, mines | | CONFIRMED (0x425c70) |
| "No missile launchers available" | P | designator fired without a launcher | | CONFIRMED (0x426040) |
| "Missile destroyed by enemy satellite" | P | long range missile shot down over enemy sensors | `IngameMissileDestroyed` | CONFIRMED (0x426020) |
| Fire at Will, Group Fire, Cover Me, Cease Fire | P | order given and at least one wingman in formation | `IngameFireAtWill`, `IngameGroupFire`, `IngameCoverMe`, `IngameCeaseFire` | CONFIRMED (0x425310) |
| "There are no wingmen in formation" | P | order given, none listens | `IngameNoWingmen` | CONFIRMED (0x425310) |
| <name>: target destroyed / destination reached / no weapons to attack ... ; "Returning to formation" | P | wingman reports | | CONFIRMED (0x41a530, 0x419550, 0x418750) |
| <name> was killed | P | wingman lost | | CONFIRMED (0x41aab0) |
| mission texts | P | trigger action Text; action Voice plays a file only | mission file | CONFIRMED (0x41fbd0) |
| own win text, or "Mission completed!", then "Press 'F' to finish" | P | 4 s after victory and once out of combat | `IngameMissionCompleted` or own voice | CONFIRMED (0x433b50) |
| "Can't engage autopilot while still in battle!" | P | F while in combat | | CONFIRMED (0x4263d0) |
| "Press L to land", "Landing is not possible here" | P | multiplayer.md | | CONFIRMED |
| "Exercise completed!" | P | training.md | `IngameExerciseCompleted` | CONFIRMED |

Combat test for finishing: an enemy tank stays on the formation's list of opponents for 15 seconds after its last contact. CONFIRMED (0x426350)
Finishing: F hands the tank to an autopilot that heads for the nearest own base (without a base the controls are simply released) and the report opens at once on top of the picture. CONFIRMED (0x4263d0, 0x433b50, 0x45dbb0)

Goals: if the mission file has a trigger action Win or Retreat, only the triggers decide. Otherwise the program checks every 2 seconds: a side is beaten when all its targets are destroyed,
or, if it had no targets, when all its tanks are (and RegenerateTanks=0). The player wins when all other sides are beaten, or one side that has EndIfDefeated=1. CONFIRMED (0x45da60, 0x4203e0)
If the player's own side is beaten, the reasons shown are "all targets destroyed" and "all tanks destroyed" with voices `IngameAllTargetsDestroyed`, `IngameAllTanksDestroyed`. CONFIRMED (0x4203e0)

## 10. Saving

| Rule | Detail | Status |
|---|---|---|
| When | any time in a single player battle, also in combat. Not in training or multiplayer | CONFIRMED (0x45bef0, 0x459a60) |
| Campaign | `Campaign Savegames\<name>.sav`: a 420 byte pilot record with checksum (name, rank, difficulty, missions done, a rating per mission, medals), followed by the battle if saved in battle | CONFIRMED (0x453aa0, 0x453670) |
| Automatic save | `$autosave.sav` in the same folder; written after each completed mission, on New Campaign and on leaving the Campaign screen; loaded when the screen opens; hidden in lists | CONFIRMED (0x453a40, 0x44f3b0, 0x4534a0, 0x453060) |
| Single scenario | written into the scenario's own .sce file as a `#Savegame` section with a name | CONFIRMED (0x497000, 0x497210) |
| Names | typed by the player, up to 31 characters in the file; list entry `<new>` makes a new one, an existing name overwrites | CONFIRMED (0x453670, 0x47ee70) |
| Validity | checksum of the save, and checksum of the scenario. A changed scenario makes its battles invalid; a campaign file then still loads, without the battle | CONFIRMED (0x453670, 0x497000) |
| Loading a campaign save made in battle | goes straight into the battle, also from the Campaign screen | CONFIRMED (0x44f3b0), MANUAL |
| Content of a battle save | a snapshot: difficulty, number of saves, battle time, the three computer planners, statistics, waiting replacement tanks, all objects, win state and messages. A field for recorded input exists too, but only a developer recording mode fills it | CONFIRMED (0x45bc40, 0x41f6b0, 0x41f060, 0x421500) |
| Counting | one number per battle, starts at 0, plus 1 for each save, stored in the save. Loading takes over the number in the file; Restart sets it to 0 | CONFIRMED (0x45bd50, 0x45b540, 0x4597d0) |
| Effect | only the saving bonus in section 5: 0 saves 50 %, 1 save 25 %, more 0 | CONFIRMED (0x45d150) |
