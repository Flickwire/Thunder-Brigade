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
- *New Installation* lists the side's six buildings with `Alt+1` to `Alt+6`: Sensor Tower, Weapons Bunker, Command
  Center, Missile Launcher, Tank Depot, Space Transport, each with the side's prefix as elsewhere in the game.
- *New Tank* lists the side's tanks with `1` to `7`. *Pilot*, *Tank* and *New Wingman* list the tanks of the pilot's
  side, without keys; a dot marks the pilot's own.

## 4. On the map

- Symbols are those of the battle's map. The side being edited is green, the others in their hostile colours. Targets
  have the red disc behind them. The pilot is a grey arrow. The selected object has white corners round it.
- Unless *Disclose Map* is on, ground out of reach of the edited side's sensors is dark.
- Only objects of the side being edited can be selected and moved. The pilot and wingmen can always be.
- A new object hangs on the pointer until a click puts it down; it is then selected. Choosing another kind meanwhile
  swaps it.
- Dragging an object moves it. Dragging empty ground scrolls the map. One press of a scroll button moves the view by
  2 % of its size.
- A thin dotted line joins each wingman to the pilot. The name shown for one is *Wingman*.
- Too many wingmen gives the message *Too many wingmen*.

## 5. Windows

- **New Scenario:** the files in `Scenario Templates`, six rows at a time, with scroll buttons. **Load Scenario:** the
  same for scenarios. **Save Scenario:** the same, with a last row `<new>` that takes a name.
- **Scenario Options**, one set for all sides: a box for the description, *Regenerate tanks*, *Installation
  regeneration time* (a slider: *Instant*, then seconds, *1 minute*, minutes, up to *Off*), *Disclose targets*,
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
- **Controllers work**, and buildings and the pilot can be turned. The original has neither. Scenario files have
  no heading for other tanks.
- Multiplayer scenarios can't be edited yet.
