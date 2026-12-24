# Hoverfront

A native Linux engine that plays the 1998 hovertank game *Thunder Brigade* from
your own copy. It needs neither Wine nor Proton, and is aimed at SteamOS and
other handhelds.

**You need the game.** Nothing from it is included here. The DRM-free edition
from ZOOM Platform is what this is developed against.

Unofficial, and not affiliated with or endorsed by the game's developer or
publishers. *Thunder Brigade* and other names belong to their owners.

## Status: early, playable

| Works | Missing |
| --- | --- |
| All 12 planets: height, colour, sky | Water animation, close-up ground textures |
| Tanks, buildings and wrecks | Moving parts, some multi-part buildings |
| All 39 single-player missions load; 9 have all their trigger logic | Timers, scores, sightings and plans in the other 30 |
| Original HUD art, fonts and explosions | Map, menus, briefings, campaign progress |
| Controllers, rumble, mouse and keyboard | Sound, music, saving, multiplayer |

Speeds and weapon loadouts come from the printed manual. Damage, handling and
enemy behaviour are placeholders to be tuned against the original.

## Play

Install the game once, so its files are unpacked, then:

    hoverfront import "/path/to/Thunder Brigade"
    hoverfront missions
    hoverfront play "enora landing"

`import` only remembers the path. Nothing is copied or changed.

### Steam Deck, ROG Ally and other handhelds

In desktop mode, import your copy, then use *Add a Non-Steam Game* and set the
launch options to `play "instant action"`. Leave Proton off. Use Steam's
*Gamepad* template.

| Control | Action | Control | Action |
| --- | --- | --- | --- |
| Left stick | Thrust and strafe | A / B | Hover up / down |
| Right stick | Aim | Y | Next target |
| RT / LT | Fire / precise aim | Right stick click | Change view |
| LB / RB | Select weapon | Menu / View | Pause / restart |

Steam Input is supported through its virtual gamepad, so any controller Steam
knows works and can be remapped. When Steam is managing the pad the engine uses
only a tiny deadzone, leaving yours in charge. Mouse and stick aim add together,
so binding gyro to *mouse* works alongside the sticks. Opening the overlay or
unplugging the pad pauses the game. The native `ISteamInput` action API needs a
Steam AppID, so it isn't used.

## Build

Needs Rust, CMake, a C compiler, and the X11, Wayland and udev headers SDL uses.

    cargo build --release
    cargo test

## How this was made

By looking at the data files and the manual. The game's program and libraries
were not disassembled or decompiled. File formats are in [FORMATS.md](FORMATS.md).

**Contributions:** please don't submit game files, extracts from them, or code
derived from disassembling the original.
