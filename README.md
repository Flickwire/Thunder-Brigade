<p align="center"><img src="docs/banner.png" alt="Thunder Brigade: unofficial native remake of the 1998 hovertank game, for Linux, SteamOS, Steam Deck and Windows"></p>

<h1 align="center">Thunder Brigade</h1>

<p align="center"><b>Play the 1998 hovertank game <i>Thunder Brigade</i> natively on Linux, SteamOS and Steam Deck.</b><br>
No Wine, no Proton, and an early Windows build. Bring your own copy, from the original CD or the ZOOM Platform release.</p>

<p align="center"><img src="docs/gameplay.webp" alt="Gameplay: hovertank battles on Aquarion, Flonares and Yazz" width="720"></p>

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
image of the whole disc if you want it. If yours has a file for each track, import
the `.cue`. Its films use an old format (Indeo), so they are converted as you import,
if you have [FFmpeg](https://ffmpeg.org) installed. Without it you get everything but
the films; install it and import again to add them.

**2. Get this engine.** Download it from [Releases](../../releases), or [build it](#build).

**3. Put your copy in *Downloads* and start `thunder-brigade`.** The first time, it
lists the copies it finds there. Pick one, with a controller, mouse or keyboard, and it's
set up and the game starts. *Choose a file* takes one from anywhere else; for an
installed game, choose its `TBrigade.exe`.

To change to another copy later, start it with `thunder-brigade setup`. Or do it all in
a terminal:

    ./thunder-brigade import ~/Downloads/your-copy.exe
    ./thunder-brigade

Installers and CD images are unpacked to `~/.local/share/thunder-brigade`
without being run. Your campaign, saves and scenarios are there too, in `player`. An installed folder is read where it is.

### Steam Deck, ROG Ally and other handhelds

Played on a ROG Ally with Bazzite, from the Flatpak and the ZOOM installer: a steady
120 frames a second, with sound, films and controls all working. Not yet tried on a
Steam Deck; please say how it goes.

The easiest way is the Flatpak. In desktop mode, put your copy of the game in
*Downloads*, then in Konsole:

    flatpak install https://flickwire.github.io/Thunder-Brigade/thunderbrigade.flatpakref

Then in Steam use *Add a Non-Steam Game*, pick *Thunder Brigade*, leave Proton off
and use the *Gamepad* template. Start it, in gaming mode if you like: the first time, it
finds your copy in *Downloads* and sets it up.

To change to another copy later, right-click *Thunder Brigade* in desktop mode's menu
and choose *Set up your copy*. You can also import one in Konsole:

    flatpak run io.github.flickwire.ThunderBrigade import ~/Downloads/your-copy.exe

It can only read your *Downloads* folder, and in desktop mode what you pick with
*Choose a file*. To use another folder, such as one on an SD card, for importing in
Konsole, first let it read that:

    flatpak override --user --filesystem=/run/media:ro io.github.flickwire.ThunderBrigade

The CD's films are converted as it's imported; the Flatpak has FFmpeg already. The
unpacked game, and your campaign and saves in the folder `player`, are in
`~/.var/app/io.github.flickwire.ThunderBrigade/data/thunder-brigade`, and settings
beside it in `config/thunder-brigade`.

It updates along with your other Flatpaks, in the system's app store or with
`flatpak update`. If you installed it from a downloaded `.flatpak` file, app stores may
not show it: uninstall it and install it as above. Your copy and campaign stay.

Without Flatpak, use *Add a Non-Steam Game* and pick `thunder-brigade`. Leave Proton
off and use Steam's *Gamepad* template. It sets up your copy in the same way.

| Control | Action | Control | Action |
| --- | --- | --- | --- |
| Left stick | Thrust and strafe | A / B | Hover up / down |
| Right stick | Aim | X | Sensors on / off |
| RT / LT | Fire / precise aim | Y | Next target |
| LB / RB | Select weapon | D-pad | Wingman commands |
| Right stick click | Change view | Menu / View | Menu bar / finish mission |
| Left stick click | Toggle map | | |

On the map the right stick moves the pointer, LB / RB zoom, A selects a wingman and
then gives an order, and B goes back. The left stick still drives.

In the scenario editor:

| Control | Action | Control | Action |
| --- | --- | --- | --- |
| Right stick | Pointer | Left stick | Scroll the map |
| A | Select, drag, put down | B | Back; hold to delete |
| X | Mark as target | Y | New tank |
| LB / RB | Zoom | D-pad | Turn; previous / next object |
| Menu | Menu bar | View | Object info |

In its menus, the d-pad or left stick moves, A chooses, B goes back and LB / RB change
menu.

Any controller Steam knows works, and can be remapped. Mouse and stick aim add
together, so binding gyro to *mouse* works alongside the sticks.

To change what the keys, mouse and controller buttons do, open *Options*, *Controls* in
the menu bar during a battle. A key that already had a use moves to the new one, and
*Default* sets everything back. Menus, the map and the scenario editor keep the buttons
above.

### Keyboard and mouse

| Control | Action | Control | Action |
| --- | --- | --- | --- |
| W A S D | Thrust and strafe | Space / Ctrl | Hover up / down |
| Mouse | Aim | Tab | Sensors on / off |
| Left / right button | Fire / precise aim | T | Next target |
| Q / E, or 1 to 6 | Select weapon | F5 to F8 | Wingman commands |
| I | Change view | P / F | Pause / finish mission |
| M | Toggle map | + / - | Zoom the map |
| Esc | Menu bar | F2 / F3 | Save / load |

The original's own keys are under *Options*, *Keyboard* in the menu bar; F1 lists the
ones in use.

On the map, click a wingman or their status line, then a target, a place to fly to, or
your own symbol to call them back. A click on the small view closes the map.

### Scenario editor

*Single Scenario*, *Edit Scenario* opens the selected scenario. *File*, *New* starts one on
any of the planets. It has the original's menus and keys, and also:

- **R** and **Shift+R** turn a building or your own tank.
- Nothing is lost: triggers, briefings and comments in a file stay as they are. The
  original's editor drops them.

Your scenarios are `.sce` files in the folder `player/scenarios`, beside the unpacked game.
To play one that somebody else made, put it there. Saving never changes your copy of
the game: a scenario with the same name as one of its own is used instead.

### Accessibility

Under *Options*, *Accessibility* in the menu bar, all off to begin with:

- **Distinct Colors:** friend and foe differ in blue and orange, and in shape, on the
  radar and the map. Damage shows by brightness.
- **Large Text:** letters and numbers in battle are about half as large again. Menus and
  briefings keep their size.
- **Captions:** spoken messages stay on the screen until the voice ends, on a dark
  ground, and the missile alarm is written out.

### Recordings

Turn on *Record Battles* under *Options* in the menu bar, and battles are recorded from
then on. *Recordings*, in the *Game* menu and in the campaign and scenario screens, plays
them again: from any tank or a free camera, slower, faster or paused. The last ten are
kept, and any that you save under a name.

They are small files, a few dozen KB each, in `recordings` beside the unpacked game. One
is a great help with a bug report. A recording needs the same mission file, and may play
differently in another version of the game, which it then says. To see if one still plays
the same without watching it:

    ./thunder-brigade watch --check "battle 1798245282-00.tape"

### Windows

Get `thunder-brigade-windows-x86_64.zip` from [Releases](../../releases) and unpack
it anywhere. Open `thunder-brigade.exe`, and it helps you to set up your copy, as above.
You can also drag your copy onto it: the ZOOM installer, a CD image, or the folder the
game is installed in, wherever that is. In a terminal, it's the same as on Linux:

    .\thunder-brigade import "C:\Program Files (x86)\Thunder Brigade"
    .\thunder-brigade

The prompt comes back at once, so wait for the line that starts with *Ready*.
Settings are kept in `%APPDATA%\thunder-brigade`, and the unpacked game and your
campaign, in the folder `player`, in `%LOCALAPPDATA%\thunder-brigade`.

**Not yet tried on real Windows.** It has been run under Wine, with software
rendering: importing, the menu and a mission work there. Real graphics drivers,
sound, controllers and dragging a file onto the program are untested, so please
report what you find. The program isn't signed, so Windows may warn about it.

## What works

Damage, handling, sensors, scoring and the computer's tanks follow the original's own
rules and numbers. It hasn't been played widely yet, so expect rough edges.

| Works | Missing or different |
| --- | --- |
| All 12 planets, tanks, buildings with working doors and turrets | |
| 30-mission campaign with ranks and medals, 8 single scenarios including instant action | Multiplayer |
| Mission scripts, enemy commanders, wingmen with orders, all six weapons | |
| The original's menus, voiced briefings and debriefings, map view, guided training | |
| Scenario editor, with scenarios that also work in the original | Editing multiplayer scenarios |
| Saving in battle, scenario ratings, volumes, and the original's key layout | Saves from the original can't be loaded |
| Original sound effects, speech and music | |
| Company logos, intro and ending films | Those on the original CD need [FFmpeg](https://ffmpeg.org) when you import it |
| Controllers, rumble, mouse and keyboard, all with controls of your choice | Native Steam Input actions are [experimental](#steam-input-actions-experimental) |

Made on purpose to be different: widescreen and high resolutions, smooth drawing at
any frame rate, mouse aiming, controller support, a zoom for precise aim, and an outside
view that stays above the ground.

Esc, Enter, Space or a click skips a film. To go straight to the menu every time, start
with `--nointro`, or set `DisableIntro=1` in the copy's `tbrigade.ini`.

Not working on your copy? Please open an issue saying which edition you have, and
paste the output of `thunder-brigade survey`.
If the game stopped by itself, add `error.log`, which is beside the unpacked game, and a
recording if you have one.

Too slow, or not smooth? Start the game with `--profile` (in Steam, add it at the end of
the *Launch Options*), play until it happens, and quit. Every battle then leaves a file in
the `profiles` folder, beside `error.log`, with the time each frame took and what it went
on. Add `--no-vsync` as well to see how fast it can go. It says which graphics card and driver you have, and nothing else about you. Attach
it to your issue.

## Build

Needs Rust, CMake, a C compiler, and SDL's Linux headers. On Debian or Ubuntu:

    sudo apt install build-essential cmake pkg-config libx11-dev libxext-dev libxrandr-dev libxcursor-dev libxi-dev libxfixes-dev libxss-dev libxtst-dev libxkbcommon-dev libwayland-dev libdecor-0-dev libegl-dev libgl-dev libasound2-dev libpulse-dev libpipewire-0.3-dev libudev-dev libdbus-1-dev
    cargo build --release
    cargo test

**On Windows:** install Rust, CMake, and Visual Studio's *Desktop development with
C++*, then run the same two commands.

**For Windows, from Linux:** this is how the version tried under Wine was built.

    sudo apt install mingw-w64 cmake
    rustup target add x86_64-pc-windows-gnu
    cargo build --release --target x86_64-pc-windows-gnu

### Steam Input actions (experimental)

Controllers already work through Steam without this. `cargo build --release
--features steam` adds the game's own list of actions, so that Steam shows *Fire* or
*Cover Me* to rebind instead of buttons. It needs Valve's library beside the
program: `libsteam_api.so`, or `steam_api64.dll` on Windows, from the Steamworks SDK
(1.59 or later). Without the library, or without Steam running, controllers work as
usual.

**This has never been run with Steam itself**, only with a stand-in for its library.
The game has no Steam app ID, so it borrows Valve's test app, 480, and Steam will say
you're playing *Spacewar*; set `SteamAppId` to use another. Valve's library has its own
licence, for people who have accepted the SDK's terms, so it isn't included here and
released builds don't have this option on.

## How it was made

**Made with AI.** Nearly all of the code and documentation here was written by Claude,
Anthropic's AI model, including the research into the original.

From the data files, the printed manual, and the original running side by side with
this engine. Its program was also disassembled and decompiled, to learn the rules and
numbers that can't be seen from outside, such as how damage is shared between armour
plates. No code from it is here: everything in this repository was written for it. The
file formats are written up in [FORMATS.md](FORMATS.md).
How the original behaves is in [docs/research](docs/research/README.md).

**Contributing:** please don't submit game files, extracts from them, or code
copied or translated from the original program.

## Legal

A noncommercial fan project, not affiliated with or endorsed by the game's
developer or publishers. *Thunder Brigade* and its art, sound and names belong to
their owners; the images above show the original art, box and logo. The engine's own
code is under the [MIT licence](LICENSE), which doesn't cover anything from the game.
