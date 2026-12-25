<p align="center"><img src="docs/banner.png" alt="Thunder Brigade: unofficial native remake of the 1998 hovertank game, for Linux, SteamOS and Steam Deck"></p>

<h1 align="center">Thunder Brigade</h1>

<p align="center"><b>Play the 1998 hovertank game <i>Thunder Brigade</i> natively on Linux, SteamOS and Steam Deck.</b><br>
No Wine, no Proton, no Windows. Bring your own copy, from the original CD or the ZOOM Platform release.</p>

<p align="center"><img src="docs/gameplay.webp" alt="Gameplay: hovertank battles on Enora, Yazz and Aquarion" width="720"></p>

Remember *Thunder Brigade*, by Bluemoon Interactive, published by Interactive
Magic and later sold by Midas in budget double packs? This is a fan-made engine,
written from scratch, that loads the original planets, tanks, missions, music and
voices, and adds widescreen, sharp interface art up to 4K, and modern controllers.

![The main menu and a mission briefing](docs/menus.jpg)

## Get playing

**1. Have the game.** Nothing from it is included here. Any of these will do:

| Your copy | What to import |
| --- | --- |
| [ZOOM Platform](https://www.zoom-platform.com/product/thunder-brigade) download (DRM-free) | The installer `.exe` |
| Original 1998 CD | A raw image of the disc: `.img`, `.bin` or `.cue` |
| Already installed somewhere | The game's folder |

The CD's music is in audio tracks, which a plain `.iso` leaves out, so use a raw
image of the whole disc if you want it.

**2. Get this engine.** Download it from [Releases](../../releases), or [build it](#build).

**3. Import your copy, once,** then play:

    ./thunder-brigade import ~/Downloads/your-copy.exe
    ./thunder-brigade

Installers and CD images are unpacked to `~/.local/share/thunder-brigade`
without being run. An installed folder is read where it is.

### Steam Deck, ROG Ally and other handhelds

Import your copy in desktop mode, then use *Add a Non-Steam Game* and pick
`thunder-brigade`. Leave Proton off and use Steam's *Gamepad* template.

| Control | Action | Control | Action |
| --- | --- | --- | --- |
| Left stick | Thrust and strafe | A / B | Hover up / down |
| Right stick | Aim | X | Sensors on / off |
| RT / LT | Fire / precise aim | Y | Next target |
| LB / RB | Select weapon | D-pad | Wingman commands |
| Right stick click | Change view | Menu / View | Pause / finish mission |
| Left stick click | Toggle map | | |

On the map the right stick moves the pointer, LB / RB zoom, A selects a wingman and
then gives an order, and B goes back. The left stick still drives.

Any controller Steam knows works, and can be remapped. Mouse and stick aim add
together, so binding gyro to *mouse* works alongside the sticks.

### Keyboard and mouse

| Control | Action | Control | Action |
| --- | --- | --- | --- |
| W A S D | Thrust and strafe | Space / Ctrl | Hover up / down |
| Mouse | Aim | Tab | Sensors on / off |
| Left / right button | Fire / precise aim | T | Next target |
| Q / E, or 1 to 6 | Select weapon | F5 to F8 | Wingman commands |
| I | Change view | P / F | Pause / finish mission |
| M | Toggle map | + / - | Zoom the map |

On the map, click a wingman or their status line, then a target, a place to fly to, or
your own symbol to call them back. A click on the small view closes the map.

### Windows

There's no Windows version yet: it has only been built and tried on Linux.

## What works

This is an early version. The campaign can be played, but it hasn't been tuned
against the original or tested widely.

| Works | Missing or different |
| --- | --- |
| All 12 planets, tanks, buildings and wrecks | Water animation, moving parts, some multi-part buildings |
| 30-mission campaign with ranks and medals, 8 single scenarios, instant action | Guided lessons in the training mission |
| Mission scripts, enemy plans, wingmen, all six weapons | Damage, handling and enemy skill are estimates, not the original's numbers |
| Main menu, voiced briefings and debriefings, difficulty levels, map view with wingman orders | Mission editor, saving in mid-battle |
| Original sound effects, speech and music | Films |
| Controllers, rumble, mouse and keyboard | Multiplayer, native Steam Input actions |

Not working on your copy? Please open an issue saying which edition you have, and
paste the output of `thunder-brigade survey`.

## Build

Needs Rust, CMake, a C compiler, and SDL's Linux headers. On Debian or Ubuntu:

    sudo apt install build-essential cmake pkg-config libx11-dev libxext-dev libxrandr-dev libxcursor-dev libxi-dev libxfixes-dev libxss-dev libxtst-dev libxkbcommon-dev libwayland-dev libdecor-0-dev libegl-dev libgl-dev libasound2-dev libpulse-dev libpipewire-0.3-dev libudev-dev libdbus-1-dev
    cargo build --release
    cargo test

## How it was made

By studying the data files and the printed manual. The game's program was not
disassembled or decompiled. The file formats are written up in
[FORMATS.md](FORMATS.md).

**Contributing:** please don't submit game files, extracts from them, or code
derived from disassembling the original.

## Legal

A noncommercial fan project, not affiliated with or endorsed by the game's
developer or publishers. *Thunder Brigade* and its art, sound and names belong to
their owners; the images above show the original art. The engine's own code is
under the [MIT licence](LICENSE), which doesn't cover anything from the game.
