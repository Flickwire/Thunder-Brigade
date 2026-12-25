//! OpenGL 3.3 renderer.
use crate::options::Detail;
use glam::{Mat4, Vec3, Vec4, vec3, vec4};
use glow::HasContext;
use thunder_brigade::{assets::{jpeg::Image, model::{Joint, Model, Pose, pose_parts}}, terrain::{CELL, LEVELS, Point, SIDE, Terrain}};
use std::collections::HashMap;

const HEAD: &str = "#version 330 core\n";
// Position comes from the vertex number, so the ground costs 16 bytes a point.
// Far points slide to where the next coarser patch has them, which hides the
// change from one to the other.
const TERRAIN_VS: &str = "uniform mat4 vp; uniform vec3 at; uniform vec2 melt; uniform vec3 eye; uniform float light; uniform vec4 lamp[48]; uniform vec2 power[48]; uniform int lamps;
layout(location=0) in vec2 h; layout(location=1) in vec4 c; layout(location=2) in vec4 cc; out vec4 col; out vec3 wp; out float lit;
void main(){ vec2 p=vec2(at.x+float(gl_VertexID%65)*at.z, at.y-float(gl_VertexID/65)*at.z);
 float m=clamp((distance(eye.xz,p)-melt.x)/(melt.y-melt.x),0.0,1.0); wp=vec3(p.x,mix(h.x,h.y,m),p.y); col=mix(c,cc,m); gl_Position=vp*vec4(wp,1);
 lit=0.0; for(int i=0;i<lamps;i++){ vec3 d=lamp[i].xyz-wp; float r=lamp[i].w; float far=power[i].y>0.5?length(d.xz):length(d); lit+=power[i].x*clamp(2.0-2.0*far/r,0.0,1.0); } lit=clamp(lit,-light,2.0); }";
const TERRAIN_FS: &str = "in vec4 col; in vec3 wp; in float lit; out vec4 o; uniform vec3 eye; uniform vec3 fog; uniform vec2 far; uniform float time; uniform float light; uniform vec4 beam; uniform sampler2D water;
void main(){ float d=distance(eye,wp); vec3 c=col.rgb;
 if(col.a>0.5){ vec2 u=wp.xz/vec2(64.0,32.0); vec2 k=vec2(sin(time*0.9+u.y*9.0),cos(time*0.7+u.x*11.0))*0.012;
  c=0.98*mix(texture(water,u+k+time*vec2(0.021,0.013)).rgb,texture(water,u.xy*vec2(1.0,-1.0)-k.yx+vec2(0.37,0.61)-time*vec2(0.017,-0.019)).rgb,0.5); }
 // In the dark, sensors that scan light up what is ahead.
 float level=light; if(beam.x>0.0){ float cells=d/16.0; float wide=mix(0.5,0.9,min(cells/12.5,1.0)); float x=abs((gl_FragCoord.x-beam.w)/beam.y*2.0-1.0)*beam.z;
  level=mix(light,1.0,clamp(2.0-cells/12.5,0.0,1.0)*clamp((wide-x)/0.34+0.5,0.0,1.0)); }
 c=min(c*(level+lit),1.0);
 float f=clamp((d-far.x)/(far.y-far.x),0.0,1.0); o=vec4(mix(c,fog,f),1); }";
const MODEL_VS: &str = "uniform mat4 vp; uniform mat4 m; layout(location=0) in vec3 p; layout(location=1) in vec3 n; layout(location=2) in vec2 t;
out vec3 nn; out vec2 uv; out vec3 wp; void main(){ vec4 w=m*vec4(p,1); wp=w.xyz; nn=mat3(m)*n; uv=t; gl_Position=vp*w; }";
// The original's light: a sun standing north-east, 35 degrees up, and up to three
// lamps (headlights and fire), each the way its light goes and how strong it is.
// `studio` is the menus' lamp at the eye, fitted to photographs.
const MODEL_FS: &str = "in vec3 nn; in vec2 uv; in vec3 wp; out vec4 o; uniform sampler2D tex; uniform vec3 eye; uniform vec3 fog; uniform vec2 far; uniform float light; uniform float clear; uniform float studio; uniform vec4 lamp[3];
void main(){ vec4 px=texture(tex,uv); if(clear>0.5){ o=px; return; } vec3 n=-normalize(nn); float d=distance(eye,wp); float day=0.40+0.39*(1.0+dot(n,vec3(0.57735,0.57735,-0.57735))); float dim=0.40+0.52*max(dot(n,(eye-wp)/d),0.0);
 float lit=light*day+studio*(1.0-light)*dim; for(int i=0;i<3;i++){ lit+=lamp[i].w*(1.0-dot(n,lamp[i].xyz)); }
 float f=clamp((d-far.x)/(far.y-far.x),0.0,1.0); o=vec4(mix(px.rgb*min(lit,1.0),fog,f),1); }";
const SKY_VS: &str = "out vec2 q; void main(){ q=vec2(gl_VertexID%2*4-1, gl_VertexID/2*4-1); gl_Position=vec4(q,0.99999,1); }";
const SKY_FS: &str = "in vec2 q; out vec4 o; uniform mat4 inv; uniform sampler2D tex; uniform vec3 fog;
void main(){ vec4 a=inv*vec4(q,1,1); vec3 d=normalize(a.xyz/a.w); float e=asin(clamp(d.y,-1.0,1.0))/1.5708; float az=atan(d.x,-d.z)/6.28318+0.0073;
 float r=tan((1.5708-asin(clamp(d.y,0.0,1.0)))*0.5); vec3 c=textureLod(tex,vec2(0.998-r*0.992,az),0.0).rgb; o=vec4(mix(fog,c,smoothstep(-0.004,0.0,e)),1); }";
pub const FLAT_VS: &str = "uniform mat4 vp; layout(location=0) in vec3 p; layout(location=1) in vec2 t; layout(location=2) in vec4 c; out vec4 col; out vec2 uv; void main(){ col=c; uv=t; gl_Position=vp*vec4(p,1); }";
const FLAT_FS: &str = "in vec4 col; in vec2 uv; out vec4 o; uniform sampler2D tex; void main(){ o=col*texture(tex,uv); }";
const GLASS_FS: &str = "in vec4 col; in vec2 uv; out vec4 o; uniform sampler2D tex; void main(){ o=vec4(col.rgb*col.a*texture(tex,uv).a,1); }";

pub struct Program { pub id: glow::Program, pub at: HashMap<&'static str, Option<glow::UniformLocation>> }
impl Program {
    pub fn new(gl: &glow::Context, vs: &str, fs: &str, names: &[&'static str]) -> Result<Self, String> { unsafe {
        let id = gl.create_program()?;
        for (kind, src) in [(glow::VERTEX_SHADER, vs), (glow::FRAGMENT_SHADER, fs)] {
            let s = gl.create_shader(kind)?;
            gl.shader_source(s, &format!("{HEAD}{src}"));
            gl.compile_shader(s);
            if !gl.get_shader_compile_status(s) { return Err(gl.get_shader_info_log(s)); }
            gl.attach_shader(id, s);
        }
        gl.link_program(id);
        if !gl.get_program_link_status(id) { return Err(gl.get_program_info_log(id)); }
        Ok(Self { id, at: names.iter().map(|n| (*n, gl.get_uniform_location(id, n))).collect() })
    } }
}
/// `ball` holds all of it: its middle and reach.
struct GpuMesh { ball: Vec4, part: usize, vao: glow::VertexArray, count: i32, tex: glow::Texture, clear: bool }
struct GpuModel { joints: Vec<Joint>, meshes: Vec<GpuMesh> }
/// A model to draw: its name, where, and how its moving parts are set.
pub type Item = (String, Mat4, Pose);
/// A patch of ground on the graphics card. `used` is the last frame it was in.
struct Ground { vao: glow::VertexArray, buffer: glow::Buffer, low: f32, high: f32, used: u32 }
/// Level, then patches east and north of the origin.
type Key = (u8, i32, i32);
/// The four sides of what is in view, and its near end. A point is inside where
/// the product with each is above zero.
fn sides(vp: Mat4) -> [Vec4; 5] { let r = vp.transpose(); [r.w_axis + r.x_axis, r.w_axis - r.x_axis, r.w_axis + r.y_axis, r.w_axis - r.y_axis, r.w_axis + r.z_axis] }
/// Whether any of a ball, moved by `m`, may be inside.
fn touches(planes: &[Vec4; 5], m: Mat4, ball: Vec4) -> bool {
    let mid = m.transform_point3(ball.truncate());
    // A little more, for rounding.
    let r = ball.w * [m.x_axis, m.y_axis, m.z_axis].map(|a| a.truncate().length()).into_iter().fold(0.0, f32::max) * 1.001 + 0.01;
    planes.iter().all(|p| p.dot(mid.extend(1.0)) >= -r * p.truncate().length())
}
/// How far each level reaches, in metres.
fn reach(level: u8) -> f32 { 2880.0 / (1 << level) as f32 }
/// The finest level drawn, how much of each level's reach is used, and from how
/// far into it points melt. A shorter reach has to melt later, or gaps open.
fn coarseness(d: Detail) -> (u8, f32, f32) {
    match d { Detail::High => (LEVELS, 1.0, 0.75), Detail::Medium => (LEVELS - 1, 0.85, 0.8), Detail::Low => (LEVELS - 2, 0.75, 0.84) }
}

/// Coloured, optionally textured triangles, rebuilt each frame.
pub struct Batch { v: Vec<f32>, white: [f32; 2] }
impl Batch {
    /// `white` is an opaque texel, used by anything untextured.
    pub fn new(white: [f32; 2]) -> Self { Self { v: vec![], white } }
    fn push(&mut self, v: Vec3, t: [f32; 2], c: Vec4) { self.v.extend([v.x, v.y, v.z, t[0], t[1], c.x, c.y, c.z, c.w]); }
    pub fn quad(&mut self, p: [Vec3; 4], c: Vec4) { let w = self.white; for i in [0, 1, 2, 0, 2, 3] { self.push(p[i], w, c); } }
    pub fn sprite(&mut self, p: [Vec3; 4], uv: [f32; 4], c: Vec4) {
        let t = [[uv[0], uv[1]], [uv[2], uv[1]], [uv[2], uv[3]], [uv[0], uv[3]]];
        for i in [0, 1, 2, 0, 2, 3] { self.push(p[i], t[i], c); }
    }
    fn corners(x: f32, y: f32, w: f32, h: f32) -> [Vec3; 4] { [vec3(x, y, 0.), vec3(x + w, y, 0.), vec3(x + w, y + h, 0.), vec3(x, y + h, 0.)] }
    pub fn join(&mut self, b: Batch) { self.v.extend(b.v); }
    /// Things laid out in pixels, moved far behind whatever a camera shows.
    /// `inv` turns the camera's clip space back into places.
    pub fn sent_back(&self, inv: Mat4, (w, h): (u32, u32)) -> Self {
        let v = self.v.chunks_exact(9).flat_map(|p| { let at = inv.project_point3(vec3(p[0] / w as f32 * 2.0 - 1.0, 1.0 - p[1] / h as f32 * 2.0, 0.999)); [at.x, at.y, at.z].into_iter().chain(p[3..].iter().copied()) }).collect();
        Self { v, white: self.white }
    }
    /// What each shape covers: left, top, right and bottom.
    #[cfg(test)]
    pub fn boxes(&self) -> Vec<[f32; 4]> { self.v.chunks_exact(54).map(|q| q.chunks_exact(9).fold([f32::MAX, f32::MAX, f32::MIN, f32::MIN], |b, p| [b[0].min(p[0]), b[1].min(p[1]), b[2].max(p[0]), b[3].max(p[1])])).collect() }
    pub fn rect(&mut self, x: f32, y: f32, w: f32, h: f32, c: Vec4) { self.quad(Self::corners(x, y, w, h), c); }
    pub fn image(&mut self, x: f32, y: f32, w: f32, h: f32, uv: [f32; 4], c: Vec4) { self.sprite(Self::corners(x, y, w, h), uv, c); }
}

pub struct Camera { pub eye: Vec3, pub view: Mat4, pub proj: Mat4 }
/// `fade` is where the fog starts, and where it hides everything.
pub struct Scene { pub fog: Vec3, pub fade: (f32, f32), pub light: f32, pub time: f32, pub beam: bool, pub studio: bool, pub lamps: Vec<Lamp> }
/// Light on the ground, or a shadow if `power` is below zero. It is full for half
/// its reach. A `tall` one shines straight down, however high it is.
pub struct Lamp { pub at: Vec3, pub reach: f32, pub power: f32, pub tall: bool }
/// The lamps on a model standing `at`: the way each goes and its strength. The
/// player's headlight, `beam` strong, shines the way the eye looks (`ahead`) and
/// takes the first of three places. Fire and the other headlights in reach fill the
/// rest, and their strength grows with the distance. They go by how near along the
/// heading their near edge is, in whole cells. Shadows are left out.
fn cast(lamps: &[Lamp], at: Vec3, eye: Vec3, ahead: Vec3, beam: f32) -> [f32; 12] {
    let mut out = [0.0; 12];
    let mut free = out.chunks_exact_mut(4);
    // Full to 200 m deep, gone at 400.
    let own = beam * (2.0 - (at - eye).dot(ahead) / 200.0).clamp(0.0, 1.0);
    if own > 0.0 && let Some(o) = free.next() { o.copy_from_slice(&ahead.extend(0.5 * own).to_array()); }
    let flat = vec3(ahead.x, 0.0, ahead.z).normalize_or_zero();
    let edge = |l: &Lamp| ((l.at - eye).dot(flat) / CELL - (2.0 * l.reach / CELL + 3.0).ceil() / 2.0 + 1.0).floor();
    // A tank's own headlight is exactly at its reach, and counts: allow for rounding.
    let mut lit: Vec<&Lamp> = lamps.iter().filter(|l| l.power * 63.0 >= 0.5 && (0.14..=l.reach * 1.0001).contains(&l.at.distance(at))).collect();
    lit.sort_by(|a, b| edge(a).total_cmp(&edge(b)));
    for (l, o) in lit.into_iter().zip(free) {
        let way = at - l.at;
        o.copy_from_slice(&way.normalize_or_zero().extend(0.5 * l.power * way.length() / l.reach).to_array());
    }
    out
}
/// Loose triangles, by when they are drawn: smoke and fire, the parts of the
/// display that brighten what is behind, and the rest.
pub struct Layers<'a> { pub fx: &'a Batch, pub glass: &'a Batch, pub hud: &'a Batch }

pub struct Renderer {
    pub gl: glow::Context,
    /// The part of the window to draw the world in, if not all: left, bottom,
    /// width and height.
    pub port: Option<[i32; 4]>,
    /// How finely the ground is drawn.
    pub detail: Detail,
    /// The size the world is drawn at, as a part of the window's; then stretched.
    pub scale: f32,
    /// Patches of ground made for the last frame, and how long that took in ms.
    pub made: (u32, f32),
    /// Where it is drawn when smaller: the frame, its colour and depth.
    small: Option<(glow::Framebuffer, [glow::Renderbuffer; 2])>,
    terrain: Program, model: Program, sky: Program, flat: Program, glass: Program,
    ground: HashMap<Key, Ground>, squares: glow::Buffer, frame: u32,
    sky_tex: Option<glow::Texture>, water: Option<glow::Texture>, atlas: Option<glow::Texture>, empty: glow::VertexArray,
    batch: (glow::VertexArray, glow::Buffer),
    models: HashMap<String, GpuModel>,
}

/// Pixels, with the origin at the top left, to clip space.
pub fn screen(w: f32, h: f32) -> Mat4 {
    Mat4::from_cols(vec4(2.0 / w, 0., 0., 0.), vec4(0., -2.0 / h, 0., 0.), vec4(0., 0., -1., 0.), vec4(-1., 1., 0., 1.))
}
pub fn perspective(fov_y: f32, aspect: f32, near: f32, far: f32) -> Mat4 {
    let f = 1.0 / (fov_y / 2.0).tan();
    let d = near - far;
    Mat4::from_cols(vec4(f / aspect, 0., 0., 0.), vec4(0., f, 0., 0.), vec4(0., 0., (far + near) / d, -1.), vec4(0., 0., 2.0 * far * near / d, 0.))
}

fn bytes<T: Copy>(v: &[T]) -> &[u8] {
    // SAFETY: only used with plain numbers and structs of them, which have no padding.
    unsafe { std::slice::from_raw_parts(v.as_ptr().cast(), std::mem::size_of_val(v)) }
}

impl Renderer {
    pub fn new(gl: glow::Context) -> Result<Self, String> {
        let prog = |vs, fs, names| Program::new(&gl, vs, fs, names);
        unsafe {
            let batch = (gl.create_vertex_array()?, gl.create_buffer()?);
            gl.bind_vertex_array(Some(batch.0));
            gl.bind_buffer(glow::ARRAY_BUFFER, Some(batch.1));
            for (i, n, o) in [(0, 3, 0), (1, 2, 12), (2, 4, 20)] { gl.enable_vertex_attrib_array(i); gl.vertex_attrib_pointer_f32(i, n, glow::FLOAT, false, 36, o); }
            // Two triangles a square, one quarter of the patch after another.
            let mut idx: Vec<u16> = vec![];
            for q in 0..4u16 { for r in 0..32 { for c in 0..32 {
                let a = (r + q / 2 * 32) * 65 + c + q % 2 * 32;
                idx.extend([a, a + 1, a + 66, a, a + 66, a + 65]);
            } } }
            gl.bind_vertex_array(None);
            let squares = gl.create_buffer()?;
            gl.bind_buffer(glow::ELEMENT_ARRAY_BUFFER, Some(squares));
            gl.buffer_data_u8_slice(glow::ELEMENT_ARRAY_BUFFER, bytes(&idx), glow::STATIC_DRAW);
            Ok(Self {
                terrain: prog(TERRAIN_VS, TERRAIN_FS, &["vp", "at", "melt", "eye", "fog", "far", "time", "light", "lamp[0]", "power[0]", "lamps", "beam"])?,
                model: prog(MODEL_VS, MODEL_FS, &["vp", "m", "eye", "fog", "far", "light", "clear", "lamp[0]", "studio"])?,
                sky: prog(SKY_VS, SKY_FS, &["inv", "fog"])?,
                flat: prog(FLAT_VS, FLAT_FS, &["vp"])?, glass: prog(FLAT_VS, GLASS_FS, &["vp"])?,
                ground: HashMap::new(), squares, frame: 0, sky_tex: None, water: None, atlas: None,
                empty: gl.create_vertex_array()?, batch, models: HashMap::new(), port: None, detail: Detail::default(), scale: 1.0, made: (0, 0.0), small: None, gl,
            })
        }
    }

    /// `mips` are smaller copies, for what is seen from far off.
    fn texture(gl: &glow::Context, w: usize, h: usize, px: &[u8], mips: bool) -> Result<glow::Texture, String> { unsafe {
        let t = gl.create_texture()?;
        gl.bind_texture(glow::TEXTURE_2D, Some(t));
        gl.pixel_store_i32(glow::UNPACK_ALIGNMENT, 1);
        gl.tex_image_2d(glow::TEXTURE_2D, 0, if px.len() == w * h * 4 { glow::RGBA8 } else { glow::RGB8 } as i32, w as i32, h as i32, 0, if px.len() == w * h * 4 { glow::RGBA } else { glow::RGB }, glow::UNSIGNED_BYTE, glow::PixelUnpackData::Slice(Some(px)));
        if mips { gl.generate_mipmap(glow::TEXTURE_2D); }
        for (k, v) in [(glow::TEXTURE_MIN_FILTER, if mips { glow::LINEAR_MIPMAP_LINEAR } else { glow::LINEAR }), (glow::TEXTURE_MAG_FILTER, glow::LINEAR), (glow::TEXTURE_WRAP_S, glow::REPEAT), (glow::TEXTURE_WRAP_T, glow::REPEAT)] { gl.tex_parameter_i32(glow::TEXTURE_2D, k, v as i32); }
        Ok(t)
    } }

    pub fn set_sky(&mut self, i: &Image) -> Result<(), String> { self.sky_tex = Some(Self::texture(&self.gl, i.w, i.h, &i.rgb(), true)?); Ok(()) }

    pub fn set_water(&mut self, w: usize, h: usize, rgb: &[u8]) -> Result<(), String> { self.water = Some(Self::texture(&self.gl, w, h, rgb, true)?); Ok(()) }

    pub fn set_atlas(&mut self, size: usize, rgba: &[u8]) -> Result<(), String> {
        // Neighbours in the atlas would bleed together in smaller mips.
        let t = Self::texture(&self.gl, size, size, rgba, false)?;
        self.atlas = Some(t);
        Ok(())
    }

    /// Shows a film's next picture, which takes the place of the atlas.
    pub fn set_film(&mut self, w: usize, h: usize, rgb: &[u8]) -> Result<(), String> { unsafe {
        let gl = &self.gl;
        if let Some(t) = self.atlas {
            gl.bind_texture(glow::TEXTURE_2D, Some(t));
            gl.tex_sub_image_2d(glow::TEXTURE_2D, 0, 0, 0, w as i32, h as i32, glow::RGB, glow::UNSIGNED_BYTE, glow::PixelUnpackData::Slice(Some(rgb)));
            return Ok(());
        }
        self.atlas = Some(Self::texture(gl, w, h, rgb, false)?);
        for (k, v) in [(glow::TEXTURE_WRAP_S, glow::CLAMP_TO_EDGE), (glow::TEXTURE_WRAP_T, glow::CLAMP_TO_EDGE)] { gl.tex_parameter_i32(glow::TEXTURE_2D, k, v as i32); }
        Ok(())
    } }

    /// Picks the patches to draw: fine ones near the eye, coarser ones beyond.
    /// The number is a quarter, for when nearer quarters are drawn finer.
    fn pick(t: &Terrain, eye: Vec3, detail: Detail, key: Key, out: &mut Vec<(Key, Option<i32>)>) {
        let (level, x, y) = key;
        let away = |level: u8, x: i32, y: i32| {
            let s = SIDE as f32 * CELL / (1 << level) as f32;
            let (dx, dz) = ((x as f32 * s - eye.x).max(eye.x - (x + 1) as f32 * s).max(0.0), (-(y + 1) as f32 * s - eye.z).max(eye.z + y as f32 * s).max(0.0));
            dx.hypot(dz)
        };
        let (fine, part, _) = coarseness(detail);
        let near = reach(level + 1) * part;
        if level == fine || away(level, x, y) > near { out.push((key, None)); return; }
        for q in 0..4 {
            let (cx, cy) = (x * 2 + q % 2, y * 2 + q / 2);
            if away(level + 1, cx, cy) > near { out.push((key, Some(q))); } else { Self::pick(t, eye, detail, (level + 1, cx, cy), out); }
        }
    }

    fn upload(&mut self, t: &Terrain, key: Key) -> Result<(), String> {
        let frame = self.frame;
        if let Some(g) = self.ground.get_mut(&key) { g.used = frame; return Ok(()); }
        let begun = std::time::Instant::now();
        let v = t.points(key.0, key.1, key.2);
        let (low, high) = v.iter().fold((f32::MAX, f32::MIN), |a, p| (a.0.min(p.height).min(p.coarse), a.1.max(p.height).max(p.coarse)));
        // Take over a patch that has been out of sight for a while.
        let old = self.ground.iter().find(|g| frame.wrapping_sub(g.1.used) > 240).map(|g| *g.0);
        let gl = &self.gl;
        let (vao, buffer) = unsafe { match old.and_then(|k| self.ground.remove(&k)) {
            Some(g) => { gl.bind_buffer(glow::ARRAY_BUFFER, Some(g.buffer)); (g.vao, g.buffer) }
            None => {
                let (vao, buffer) = (gl.create_vertex_array()?, gl.create_buffer()?);
                gl.bind_vertex_array(Some(vao));
                gl.bind_buffer(glow::ARRAY_BUFFER, Some(buffer));
                gl.bind_buffer(glow::ELEMENT_ARRAY_BUFFER, Some(self.squares));
                gl.enable_vertex_attrib_array(0); gl.vertex_attrib_pointer_f32(0, 2, glow::FLOAT, false, 16, 0);
                for i in [1, 2] { gl.enable_vertex_attrib_array(i); gl.vertex_attrib_pointer_f32(i, 4, glow::UNSIGNED_BYTE, true, 16, 4 + i as i32 * 4); }
                (vao, buffer)
            }
        } };
        unsafe { gl.buffer_data_u8_slice(glow::ARRAY_BUFFER, bytes::<Point>(&v), glow::DYNAMIC_DRAW); }
        self.ground.insert(key, Ground { vao, buffer, low, high, used: frame });
        self.made = (self.made.0 + 1, self.made.1 + begun.elapsed().as_secs_f32() * 1000.0);
        Ok(())
    }

    /// Gets the ground around the eye ready, and lists what to draw.
    fn prepare(&mut self, t: &Terrain, eye: Vec3, far: f32) -> Result<Vec<(Key, Option<i32>)>, String> {
        self.frame = self.frame.wrapping_add(1);
        self.made = (0, 0.0);
        let size = SIDE as f32 * CELL;
        let mut list = vec![];
        let (x0, y0) = ((t.x0 / size).round() as i32, (-(t.z0 + t.h as f32 * CELL) / size).round() as i32);
        for y in y0..y0 + t.h as i32 / SIDE { for x in x0..x0 + t.w as i32 / SIDE {
            let near = Vec3::new(eye.x.clamp(x as f32 * size, (x + 1) as f32 * size), eye.y, eye.z.clamp(-(y + 1) as f32 * size, -y as f32 * size));
            if near.distance(eye) < far { Self::pick(t, eye, self.detail, (0, x, y), &mut list); }
        } }
        for (k, _) in &list { self.upload(t, *k)?; }
        Ok(list)
    }

    pub fn add_model(&mut self, name: &str, m: &Model) -> Result<(), String> {
        let gl = &self.gl;
        let mut meshes = vec![];
        let tex = m.textures.iter().map(|t| Self::texture(gl, t.w, t.h, &t.rgba, true)).collect::<Result<Vec<_>, _>>()?;
        for (part, mesh) in m.parts.iter().enumerate().flat_map(|(i, p)| p.meshes.iter().map(move |m| (i, m))) {
            let v: Vec<f32> = mesh.tris.iter().flat_map(|v| [v.pos.x, v.pos.y, v.pos.z, v.normal.x, v.normal.y, v.normal.z, v.uv[0], v.uv[1]]).collect();
            unsafe {
                let vao = gl.create_vertex_array()?;
                gl.bind_vertex_array(Some(vao));
                gl.bind_buffer(glow::ARRAY_BUFFER, Some(gl.create_buffer()?));
                gl.buffer_data_u8_slice(glow::ARRAY_BUFFER, bytes(&v), glow::STATIC_DRAW);
                for (i, n, o) in [(0, 3, 0), (1, 3, 12), (2, 2, 24)] { gl.enable_vertex_attrib_array(i); gl.vertex_attrib_pointer_f32(i, n, glow::FLOAT, false, 32, o); }
                let (lo, hi) = mesh.tris.iter().fold((Vec3::MAX, Vec3::MIN), |b, v| (b.0.min(v.pos), b.1.max(v.pos)));
                let mid = (lo + hi) / 2.0;
                let ball = mid.extend(mesh.tris.iter().map(|v| v.pos.distance(mid)).fold(0.0, f32::max));
                meshes.push(GpuMesh { ball, part, vao, count: mesh.tris.len() as i32, tex: tex[mesh.texture], clear: m.textures[mesh.texture].clear });
            }
        }
        self.models.insert(name.into(), GpuModel { joints: m.joints(), meshes });
        Ok(())
    }

    pub fn draw(&mut self, size: (u32, u32), cam: &Camera, s: &Scene, ground: Option<&Terrain>, items: &[Item], l: &Layers) -> Result<(), String> {
        let patches = match ground { Some(t) => self.prepare(t, cam.eye, s.fade.1)?, None => vec![] };
        let small = match self.scale < 1.0 { true => Some(self.shrunk(size)?), false => None };
        unsafe { self.paint(size, cam, s, &patches, items, l, small); }
        Ok(())
    }

    /// The part of the window being drawn to: left, bottom, width and height.
    fn target(&self, size: (u32, u32)) -> [i32; 4] { self.port.unwrap_or([0, 0, size.0 as i32, size.1 as i32]) }

    /// Gets the smaller frame ready, and gives its size.
    fn shrunk(&mut self, size: (u32, u32)) -> Result<(glow::Framebuffer, i32, i32), String> {
        let [_, _, w, h] = self.target(size);
        let (w, h) = (((w as f32 * self.scale).round() as i32).max(1), ((h as f32 * self.scale).round() as i32).max(1));
        let gl = &self.gl;
        unsafe {
            let (frame, buffers) = match self.small {
                Some(s) => s,
                None => (gl.create_framebuffer()?, [gl.create_renderbuffer()?, gl.create_renderbuffer()?]),
            };
            // The map's view is another size than the rest, so size it each time.
            gl.bind_framebuffer(glow::FRAMEBUFFER, Some(frame));
            for (b, kind, at) in [(buffers[0], glow::RGB8, glow::COLOR_ATTACHMENT0), (buffers[1], glow::DEPTH_COMPONENT24, glow::DEPTH_ATTACHMENT)] {
                gl.bind_renderbuffer(glow::RENDERBUFFER, Some(b));
                gl.renderbuffer_storage(glow::RENDERBUFFER, kind, w, h);
                gl.framebuffer_renderbuffer(glow::FRAMEBUFFER, at, glow::RENDERBUFFER, Some(b));
            }
            gl.bind_framebuffer(glow::FRAMEBUFFER, None);
            self.small = Some((frame, buffers));
            Ok((frame, w, h))
        }
    }

    unsafe fn paint(&self, size: (u32, u32), cam: &Camera, s: &Scene, patches: &[(Key, Option<i32>)], items: &[Item], l: &Layers, small: Option<(glow::Framebuffer, i32, i32)>) { unsafe {
        let gl = &self.gl;
        let vp = cam.proj * cam.view;
        let planes = sides(vp);
        let mat = |p: &Program, n: &'static str, m: Mat4| gl.uniform_matrix_4_f32_slice(p.at[n].as_ref(), false, &m.to_cols_array());
        let v3 = |p: &Program, n: &'static str, v: Vec3| gl.uniform_3_f32(p.at[n].as_ref(), v.x, v.y, v.z);
        let whole = self.target(size);
        let [x, y, w, h] = small.map_or(whole, |s| [0, 0, s.1, s.2]);
        if let Some(s) = small { gl.bind_framebuffer(glow::FRAMEBUFFER, Some(s.0)); }
        gl.viewport(x, y, w, h);
        gl.scissor(x, y, w, h);
        gl.enable(glow::SCISSOR_TEST);
        gl.clear_color(s.fog.x, s.fog.y, s.fog.z, 1.0);
        gl.enable(glow::DEPTH_TEST);
        gl.disable(glow::BLEND);
        gl.clear(glow::COLOR_BUFFER_BIT | glow::DEPTH_BUFFER_BIT);
        // Faces in the original data aren't consistently wound.
        gl.disable(glow::CULL_FACE);

        let mut near: Vec<&Lamp> = s.lamps.iter().collect();
        near.sort_by(|a, b| a.at.distance_squared(cam.eye).total_cmp(&b.at.distance_squared(cam.eye)));
        near.truncate(48);
        if !patches.is_empty() {
            let p = &self.terrain;
            gl.use_program(Some(p.id));
            mat(p, "vp", vp); v3(p, "eye", cam.eye); v3(p, "fog", s.fog);
            gl.uniform_2_f32(p.at["far"].as_ref(), s.fade.0, s.fade.1);
            gl.uniform_1_f32(p.at["time"].as_ref(), s.time);
            gl.uniform_1_f32(p.at["light"].as_ref(), s.light);
            // The beam is as wide as the original's narrower screen.
            gl.uniform_4_f32(p.at["beam"].as_ref(), s.beam as u8 as f32, w as f32, size.0 as f32 / size.1.max(1) as f32 * 0.75, x as f32);
            gl.uniform_1_i32(p.at["lamps"].as_ref(), near.len() as i32);
            if !near.is_empty() {
                gl.uniform_4_f32_slice(p.at["lamp[0]"].as_ref(), &near.iter().flat_map(|l| l.at.extend(l.reach).to_array()).collect::<Vec<_>>());
                gl.uniform_2_f32_slice(p.at["power[0]"].as_ref(), &near.iter().flat_map(|l| [l.power, l.tall as u8 as f32]).collect::<Vec<_>>());
            }
            gl.bind_texture(glow::TEXTURE_2D, self.water);
            for (key, quarter) in patches {
                let g = &self.ground[key];
                let step = CELL / (1 << key.0) as f32;
                let wide = SIDE as f32 * step;
                let (x, z) = (key.1 as f32 * wide, -key.2 as f32 * wide);
                let (lo, hi) = (vec3(x, g.low, z - wide), vec3(x + wide, g.high, z));
                if !planes.iter().all(|p| { let n = p.truncate(); n.dot(Vec3::select(n.cmpge(Vec3::ZERO), hi, lo)) + p.w >= 0.0 }) { continue; }
                gl.uniform_3_f32(p.at["at"].as_ref(), x, z, step);
                // The coarsest level has nothing to melt into.
                let (_, part, from) = coarseness(self.detail);
                let r = if key.0 == 0 { 1e9 } else { reach(key.0) * part };
                gl.uniform_2_f32(p.at["melt"].as_ref(), r * from, r);
                gl.bind_vertex_array(Some(g.vao));
                let n = 32 * 32 * 6;
                match quarter { Some(q) => gl.draw_elements(glow::TRIANGLES, n, glow::UNSIGNED_SHORT, q * n * 2), None => gl.draw_elements(glow::TRIANGLES, n * 4, glow::UNSIGNED_SHORT, 0) }
            }
        }

        let p = &self.model;
        gl.use_program(Some(p.id));
        mat(p, "vp", vp); v3(p, "eye", cam.eye); v3(p, "fog", s.fog);
        gl.uniform_2_f32(p.at["far"].as_ref(), s.fade.0, s.fade.1);
        gl.uniform_1_f32(p.at["light"].as_ref(), s.light);
        gl.uniform_1_f32(p.at["studio"].as_ref(), s.studio as u8 as f32);
        let ahead = -cam.view.row(2).truncate();
        let beam = if s.beam { 1.0 - s.light } else { 0.0 };
        // Only what is in view.
        let seen: Vec<(Vec3, Vec<(&GpuMesh, Mat4)>)> = items.iter().filter_map(|(name, m, pose)| {
            let model = self.models.get(name)?;
            let at = pose_parts(&model.joints, *pose);
            let parts: Vec<_> = model.meshes.iter().map(|g| (g, *m * at[g.part])).filter(|(g, m)| touches(&planes, *m, g.ball)).collect();
            (!parts.is_empty()).then(|| (m.w_axis.truncate(), parts))
        }).collect();
        let paint = |clear: bool| for (place, parts) in &seen {
            if parts.iter().all(|p| p.0.clear != clear) { continue; }
            gl.uniform_4_f32_slice(self.model.at["lamp[0]"].as_ref(), &cast(&s.lamps, *place, cam.eye, ahead, beam));
            for (g, m) in parts.iter().filter(|p| p.0.clear == clear) { mat(&self.model, "m", *m); gl.bind_texture(glow::TEXTURE_2D, Some(g.tex)); gl.bind_vertex_array(Some(g.vao)); gl.draw_arrays(glow::TRIANGLES, 0, g.count); }
        };
        gl.uniform_1_f32(p.at["clear"].as_ref(), 0.0);
        paint(false);

        gl.depth_func(glow::LEQUAL);
        gl.use_program(Some(self.sky.id));
        let rot = Mat4::from_mat3(glam::Mat3::from_mat4(cam.view));
        mat(&self.sky, "inv", (cam.proj * rot).inverse()); v3(&self.sky, "fog", s.fog);
        gl.bind_texture(glow::TEXTURE_2D, self.sky_tex);
        gl.bind_vertex_array(Some(self.empty));
        gl.draw_arrays(glow::TRIANGLES, 0, 3);

        // Glass, and then smoke and fire, over all that is solid.
        gl.enable(glow::BLEND);
        gl.blend_func(glow::SRC_ALPHA, glow::ONE_MINUS_SRC_ALPHA);
        gl.depth_mask(false);
        gl.use_program(Some(self.model.id));
        gl.uniform_1_f32(self.model.at["clear"].as_ref(), 1.0);
        paint(true);
        let flat = screen(size.0 as f32, size.1 as f32);
        self.triangles(l.fx, &self.flat, vp, (glow::SRC_ALPHA, glow::ONE_MINUS_SRC_ALPHA));
        // The world is done. The display goes over it at the window's own size.
        if let Some((frame, w, h)) = small {
            let [x, y, to_w, to_h] = whole;
            gl.disable(glow::SCISSOR_TEST);
            gl.bind_framebuffer(glow::READ_FRAMEBUFFER, Some(frame));
            gl.bind_framebuffer(glow::DRAW_FRAMEBUFFER, None);
            gl.blit_framebuffer(0, 0, w, h, x, y, x + to_w, y + to_h, glow::COLOR_BUFFER_BIT, glow::LINEAR);
            gl.bind_framebuffer(glow::FRAMEBUFFER, None);
            gl.viewport(x, y, to_w, to_h);
            gl.scissor(x, y, to_w, to_h);
            gl.enable(glow::SCISSOR_TEST);
        }
        gl.disable(glow::DEPTH_TEST);
        for (b, m, from, to) in [(l.glass, flat, glow::DST_COLOR, glow::ONE), (l.hud, flat, glow::SRC_ALPHA, glow::ONE_MINUS_SRC_ALPHA)] {
            self.triangles(b, if from == glow::DST_COLOR { &self.glass } else { &self.flat }, m, (from, to));
        }
        gl.depth_mask(true);
        gl.disable(glow::SCISSOR_TEST);
    } }

    pub unsafe fn triangles(&self, b: &Batch, p: &Program, m: Mat4, (from, to): (u32, u32)) { unsafe {
        let gl = &self.gl;
        gl.enable(glow::BLEND);
        gl.blend_func(from, to);
        gl.use_program(Some(p.id));
        gl.uniform_matrix_4_f32_slice(p.at["vp"].as_ref(), false, &m.to_cols_array());
        gl.bind_texture(glow::TEXTURE_2D, self.atlas);
        gl.bind_vertex_array(Some(self.batch.0));
        gl.bind_buffer(glow::ARRAY_BUFFER, Some(self.batch.1));
        gl.buffer_data_u8_slice(glow::ARRAY_BUFFER, bytes(&b.v), glow::STREAM_DRAW);
        gl.draw_arrays(glow::TRIANGLES, 0, (b.v.len() / 9) as i32);
    } }

    /// Draws a flat layer over what is already there, within `clip`: left,
    /// bottom, width and height.
    pub fn over(&self, size: (u32, u32), b: &Batch, clip: [i32; 4]) { unsafe {
        let gl = &self.gl;
        gl.viewport(0, 0, size.0 as i32, size.1 as i32);
        gl.scissor(clip[0], clip[1], clip[2], clip[3]);
        gl.enable(glow::SCISSOR_TEST);
        gl.disable(glow::DEPTH_TEST);
        self.triangles(b, &self.flat, screen(size.0 as f32, size.1 as f32), (glow::SRC_ALPHA, glow::ONE_MINUS_SRC_ALPHA));
        gl.disable(glow::SCISSOR_TEST);
    } }

    /// Reads the frame back as a binary PPM.
    pub fn capture(&self, (w, h): (u32, u32)) -> Vec<u8> {
        let mut px = vec![0u8; (w * h * 3) as usize];
        unsafe {
            self.gl.pixel_store_i32(glow::PACK_ALIGNMENT, 1);
            self.gl.read_pixels(0, 0, w as i32, h as i32, glow::RGB, glow::UNSIGNED_BYTE, glow::PixelPackData::Slice(Some(&mut px)));
        }
        let mut o = format!("P6 {w} {h} 255\n").into_bytes();
        px.chunks_exact((w * 3) as usize).rev().for_each(|r| o.extend(r));
        o
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use glam::vec2;
    #[test]
    fn every_detail_meets_without_gaps_and_lower_draws_less() {
        let t = Terrain::flat(256);
        let mut count = [0; 3];
        for (n, detail) in [Detail::Low, Detail::Medium, Detail::High].into_iter().enumerate() {
            let (_, part, from) = coarseness(detail);
            for step in 0..40 {
                let eye = vec3(step as f32 * 37.3 - 700.0, 0.0, step as f32 * 17.9 - 300.0);
                let mut list = vec![];
                for y in -2..2 { for x in -2..2 { Renderer::pick(&t, eye, detail, (0, x, y), &mut list); } }
                // What each square of the finest size is drawn with.
                let cell = SIDE as f32 * CELL / 64.0;
                let mut at = HashMap::new();
                for &((level, x, y), q) in &list {
                    let wide = 64 >> level;
                    let (mut x0, mut y0, mut side) = (x * wide, y * wide, wide);
                    if let Some(q) = q { side /= 2; (x0, y0) = (x0 + q % 2 * side, y0 + q / 2 * side); }
                    for r in y0..y0 + side { for c in x0..x0 + side { assert!(at.insert((c, r), level).is_none()); } }
                    count[n] += if q.is_some() { 2048 } else { 8192 };
                }
                for (&(c, r), &fine) in &at {
                    for (next, ends) in [((c - 1, r), [(c, r), (c, r + 1)]), ((c + 1, r), [(c + 1, r), (c + 1, r + 1)]), ((c, r - 1), [(c, r), (c + 1, r)]), ((c, r + 1), [(c, r + 1), (c + 1, r + 1)])] {
                        let Some(&coarse) = at.get(&next).filter(|&&l| l < fine) else { continue };
                        assert_eq!(coarse + 1, fine);
                        // Along the edge, the fine side has melted into the coarse
                        // one, which hasn't begun to melt further.
                        for (x, y) in ends {
                            let far = vec2(x as f32 * cell - eye.x, -(y as f32) * cell - eye.z).length();
                            assert!(far >= reach(fine) * part - 0.01, "{detail:?} {far}");
                            assert!(coarse == 0 || far <= reach(coarse) * part * from + 0.5, "{detail:?} level {coarse}: {far}");
                        }
                    }
                }
            }
        }
        assert!(count[0] * 3 < count[2] * 2 && count[1] < count[2], "{count:?}");
        println!("{:?}", count.map(|c| c / 40));
    }
    #[test]
    fn only_what_is_wholly_out_of_view_is_left_out() {
        // Looking north from the origin, 90 degrees up, down and to the sides.
        let planes = sides(perspective(std::f32::consts::FRAC_PI_2, 1.0, 1.0, 1000.0));
        let at = |x, y, z| touches(&planes, Mat4::from_translation(vec3(x, y, z)) * Mat4::from_scale(Vec3::splat(2.0)), vec4(0.0, 0.0, 0.0, 5.0));
        assert!(at(0.0, 0.0, -50.0) && at(50.0, 0.0, -50.0) && at(63.0, 0.0, -50.0) && at(0.0, -63.0, -50.0) && at(0.0, 0.0, 8.0));
        assert!(!at(66.0, 0.0, -50.0) && !at(-66.0, 0.0, -50.0) && !at(0.0, 66.0, -50.0) && !at(0.0, 0.0, 20.0));
    }
    #[test]
    fn lamps_on_models() {
        let lamp = |x, z, reach, power| Lamp { at: vec3(x, 0.0, z), reach, power, tall: false };
        let got = cast(&[lamp(-20.0, 0.0, 10.0, 1.0), lamp(-4.0, 0.0, 10.0, -0.5), lamp(-8.0, 0.0, 10.0, 1.0)], Vec3::ZERO, Vec3::ZERO, Vec3::NEG_Z, 0.0);
        assert_eq!(got[..4], [1.0, 0.0, 0.0, 0.4]);
        assert_eq!(got[4..], [0.0; 8]);
        // The headlight first; then the near edge counts, not the middle; the fourth is left out.
        let l = [lamp(0.0, -60.0, 100.0, 0.2), lamp(0.0, -40.0, 112.0, 0.4), lamp(0.0, -100.0, 250.0, 0.6)];
        let got = cast(&l, vec3(0.0, 0.0, -50.0), Vec3::ZERO, Vec3::NEG_Z, 0.8);
        assert_eq!(got[..4], [0.0, 0.0, -1.0, 0.4]);
        assert_eq!([got[7], got[11]], [0.5 * 0.6 * 50.0 / 250.0, 0.5 * 0.4 * 10.0 / 112.0]);
        // Half as strong 300 m deep.
        assert_eq!(cast(&[], vec3(0.0, 0.0, -300.0), Vec3::ZERO, Vec3::NEG_Z, 0.8)[3], 0.2);
    }
}
