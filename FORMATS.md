# File formats

Worked out from the data files alone. Little-endian unless noted.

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
  (first image entry, 1, preview width, preview height).
- **Entry 1**, tile table: i32 byte size, first row, row count; then per row
  first column, count, and that many entry numbers. Tiles are 64×64 cells. Rows
  may be shorter than the map.
- **Packed Height**: 12-bit greyscale sequential JPEG, one sample per cell.
  Height is sample − 512.
- **Height Correction**: run-coded, row by row; add byte − 128.
- **Packed Attributes**: per tile, u8 count n and n × (u8 material, 3 bytes
  unknown). If n > 1, a run-coded index for each of the 4096 cells follows.
- **Colour images**: at each level a preview, a tables-only JPEG, then 128×128
  blocks that reuse those tables. Encoded as BGR. Lighting is baked in.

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

Close-up ground textures, model animation, part placement for some buildings,
map icons, water level, and `FadeDistance` units.
