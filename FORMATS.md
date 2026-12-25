# File formats

Worked out from the data files, by comparing with the original while it runs,
and by reading its program for the rules. Little-endian unless noted.

## Archives (`CACH`)

`3dmodels.dat`, `sprites.dat`, `sound.dat`, `Wrapper.dat`, `Planets/*.lcs`, `*.dat`

| Offset | Type | Meaning |
| --- | --- | --- |
| 0 | char[4] | `CACH` |
| 4 | u32 | entry count, n |
| 8, 12 | u32, u32 | directory offset and size |

The directory is n × (u32 offset, u32 size), then (u32 id, zero-terminated name)
for the entries that have names.

## Packed planets (`.lcs`)

The `.dat` files are the same maps unpacked. Most ship zero-filled.

- **Map Info**: `0PAM`, u32, then x0, y0, x1, y1 in cells, then four levels of
  (first image entry, 1, border width, border height).
- **Entry 1**, tile table: i32 byte size, first row, row count; then per row
  first column, count, and that many entry numbers. Tiles are 64×64 cells. Rows
  may be shorter than the map.
- **Packed Height**: 12-bit greyscale sequential JPEG, one sample per cell.
  Height is sample − 512.
- **Height Correction**: run-coded, row by row; add byte − 128.
- **Entry 0**, roughness: 20 bytes a row. For each of five levels, how far a
  random step may go up and down, in height; then the same in shade. A step is up
  to 16384 / 2^(n / 2), and 26 means none.
- **Texture Info**, looks: per look u8 number, zero-terminated name, 32 × (u32
  position, u32 0xRRGGBB), 9 × u32 patchiness, u32 shift, f32 brightness. The
  colours run from the top (0) down to 127. Pure black shows water.
- **Packed Attributes**: per tile, u8 count n and n × u32: bits 0-12 a roughness
  row, 13-22 a signed base height in metres, 23-30 a look. If n > 1, a run-coded
  index for each of the 4096 cells follows.

Each tile's light and dark patches aren't stored: they are a fractal made from the
tile's position. So are the points between cells. `src/terrain.rs` and
`src/assets/planet.rs` hold the rules. A point's colour comes from its look: the row
is (height - base) / 2^shift + shade / 2, and the column is its slope towards the
north-east.

- **Colour images**: at each level a small picture that repeats beyond the map's
  ends, a tables-only JPEG, then 128×128 blocks that reuse those tables. The first
  level has a pixel for each cell, and every further one is half the size. Encoded as
  BGR, with north at the top. These are for the map screens; the ground itself
  doesn't use them.

Run code: a byte b below 0x80 means b + 1 literals follow. 0x80 to 0xFB repeats
the next byte b − 126 times. 0xFC to 0xFF repeats it 256, 512, 1024 or 2048 times.

One cell is 1024 units; one height step is 64. Row 0 is the southern edge.

## Models (`3dmodels.dat`)

Z up, nose along +y. The entry starts with u32s: offsets of parts, two unknown
tables, faces, corners, materials, texture references and vectors; then counts
of parts, unknown, materials and vectors.

- **Part**, 50 bytes: 16 unknown, then levels of detail as u16 (tree start,
  first face, face count, switch distance?).
- **Face**: u16 unknown, material, first corner, corner count.
- **Corner**: u16 vector, u16 u, u16 v (fractions of 65536).
- **Vector**: 3 × f32; positions and normals share the list.
- **Material**, 18 bytes: u16 width, u16 height, the rest unknown.
- **Texture reference**: 8 mip levels × (u16 entry, u32 offset) for palette and
  for pixels. Pixels are 8-bit.
- **Palette**: up to 256 f64. The integer value holds R, G and B in 16-bit
  fields, so one floating-point operation can shade all three.

## Sprites (`sprites.dat`)

256 × RGBA palette with alpha 0 to 32; u32 0, u32 frame count, u32 size, u32
offsets. Frame: i16 x, y; u16 w, h, first column, columns; then per column u16
skip, u16 length, pixels, from the bottom up. x and y are positions on a 640×480
screen.

## Fonts (`Wrapper.dat`)

u32 size, width, height; u16 offsets, with character c spanning offsets c + 2 to
c + 3; 8-bit coverage from byte 528, width × height.

## Missions (`.sce`)

Latin-1 text in `#Section name` blocks. Coordinates are units, x east and y
north. `Dir` is a compass bearing in degrees.

## Still unknown

Map icons.

## Sounds (`sound.dat`)

27-byte header: u8 stereo, u8 16-bit, u8 looped, u32 frames, u32 sample rate,
unknown bytes, f32 distance at offset 22. Samples follow. 8-bit ones are unsigned.

Speech in `Voiceover` is WAV: PCM or Microsoft ADPCM.

## Pictures (`Wrapper.dat`)

36-byte header with u32 width and height, position (12, 16), depth and frame count
(24). From offset 37, 16 bytes a frame: u32 width, height, size, offset. A frame is
raw BGRA or BGR, a JPEG, or a Photoshop file whose alpha is inverted.

## Films (`Movies/*.avi`)

AVI files, 512×384 at 15 pictures a second. Sound chunks (`01wb`) are PCM in
`Imagic` and IMA ADPCM in the rest, in blocks of 2048 bytes.

| Edition | Picture codec |
| --- | --- |
| ZOOM | Cinepak (`cvid`) |
| Original CD | Indeo 3 (`IV32`) for `Imagic`, Indeo 5 (`IV50`) for the rest |

- An empty picture chunk repeats the last picture.
- ZOOM's intro has 44 fewer pictures than the CD's, all missing from the end, so
  its sound runs on for three seconds over black.
- **Cinepak**, big-endian: u8 flags, u24 size, u16 width, height, strip count. Each
  strip: u16 type, size, top, left, bottom, right, then chunks of u16 type, u16
  size. Types 0x20 to 0x27 fill the two books of 2×2 blocks, and 0x30 to 0x32 pick
  from them for each 4×4 block. Unless flag 1 is set, a strip starts with the
  books of the strip before it.

From studying the original program: it opens with `Imagic`, `Bluemoon` and `Intro`,
unless `DisableIntro` is set. Skipping the first goes straight to the intro.
`Outro` follows the last campaign mission's debriefing, whatever the setting.

## Original CD

A mixed-mode disc: data in track 1 and music in tracks 2 to 10. The game is in
`data1.cab`, an InstallShield 5 cabinet (`ISc(`, version 0x01000004).

- u32 at 12: descriptor offset. In the descriptor: u32 file table offset at 12,
  directory count at 28, file count at 40.
- File table: a u32 offset for each directory name, then for each file record.
- File record: u32 name, u32 directory, u16 flags (4 compressed, 8 unused), u32
  size, u32 stored size, and u32 data offset at 38.
- Compressed data is a run of (u16 length, raw deflate stream) chunks.

Without a table of contents, music tracks can be found by the silence of about two
seconds or more before each one.
