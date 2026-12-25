# The scenario editor

What the original's editor (version 1.0) does, seen by using it and from the printed manual, chapter 9, and
what this engine does differently. Everything is laid out on a 640x480 screen; coordinates are its pixels.

## 1. Getting in and out

- *Single Scenario*, *Edit Scenario* opens the editor on the scenario that is selected there.
- *File*, *Exit* goes back. If anything was changed, a window titled *Warning* asks *Save changes?* with the
  buttons *Yes*, *No* and *Abort*, and a cross that does the same as *Abort*. *New* and *Load* ask the same.

## 2. The screen

- `ScenarioEditorBackground` fills the screen. Its frame is drawn in the picture.
- Title: `Scenario: ` in light blue and the name in white, from x 45 at y 64 (middle of the text); `Edit: ` and the
  side, from x 414. A new scenario is called *Untitled*.
- Menu names at y 96: *File* x 56, *Edit* 92, *View* 132, *Object* 178, *Pilot* 235. The open one is blue.
- The map: x 44 to 519, y 110 to 435. Outside the planet it shows the border texture, as the battle's map does.
- Round buttons: left (391, 96), right (513, 96), centre (546, 96), up (546, 128), down (546, 252), information
  (537, 352), closer (537, 385), farther (537, 417). A thumb between left and right, and one between up and down,
  shows where the view is on the planet; they can be dragged. Information is grey when nothing suitable is selected.
  They are `SBLeftArrow`, `SBRightArrow`, `MapCenter`, `SBUpArrow`, `SBDownArrow`, `MapInfo`, `MapZoomIn`, `MapZoomOut`,
  `SBHorThumb` and `SBVerThumb`; frames are plain, pointed at, pressed and grey. The map's frame covers the first two and
  the thumb between them from y 105 down.
- The thumbs' left and top edges go from x 412 to 484 and from y 149 to 221.
- The zoom buttons are grey at the limits: 3, and the largest at which the whole planet fits the map (not below -3).
- All text is `SmallFont`. The editor makes no sounds.
- The name of what is under the pointer, or being carried, is at the bottom left of the map (53, 421), white.

## 3. Menus

| Menu | Items |
| --- | --- |
| File | New, Load, Save, Summary, Exit |
| Edit | United System, Halon Empire, Earth Alliance (a dot marks the one being edited) |
| View | Disclose Map `D` (ticked when on), Options `O` |
| Object | New Installation », New Tank », Target `T` (ticked when on), Info `I`, Delete `Del` |
| Pilot | Federation », Tank », New Wingman » |

- A menu is a white panel with a shadow and dark blue text; keys are in a column on the right. The open submenu's
  item is blue. Items that can't be used are grey: *Target*, *Info* and *Delete* with nothing selected.
- A click opens a menu; then titles and submenus follow the pointer. A click elsewhere closes it, one on its own title
  doesn't. `F10` opens *File*, and arrow keys move through it.
- *Target* is for what is hostile to the pilot only. *Info* and *Delete* are also for wingmen, and none are for the pilot.
- *New Installation* lists the side's six buildings with `Alt+1` to `Alt+6`: Sensor Tower, Weapons Bunker, Command
  Center, Missile Launcher, Tank Depot, Space Transport, each with the side's prefix as elsewhere in the game.
- *New Tank* lists the side's tanks with `1` to `7`. *Pilot*, *Tank* and *New Wingman* list the tanks of the pilot's
  side, without keys; a dot marks the pilot's own.

## 4. On the map

- Symbols are those of the battle's map. The side being edited is green, the others in their hostile colours. Targets
  have the red disc behind them. The pilot is a grey arrow. The selected object has white corners round it.
- It opens at zoom 0 with the pilot in the middle and selected, and edits the pilot's side. *Disclose Map* stays as it was.
- Unless *Disclose Map* is on, ground out of reach of the edited side's sensors is dark. Only sensor towers count here, with
  their 153600 units; tanks and other buildings uncover nothing, unlike in battle.
- The convex outline around the buildings of each side not being edited, if it has three, is tinted red as in map.md, 3.
- The pilot is called *Player*. What is pointed at is lit, whichever side it's on.
- Only objects of the side being edited can be selected and moved, and the pilot. Wingmen have the side that was edited when
  they were added, or the pilot's once loaded. Pressing selects; a click on empty ground changes nothing. Changing sides or
  deleting goes back to the first object, usually the pilot.
- A new object hangs on the pointer until a press on the map puts it down; it is then selected if
  the pilot was before (else what was selected stays so). A press outside the map does nothing, and a window drops it. Choosing another kind meanwhile
  swaps it.
- Dragging an object moves it. Dragging empty ground scrolls the map. One press of a scroll button moves the view by
  2 % of its size, and holding it repeats that about 14 times a second. Arrow keys do the same. `+`, `-` and `.` (centre)
  work as the buttons do; the mouse wheel does nothing. The middle of the view stays on the planet.
- A thin dotted line joins each wingman to the pilot. The name shown for one is *Wingman*.
  The line is left out while either end is dragged.
- Choosing a sixth wingman gives the message *Too many wingmen*.
- A pilot who changes sides gets the first tank of the same class.
- *Escape* always acts as *Exit*.

## 5. Windows

- **New Scenario:** the files in `Scenario Templates`, six rows at a time, with scroll buttons. **Load Scenario:** the
  same for scenarios. **Save Scenario:** the same, with a last row `<new>` that takes a name.
- **Scenario Options**, one set for all sides: a box for the description, *Regenerate tanks*, *Installation
  regeneration time* (a slider: *Instant*, 15, 30 and 45 seconds, 1 to 29 minutes, *Off*), *Disclose targets*,
  *Disclose installations*, *Disclose vehicles*, and *OK*. The cross leaves everything as it was.
- **Scenario Summary:** the description, and with *More* the table that the battle's summary has.
- **Object Info:** the information page about the selected kind of object, with its turning model.

## 6. What it writes

Windows line ends. The sections, in order: `#Description`, `#Map`, `#Player`, `#Wingmen`, then for each side
`#Federation`, `#TOC` (always with the usual tendencies), its installations and its vehicle groups. Every tank becomes
a group of its own, with a name made of its type and a number, such as `TTB1-101`, and a building likewise.

A description is broken after spaces into quoted lines of up to about 70 characters, with `\"` and `\n`.
A backslash typed into it is lost on loading again.

Each tank of a group, and each wingman, ends at a blank line: a key may not appear twice without one
between, and unknown keys stop the file from loading (`Coords=` in a wingman is one). A wingman may
have a `Location=`, but the editor shows all of them in a formation of its own, and saves no place for
one that was moved. It allows five. A side with nothing on it gets no section.

Scenario Options are one set in the editor, taken from the last side in the file and written to all.
Changing the pilot's side gives the pilot the new side's tank of the same class (`UTB` to `MTB`, `TTH`
to `MTH1`); wingmen change side and keep their tanks. *Target* is offered only for objects hostile to
the pilot; marks already there stay when the side changes. The *Too many wingmen* window is titled
`Scrnario`.

It writes only what it knows. **Loading a campaign mission and saving it loses** the briefing, debriefing, bonuses,
actions, triggers, plans, paths, places, the score to beat, and the names and skill of wingmen.

## 7. What this engine does differently

- **Nothing is lost.** Only lines that belong to what was edited are changed. Comments, triggers and everything
  else stay as they were, byte for byte.
- **A moved wingman keeps its place**, as `Location=` naming a `#Location` of its own (`Wingman-1`),
  which the original accepts.
- **Only the options that were changed are set for all sides.** Missions whose sides differ in the others keep
  that.
- **The game's own files stay as they are.** Scenarios are saved in a folder of the player's own, and one with the same
  name takes the place of the original's in the lists.
- **A group of several tanks stays a group**, as orders and triggers may name it. Moving or marking one of its tanks
  does the same to all; deleting takes away one.
- **Controllers work** (below), and buildings and the pilot can be turned. The original has neither. Scenario files have
  no heading for other tanks.
- **Smaller things:** the wheel zooms; a new object is always selected; wingmen can be selected whichever side is edited; `R` and
  `Shift+R` turn what is selected by 22.5 degrees; *Escape* puts away a carried object, then a menu, then the selection, and
  only then exits. The original centres a few pixels off.
- Multiplayer scenarios can't be edited yet.

### By controller

| On the map | Does |
| --- | --- |
| Right stick | Moves a drawn pointer, at the speed of the battle's map |
| Left stick | Scrolls the map |
| LB / RB | Zoom out / in |
| A | Selects; held, drags an object or the ground; puts down a carried object |
| B | Drops a carried object; held 0.6 s, deletes the selection; pressed briefly, deselects; with nothing selected, *Exit* |
| X | Target |
| Y | Opens *Object*, *New Tank*, on the first tank |
| Menu | Opens *File* |
| View | *Object Info* |
| D-pad left / right | Turns the pilot or a building |
| D-pad up / down | Selects the last / next of what can be selected, in the file's order, and takes the pointer to it |

- The pointer slows over what can be picked, and A takes such a thing within 12 pixels. While something is dragged or
  carried it stays on the map, and pushing it at an edge scrolls.
- The pointer is drawn only on the map. It and the mouse's take over from each other as each is used.
- In menus the d-pad or left stick moves, A chooses, B closes one level and LB / RB go to the menu before or after.
- Windows work as the game's others do. In the description box the d-pad moves the cursor, and B, or down from the last
  line, leaves; A types no line break. Typing needs a keyboard (or Steam's on-screen one).
