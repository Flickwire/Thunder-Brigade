# How the original behaves

Notes from studying *Thunder Brigade* (1998): its data files, its manual, the game
running, and its program. They are the specification this engine is written from.

| File | Covers |
| --- | --- |
| [combat.md](combat.md) | Weapons, damage, energy, tank handling |
| [world.md](world.md) | Sensors, buildings, bases, mission scripts, scoring, cameras |
| [ai.md](ai.md) | Commanders, groups, computer tanks, wingmen |
| [looks.md](looks.md) | Shots, explosions, light, shadows, sounds |
| [map.md](map.md) | Battle map, orders, briefing map |
| [ui.md](ui.md) | Menus, controls, messages, films, saving |
| [training.md](training.md) | The guided training mission |
| [multiplayer.md](multiplayer.md) | Multiplayer, which isn't built yet |

File formats are in [FORMATS.md](../../FORMATS.md).

**How sure they are:** CONFIRMED was read directly, MANUAL comes from the printed manual,
and GUESS is inferred. The code is the better guide where it differs, since some points
were corrected while building.

**Addresses** such as 0x433b50 are in the original CD's `TBrigade.exe`, loaded at 0x400000.
ZOOM's copy is packed, so they don't apply to it as it is. SHA-256 of the CD's:

    b17b87c9e86abaaf9aa6fcc53533f0dd99b5d8782bd498d0f75da231e162df97

**Adding to these:** write rules and numbers in your own words. Don't paste disassembly,
decompiled code, or text and data taken from the game.
