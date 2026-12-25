# Guided training mission: specification

Every item is marked CONFIRMED (read directly, with function address or file) or GUESS.
Addresses refer to the original program (image base 0x400000). "Tick" means one simulation step.
The simulation runs in fixed steps of 100 ms (10 per second) - CONFIRMED (0x433b50).

## 1. What the training mission is made of

| Item | Detail | Status |
|---|---|---|
| Battle file | `training.sce` in the game folder, loaded like any single scenario | CONFIRMED (0x459150) |
| Lesson script | `training.ini` in the game folder, read once when the battle screen opens | CONFIRMED (0x459a60 opens it, 0x465a80 reads it) |
| Player | BCC 110 Talon (rail gun and missiles), United System, start 100610,195249, heading 125 | CONFIRMED (training.sce) |
| Friendly object | one US weapons bunker at 141312,158720, heading 330. It doubles as the checkpoint | CONFIRMED (training.sce, 0x422b70) |
| Enemy tanks | three single tanks, AI level 0: Strifer 181331,178941; Throttler Mk II 89513,130132; Annihilator 116052,91816 | CONFIRMED (training.sce) |
| Enemy buildings | sensor towers 156157,196605 and 90535,108796; command center 153426,101457 | CONFIRMED (training.sce) |
| Planet | Terenor by day; music tracks 5,6,7,8,4 | CONFIRMED (training.sce) |

There are no targets, plans or triggers in the file, so the battle cannot be won or lost by objectives.

## 2. The training.ini language

### 2.1 File layout - CONFIRMED (0x465a80)

- Read line by line. Anything from `//` to the end of a line is a comment. A line that is empty after removing
  a comment is skipped completely; a line that was empty without a comment is kept as an empty text line.
- Leading spaces and tabs are ignored only when looking for `#`. Text lines are stored exactly as written,
  including the two spaces that start each paragraph in the shipped file.
- A line starting with `#` opens a new step. If the next non-blank character is `!`, the step is a WAIT step.
  The rest of that line is the option list (at most 255 characters, trailing blanks removed).
- All following lines up to the next `#` are the text of the step, joined with line breaks (total limit 2047 characters).
- Text before the first `#` is ignored. A last step is kept only if it has some text.
- A file without any step is a fatal error that names the file.

### 2.2 Option list - CONFIRMED (0x420090)

- Options are separated by commas; blanks around each are trimmed. Names are compared in full
  (43 characters at most).
- `name=0` or `name=1` sets a switch. Only the digits 0 and 1 are recognised.
- A bare `name` starts one of the completion tests.
- An unknown name of either kind is a fatal error that quotes it.
- The list runs when its step first becomes current, and never again.
- Running a list first clears the "exercise completed" flag. A step with an empty list runs nothing.
- Switches keep their value in later steps until another step changes them.

### 2.3 Switches

Default is the value at battle start, before step 1 (reset in 0x421500).

| Name | Default | Effect of 1 | Effect of 0 | Status |
|---|---|---|---|---|
| `tank_controls` | 1 | normal | Every tank key is ignored (weapon choice, sensors, view, lock, joystick toggle), all steering, thrust and fire input is zeroed each tick, and the HUD weapon tabs and sensor switch cannot be clicked | CONFIRMED (0x4253a0, 0x4267d0, 0x422b70) |
| `radar` | 1 | normal | The sensor display shows no objects at all, and no on-screen locks are fed from it. The waypoint arrow still works | CONFIRMED (0x422b70) |
| `map` | 1 | normal | The map cannot be opened by key, menu or HUD button. If it is open it is closed at once | CONFIRMED (0x459740, 0x45dbb0, 0x462230) |
| `third_person` | 1 | normal | The I key does not change between inside and outside view | CONFIRMED (0x4253a0) |
| `weapon_firing` | 1 | normal | The fire input is cleared every tick; weapons can still be selected | CONFIRMED (0x4267d0) |
| `unlimited_human_ammo` | 0 (1 on Easiest) | the player's shots do not use up ammunition | normal use | CONFIRMED (0x436f00, 0x421500) |
| `cpus_immobile` | 0 | all computer tanks have their steering, thrust and fire input zeroed each tick, so they float in place | normal | CONFIRMED (0x41abc0) |
| `turret_fire_disabled` | 0 | weapons bunkers never look for a target | normal | CONFIRMED (0x415b80) |
| `checkpoint` | 0 | starts the checkpoint exercise, see 2.4 | no checkpoint | CONFIRMED (0x422b70) |
| `set_human_sensors` | - | not a stored switch: puts the player's sensors in active mode now | puts them in passive mode now | CONFIRMED (0x435d20) |
| `wait_for_sensor_value` | none | completion test for active sensors | completion test for passive sensors | CONFIRMED (0x4267d0) |

### 2.4 Completion tests

When a test succeeds it is switched off, the "exercise completed" flag is set, the primary message
"Exercise completed!" is shown and the voice `IngameExerciseCompleted.wav` is played.
If the flag was already set, nothing is shown or played a second time.

| Option | Exact test | Checked | Status |
|---|---|---|---|
| `checkpoint=1` | Horizontal straight-line distance (height ignored) from the player to the checkpoint building is below 10240 world units | when the picture is refreshed after a tick | CONFIRMED (0x422b70) |
| `wait_for_sensor_value=N` | the player's sensor mode equals N (1 active, 0 passive). Being in that mode already counts | every tick | CONFIRMED (0x4267d0) |
| `wait_missile_to_railgun_switch` | the selected weapon goes directly from missiles to rail gun, by key, HUD click or joystick cycling. Passing through another weapon does not count | at the moment of switching | CONFIRMED (0x4253a0, 0x422b70, 0x4267d0) |
| `wait_some_enemies_destroyed` | the player's federation has destroyed at least one tank AND at least one installation. The totals count from battle start, not from the start of the step | every tick | CONFIRMED (0x4267d0, counters written in 0x431fd0) |
| `wait_for_reversing` | 31 ticks (3.1 s) in which the combined thrust input is below -0.2. The ticks add up; pauses do not reset the count. Holding forward and reverse together (which means "brake") does not count | every tick | CONFIRMED (0x4267d0) |
| `wait_for_strafing` | 41 ticks (4.1 s) with strafe held and the larger of the sideways and up/down inputs above 0.2 in size. The ticks add up; pauses do not reset the count | every tick | CONFIRMED (0x4267d0) |
| `wait_map_to_normal_switch` | the map was open and is now closed | every picture | CONFIRMED (0x423a70) |

Checkpoint choice: the program does not use a name. It looks through all standing installations and takes the one
with the largest heading value. In training.sce that is the US bunker (330). A remake may simply mark that bunker.
With no installation left the original stops with an error. CONFIRMED (0x422b70).

While the checkpoint exercise is on, the sensor display's waypoint arrow points to that building and the building is added
to the display even if `radar=0`. CONFIRMED (0x422b70). It appears as a green dot because it is a friendly building.

At other times the arrow points to the nearest enemy object marked as a target. There are none here,
so no arrow is shown. CONFIRMED (0x422b70, training.sce).

## 3. How steps advance - CONFIRMED (0x465e60, 0x466300)

- Step 1 becomes current when the screen opens and its options run at once.
- Ordinary step: the player presses ENTER. The next step opens and its options run.
- WAIT step: ENTER does nothing until the test has succeeded. In practice the step advances by itself
  as soon as the flag is set.
- Every advance plays the interface sound `WrapperMenuSelect`.
- There is no way back to an earlier step and no way to skip a wait step.
- ENTER on the last step ends the battle at once and returns to the main menu. There is no report, rating or debriefing.
- The script has no voice-over for its texts. The only voice is the "exercise completed" one.

## 4. How the text is shown - CONFIRMED (0x465d70, 0x465e60, 0x466070) unless marked

- A panel at the top left of the screen, across the full screen width, starting at y=0. It is redrawn over the battle.
- Fill: black at about 42 % strength (0x6c of 255). The lower edge is a thin bevel built from light grey and dark lines.
- Font: `MediumFont` (12 pixels high in Wrapper.dat). Text starts 5 pixels from the left and 3 pixels from the top.
- Panel height is the wrapped text height plus 6 pixels, so it changes with each step.
- Word wrap at panel width minus 10 pixels; at most 194 characters per line and 20 lines. Line breaks in the file are kept.
- Colours: normal text light grey (B6B7B7); the instruction in orange (F4B325).
  - WAIT step: the last paragraph of the text is the orange instruction.
  - Ordinary step: an extra orange line is added, telling the player to press ENTER to continue, or to finish on the last step.
- Secondary HUD messages (upper left) move down so that they start 6 pixels below the panel. CONFIRMED (0x45e900)
- The in-battle menu bar is drawn above the panel when it is opened. CONFIRMED (layer order in 0x459a60)

## 5. Differences from a normal single player battle

| Item | Training | Status |
|---|---|---|
| Game menu | only Exit (Ctrl+X); no save, load, restart, pause, finish or summary | CONFIRMED (0x459a60) |
| Other menus | View, Options, Weapon and Misc as usual; no Wingmen menu | CONFIRMED (0x459a60) |
| Victory and defeat checks | not run, and the report windows never open | CONFIRMED (0x45da60, 0x45dbb0) |
| Computer planning (TOC) | the planner still runs, but the tanks cannot move | CONFIRMED (0x45da60, 0x41abc0) |
| Death of the player | no "failed" window opens; the player has to use Exit. Dying is unlikely because nothing shoots | GUESS from 0x45dbb0 |
| Game pauses when the program loses focus or a dialog opens | same as single player | CONFIRMED (0x45dbb0) |

## 6. Steps in the shipped file - CONFIRMED (training.ini)

W = wait step. "Locked" lists what the player cannot do during the step.

| # | W | Options | Text is about | Ends when | Locked |
|---|---|---|---|---|---|
| 1 | | controls, map, third person, radar and firing off; unlimited ammo on; computer tanks and bunkers disabled | welcome, how to leave the lesson, note about the menu | ENTER | everything except menus |
| 2 | | none | how hover tanks float and steer | ENTER | everything except menus |
| 3 | W | `tank_controls=1, checkpoint=1` | turning and thrust by keyboard, mouse and joystick; fly to the green dot | within 10240 units of the bunker | firing, map, outside view, radar contacts |
| 4 | W | `radar=1, checkpoint=0, set_human_sensors=0, wait_for_sensor_value=1` | sensor display colours, active and passive sensors, TAB | sensors made active | firing, map, outside view |
| 5 | W | `wait_missile_to_railgun_switch` | weapon tabs and keys 1 to 6 | missiles, then rail gun | firing, map, outside view |
| 6 | W | `wait_some_enemies_destroyed, weapon_firing=1` | aiming and firing; destroy one tank and one installation | one of each destroyed | map, outside view |
| 7 | W | `wait_for_reversing` | reverse thrust with Z | 3.1 s of reversing | map, outside view |
| 8 | W | `wait_for_strafing` | strafing with ALT | 4.1 s of strafing | map, outside view |
| 9 | | none | speed and energy bars | ENTER | map, outside view |
| 10 | | none | status indicator and damage colours | ENTER | map, outside view |
| 11 | W | `map=1, wait_map_to_normal_switch` | the tactical map and its info line | map opened and closed | outside view |
| 12 | | none | short notice that training is complete | ENTER, back to main menu | outside view |

Notes:
- The outside view is never unlocked again in the shipped script. CONFIRMED (training.ini)
- Unlimited ammunition stays on from step 1 to the end. CONFIRMED (training.ini)
- In step 6 the text asks for the rail gun on the tank and missiles on the building, but any weapon counts. CONFIRMED (0x4267d0)
