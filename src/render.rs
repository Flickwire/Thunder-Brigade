//! OpenGL 3.3 renderer.
use glam::{Mat4, Vec3, Vec4, vec3, vec4};
use glow::HasContext;
use thunder_brigade::{assets::{jpeg::Image, model::{Joint, Model, Pose, pose_parts}}, terrain::{CELL, Terrain}};
use std::collections::HashMap;

const HEAD: &str = "#version 330 core\n";
// Position comes from the vertex number, so terrain costs 8 bytes a vertex.
// Vertices past `count` are lowered copies: skirts that hide gaps between
// levels of detail.
const TERRAIN_VS: &str = "uniform mat4 vp; uniform vec4 origin; uniform ivec2 grid; uniform float cell;
layout(location=0) in float h; layout(location=1) in vec4 c; out vec3 col; out float wet; out vec3 wp;
void main(){ int n=grid.x*grid.y; int i=gl_VertexID%n; bool low=gl_VertexID>=n;
 wp=vec3(origin.x+float(i%grid.x)*cell, h-(low?70.0:0.0), origin.z+float(i/grid.x)*cell); col=c.rgb; wet=c.a; gl_Position=vp*vec4(wp,1);}";
const TERRAIN_FS: &str = "in vec3 col; in float wet; in vec3 wp; out vec4 o; uniform vec3 eye; uniform vec3 fog; uniform vec2 far; uniform float time; uniform sampler2D water;
float hash(vec2 p){ p=fract(p*vec2(123.34,456.21)); p+=dot(p,p+45.32); return fract(p.x*p.y); }
float noise(vec2 p){ vec2 i=floor(p),f=fract(p); f=f*f*(3.0-2.0*f); return mix(mix(hash(i),hash(i+vec2(1,0)),f.x),mix(hash(i+vec2(0,1)),hash(i+vec2(1,1)),f.x),f.y); }
void main(){ float d=distance(eye,wp); float g=noise(wp.xz*0.11)*0.4+noise(wp.xz*0.31)*0.35+noise(wp.xz*0.9)*0.25;
 vec3 c=col*0.715*mix(0.86+0.28*g,1.0,smoothstep(200.0,1200.0,d));
 if(wet>0.5){ vec2 u=wp.xz/vec2(64.0,32.0); vec2 k=vec2(sin(time*0.9+u.y*9.0),cos(time*0.7+u.x*11.0))*0.012;
  c=0.98*mix(texture(water,u+k+time*vec2(0.021,0.013)).rgb,texture(water,u.xy*vec2(1.0,-1.0)-k.yx+vec2(0.37,0.61)-time*vec2(0.017,-0.019)).rgb,0.5); }
 float f=clamp((d-far.x)/(far.y-far.x),0.0,1.0); o=vec4(mix(c,fog,f),1); }";
const MODEL_VS: &str = "uniform mat4 vp; uniform mat4 m; layout(location=0) in vec3 p; layout(location=1) in vec3 n; layout(location=2) in vec2 t;
out vec3 nn; out vec2 uv; out vec3 wp; void main(){ vec4 w=m*vec4(p,1); wp=w.xyz; nn=mat3(m)*n; uv=t; gl_Position=vp*w; }";
// Fitted to photographs of the original: a sun from the east, faded by the
// mission's lighting towards a lamp at the eye.
const MODEL_FS: &str = "in vec3 nn; in vec2 uv; in vec3 wp; out vec4 o; uniform sampler2D tex; uniform vec3 eye; uniform vec3 fog; uniform vec2 far; uniform float light;
void main(){ vec3 n=-normalize(nn); float d=distance(eye,wp); float day=0.54+0.47*max(dot(n,vec3(0.456,0.89,-0.03)),0.0); float lamp=0.40+0.52*max(dot(n,(eye-wp)/d),0.0);
 float f=clamp((d-far.x)/(far.y-far.x),0.0,1.0); o=vec4(mix(texture(tex,uv).rgb*mix(lamp,day,light),fog,f),1); }";
const SKY_VS: &str = "out vec2 q; void main(){ q=vec2(gl_VertexID%2*4-1, gl_VertexID/2*4-1); gl_Position=vec4(q,0.99999,1); }";
const SKY_FS: &str = "in vec2 q; out vec4 o; uniform mat4 inv; uniform sampler2D tex; uniform vec3 fog;
void main(){ vec4 a=inv*vec4(q,1,1); vec3 d=normalize(a.xyz/a.w); float e=asin(clamp(d.y,-1.0,1.0))/1.5708; float az=atan(d.x,-d.z)/6.28318+0.0073;
 float r=tan((1.5708-asin(clamp(d.y,0.0,1.0)))*0.5); vec3 c=textureLod(tex,vec2(0.998-r*0.992,az),0.0).rgb; o=vec4(mix(fog,c,smoothstep(-0.004,0.0,e)),1); }";
const FLAT_VS: &str = "uniform mat4 vp; layout(location=0) in vec3 p; layout(location=1) in vec2 t; layout(location=2) in vec4 c; out vec4 col; out vec2 uv; void main(){ col=c; uv=t; gl_Position=vp*vec4(p,1); }";
const FLAT_FS: &str = "in vec4 col; in vec2 uv; out vec4 o; uniform sampler2D tex; void main(){ o=col*texture(tex,uv); }";
const GLASS_FS: &str = "in vec4 col; in vec2 uv; out vec4 o; uniform sampler2D tex; void main(){ o=vec4(col.rgb*col.a*texture(tex,uv).a,1); }";

struct Program { id: glow::Program, at: HashMap<&'static str, Option<glow::UniformLocation>> }
struct GpuMesh { part: usize, vao: glow::VertexArray, count: i32, tex: glow::Texture }
struct GpuModel { joints: Vec<Joint>, meshes: Vec<GpuMesh> }
/// A model to draw: its name, where, and how its moving parts are set.
pub type Item = (String, Mat4, Pose);
struct Chunk { x: usize, z: usize, min: Vec3, max: Vec3 }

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
    /// A soft-edged shape on the ground: a middle, and a ring of corners.
    pub fn fan(&mut self, mid: Vec3, ring: &[Vec3], c: Vec4) { let w = self.white; for i in 0..ring.len() { self.push(mid, w, c); for p in [ring[i], ring[(i + 1) % ring.len()]] { self.push(p, w, c.with_w(c.w * 0.55)); } } }
    pub fn rect(&mut self, x: f32, y: f32, w: f32, h: f32, c: Vec4) { self.quad(Self::corners(x, y, w, h), c); }
    pub fn image(&mut self, x: f32, y: f32, w: f32, h: f32, uv: [f32; 4], c: Vec4) { self.sprite(Self::corners(x, y, w, h), uv, c); }
}

pub struct Camera { pub eye: Vec3, pub view: Mat4, pub proj: Mat4 }
/// `fade` is where the fog starts, and where it hides everything.
pub struct Scene { pub fog: Vec3, pub fade: (f32, f32), pub light: f32, pub time: f32 }
/// Loose triangles, by when they are drawn: shadows on the ground, glowing
/// effects, the parts of the display that brighten what is behind, and the rest.
pub struct Layers<'a> { pub shadows: &'a Batch, pub fx: &'a Batch, pub glass: &'a Batch, pub hud: &'a Batch }

pub struct Renderer {
    gl: glow::Context,
    terrain: Program, model: Program, sky: Program, flat: Program, glass: Program,
    terrain_vao: Option<glow::VertexArray>, lods: Vec<(i32, i32)>, chunks: Vec<Chunk>, grid: (usize, usize), origin: Vec3,
    sky_tex: Option<glow::Texture>, water: Option<glow::Texture>, atlas: Option<glow::Texture>, empty: glow::VertexArray,
    batch: (glow::VertexArray, glow::Buffer),
    models: HashMap<String, GpuModel>,
}

/// Pixels, with the origin at the top left, to clip space.
fn screen(w: f32, h: f32) -> Mat4 {
    Mat4::from_cols(vec4(2.0 / w, 0., 0., 0.), vec4(0., -2.0 / h, 0., 0.), vec4(0., 0., -1., 0.), vec4(-1., 1., 0., 1.))
}
pub fn look(eye: Vec3, dir: Vec3) -> Mat4 {
    let r = dir.cross(Vec3::Y).normalize_or(Vec3::X);
    let u = r.cross(dir);
    Mat4::from_cols(vec4(r.x, u.x, -dir.x, 0.), vec4(r.y, u.y, -dir.y, 0.), vec4(r.z, u.z, -dir.z, 0.), vec4(-r.dot(eye), -u.dot(eye), dir.dot(eye), 1.))
}
pub fn perspective(fov_y: f32, aspect: f32, near: f32, far: f32) -> Mat4 {
    let f = 1.0 / (fov_y / 2.0).tan();
    let d = near - far;
    Mat4::from_cols(vec4(f / aspect, 0., 0., 0.), vec4(0., f, 0., 0.), vec4(0., 0., (far + near) / d, -1.), vec4(0., 0., 2.0 * far * near / d, 0.))
}

fn bytes<T: Copy>(v: &[T]) -> &[u8] {
    // SAFETY: only used with plain f32, u32 and u8 arrays, which have no padding.
    unsafe { std::slice::from_raw_parts(v.as_ptr().cast(), std::mem::size_of_val(v)) }
}

impl Renderer {
    pub fn new(gl: glow::Context) -> Result<Self, String> {
        let prog = |vs: &str, fs: &str, names: &[&'static str]| -> Result<Program, String> { unsafe {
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
            Ok(Program { id, at: names.iter().map(|n| (*n, gl.get_uniform_location(id, n))).collect() })
        } };
        unsafe {
            let batch = (gl.create_vertex_array()?, gl.create_buffer()?);
            gl.bind_vertex_array(Some(batch.0));
            gl.bind_buffer(glow::ARRAY_BUFFER, Some(batch.1));
            for (i, n, o) in [(0, 3, 0), (1, 2, 12), (2, 4, 20)] { gl.enable_vertex_attrib_array(i); gl.vertex_attrib_pointer_f32(i, n, glow::FLOAT, false, 36, o); }
            Ok(Self {
                terrain: prog(TERRAIN_VS, TERRAIN_FS, &["vp", "origin", "grid", "cell", "eye", "fog", "far", "time", "water"])?,
                model: prog(MODEL_VS, MODEL_FS, &["vp", "m", "eye", "fog", "far", "light"])?,
                sky: prog(SKY_VS, SKY_FS, &["inv", "fog"])?,
                flat: prog(FLAT_VS, FLAT_FS, &["vp"])?, glass: prog(FLAT_VS, GLASS_FS, &["vp"])?,
                terrain_vao: None, lods: vec![], chunks: vec![], grid: (0, 0), origin: Vec3::ZERO, sky_tex: None, water: None, atlas: None,
                empty: gl.create_vertex_array()?, batch, models: HashMap::new(), gl,
            })
        }
    }

    fn texture(gl: &glow::Context, w: usize, h: usize, px: &[u8]) -> Result<glow::Texture, String> { unsafe {
        let t = gl.create_texture()?;
        gl.bind_texture(glow::TEXTURE_2D, Some(t));
        gl.pixel_store_i32(glow::UNPACK_ALIGNMENT, 1);
        gl.tex_image_2d(glow::TEXTURE_2D, 0, if px.len() == w * h * 4 { glow::RGBA8 } else { glow::RGB8 } as i32, w as i32, h as i32, 0, if px.len() == w * h * 4 { glow::RGBA } else { glow::RGB }, glow::UNSIGNED_BYTE, glow::PixelUnpackData::Slice(Some(px)));
        gl.generate_mipmap(glow::TEXTURE_2D);
        for (k, v) in [(glow::TEXTURE_MIN_FILTER, glow::LINEAR_MIPMAP_LINEAR), (glow::TEXTURE_MAG_FILTER, glow::LINEAR), (glow::TEXTURE_WRAP_S, glow::REPEAT), (glow::TEXTURE_WRAP_T, glow::REPEAT)] { gl.tex_parameter_i32(glow::TEXTURE_2D, k, v as i32); }
        Ok(t)
    } }

    pub fn set_sky(&mut self, i: &Image) -> Result<(), String> { self.sky_tex = Some(Self::texture(&self.gl, i.w, i.h, &i.rgb())?); Ok(()) }

    pub fn set_water(&mut self, w: usize, h: usize, rgb: &[u8]) -> Result<(), String> { self.water = Some(Self::texture(&self.gl, w, h, rgb)?); Ok(()) }

    pub fn set_atlas(&mut self, size: usize, rgba: &[u8]) -> Result<(), String> {
        let t = Self::texture(&self.gl, size, size, rgba)?;
        // Neighbours in the atlas would bleed together in smaller mips.
        unsafe { self.gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_MIN_FILTER, glow::LINEAR as i32); }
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
        self.atlas = Some(Self::texture(gl, w, h, rgb)?);
        for (k, v) in [(glow::TEXTURE_MIN_FILTER, glow::LINEAR), (glow::TEXTURE_WRAP_S, glow::CLAMP_TO_EDGE), (glow::TEXTURE_WRAP_T, glow::CLAMP_TO_EDGE)] { gl.tex_parameter_i32(glow::TEXTURE_2D, k, v as i32); }
        Ok(())
    } }

    pub fn set_terrain(&mut self, t: &Terrain) -> Result<(), String> {
        let gl = &self.gl;
        let mut v: Vec<u8> = Vec::with_capacity(t.height.len() * 16);
        for _ in 0..2 { for ((h, c), &wet) in t.height.iter().zip(&t.color).zip(&t.wet) { v.extend(h.to_le_bytes()); v.extend([c[0], c[1], c[2], if wet && self.water.is_some() { 255 } else { 0 }]); } }
        // One index list per level, shared by all chunks through a base vertex.
        let (mut idx, row, low) = (Vec::<u32>::new(), t.w as u32, (t.w * t.h) as u32);
        let mut lods = vec![];
        for step in [1u32, 2, 4, 8, 16] {
            let start = idx.len();
            let at = |x: u32, z: u32| z * row + x;
            for z in (0..64).step_by(step as usize) { for x in (0..64).step_by(step as usize) {
                let (a, b, c, d) = (at(x, z), at(x + step, z), at(x + step, z + step), at(x, z + step));
                idx.extend([a, d, c, a, c, b]);
            } }
            for k in (0..64).step_by(step as usize) { for (a, b) in [(at(k, 0), at(k + step, 0)), (at(k, 64), at(k + step, 64)), (at(0, k), at(0, k + step)), (at(64, k), at(64, k + step))] {
                idx.extend([a, b, b + low, a, b + low, a + low]);
            } }
            lods.push((start as i32 * 4, (idx.len() - start) as i32));
        }
        unsafe {
            let vao = gl.create_vertex_array()?;
            gl.bind_vertex_array(Some(vao));
            for (target, data) in [(glow::ARRAY_BUFFER, &v[..]), (glow::ELEMENT_ARRAY_BUFFER, bytes(&idx))] {
                gl.bind_buffer(target, Some(gl.create_buffer()?));
                gl.buffer_data_u8_slice(target, data, glow::STATIC_DRAW);
            }
            gl.enable_vertex_attrib_array(0); gl.vertex_attrib_pointer_f32(0, 1, glow::FLOAT, false, 8, 0);
            gl.enable_vertex_attrib_array(1); gl.vertex_attrib_pointer_f32(1, 4, glow::UNSIGNED_BYTE, true, 8, 4);
            self.terrain_vao = Some(vao);
        }
        // The last chunk in each direction overlaps its neighbour by one cell,
        // because w vertices span w - 1 cells.
        let starts = |n: usize| (0..n / 64).map(move |i| (i * 64).min(n - 65));
        self.chunks = starts(t.h).flat_map(|z| starts(t.w).map(move |x| (x, z))).map(|(x, z)| {
            let (mut lo, mut hi) = (f32::MAX, f32::MIN);
            for r in z..=z + 64 { for h in &t.height[r * t.w + x..=r * t.w + x + 64] { lo = lo.min(*h); hi = hi.max(*h); } }
            let p = vec3(t.x0 + x as f32 * CELL, 0.0, t.z0 + z as f32 * CELL);
            Chunk { x, z, min: p + Vec3::Y * lo, max: p + vec3(64.0 * CELL, hi, 64.0 * CELL) }
        }).collect();
        (self.lods, self.grid, self.origin) = (lods, (t.w, t.h), vec3(t.x0, 0.0, t.z0));
        Ok(())
    }

    pub fn add_model(&mut self, name: &str, m: &Model) -> Result<(), String> {
        let gl = &self.gl;
        let mut meshes = vec![];
        let tex = m.textures.iter().map(|t| Self::texture(gl, t.w, t.h, &t.rgb)).collect::<Result<Vec<_>, _>>()?;
        for (part, mesh) in m.parts.iter().enumerate().flat_map(|(i, p)| p.meshes.iter().map(move |m| (i, m))) {
            let v: Vec<f32> = mesh.tris.iter().flat_map(|v| [v.pos.x, v.pos.y, v.pos.z, v.normal.x, v.normal.y, v.normal.z, v.uv[0], v.uv[1]]).collect();
            unsafe {
                let vao = gl.create_vertex_array()?;
                gl.bind_vertex_array(Some(vao));
                gl.bind_buffer(glow::ARRAY_BUFFER, Some(gl.create_buffer()?));
                gl.buffer_data_u8_slice(glow::ARRAY_BUFFER, bytes(&v), glow::STATIC_DRAW);
                for (i, n, o) in [(0, 3, 0), (1, 3, 12), (2, 2, 24)] { gl.enable_vertex_attrib_array(i); gl.vertex_attrib_pointer_f32(i, n, glow::FLOAT, false, 32, o); }
                meshes.push(GpuMesh { part, vao, count: mesh.tris.len() as i32, tex: tex[mesh.texture] });
            }
        }
        self.models.insert(name.into(), GpuModel { joints: m.joints(), meshes });
        Ok(())
    }

    pub fn draw(&self, size: (u32, u32), cam: &Camera, s: &Scene, items: &[Item], l: &Layers) { unsafe {
        let gl = &self.gl;
        let vp = cam.proj * cam.view;
        let mat = |p: &Program, n: &'static str, m: Mat4| gl.uniform_matrix_4_f32_slice(p.at[n].as_ref(), false, &m.to_cols_array());
        let v3 = |p: &Program, n: &'static str, v: Vec3| gl.uniform_3_f32(p.at[n].as_ref(), v.x, v.y, v.z);
        gl.viewport(0, 0, size.0 as i32, size.1 as i32);
        gl.clear_color(s.fog.x, s.fog.y, s.fog.z, 1.0);
        gl.enable(glow::DEPTH_TEST);
        gl.disable(glow::BLEND);
        gl.clear(glow::COLOR_BUFFER_BIT | glow::DEPTH_BUFFER_BIT);
        // Faces in the original data aren't consistently wound.
        gl.disable(glow::CULL_FACE);

        if let Some(vao) = self.terrain_vao {
            let p = &self.terrain;
            gl.use_program(Some(p.id));
            mat(p, "vp", vp); v3(p, "eye", cam.eye); v3(p, "fog", s.fog);
            gl.uniform_2_f32(p.at["far"].as_ref(), s.fade.0, s.fade.1);
            gl.uniform_1_f32(p.at["time"].as_ref(), s.time);
            gl.bind_texture(glow::TEXTURE_2D, self.water);
            gl.uniform_1_f32(p.at["cell"].as_ref(), CELL);
            gl.uniform_4_f32(p.at["origin"].as_ref(), self.origin.x, 0.0, self.origin.z, 0.0);
            gl.uniform_2_i32(p.at["grid"].as_ref(), self.grid.0 as i32, self.grid.1 as i32);
            gl.bind_vertex_array(Some(vao));
            let planes = { let r = vp.transpose(); [r.w_axis + r.x_axis, r.w_axis - r.x_axis, r.w_axis + r.y_axis, r.w_axis - r.y_axis, r.w_axis + r.z_axis] };
            for c in &self.chunks {
                let d = (cam.eye.clamp(c.min, c.max) - cam.eye).length();
                let seen = planes.iter().all(|p| { let n = p.truncate(); n.dot(Vec3::select(n.cmpge(Vec3::ZERO), c.max, c.min)) + p.w >= 0.0 });
                if d > s.fade.1 || !seen { continue; }
                let l = [700.0, 1500.0, 3000.0, 6000.0].iter().take_while(|&&r| d > r).count();
                gl.draw_elements_base_vertex(glow::TRIANGLES, self.lods[l].1, glow::UNSIGNED_INT, self.lods[l].0, (c.z * self.grid.0 + c.x) as i32);
            }
        }

        let p = &self.model;
        gl.use_program(Some(p.id));
        mat(p, "vp", vp); v3(p, "eye", cam.eye); v3(p, "fog", s.fog);
        gl.uniform_2_f32(p.at["far"].as_ref(), s.fade.0, s.fade.1);
        gl.uniform_1_f32(p.at["light"].as_ref(), s.light);
        for (name, m, pose) in items {
            let Some(model) = self.models.get(name) else { continue };
            let at = pose_parts(&model.joints, *pose);
            for g in &model.meshes { mat(p, "m", *m * at[g.part]); gl.bind_texture(glow::TEXTURE_2D, Some(g.tex)); gl.bind_vertex_array(Some(g.vao)); gl.draw_arrays(glow::TRIANGLES, 0, g.count); }
        }

        gl.depth_func(glow::LEQUAL);
        gl.use_program(Some(self.sky.id));
        let rot = Mat4::from_mat3(glam::Mat3::from_mat4(cam.view));
        mat(&self.sky, "inv", (cam.proj * rot).inverse()); v3(&self.sky, "fog", s.fog);
        gl.bind_texture(glow::TEXTURE_2D, self.sky_tex);
        gl.bind_vertex_array(Some(self.empty));
        gl.draw_arrays(glow::TRIANGLES, 0, 3);

        gl.enable(glow::BLEND);
        gl.bind_vertex_array(Some(self.batch.0));
        gl.bind_texture(glow::TEXTURE_2D, self.atlas);
        gl.bind_buffer(glow::ARRAY_BUFFER, Some(self.batch.1));
        gl.depth_mask(false);
        let flat = screen(size.0 as f32, size.1 as f32);
        for (b, m, from, to) in [(l.shadows, vp, glow::SRC_ALPHA, glow::ONE_MINUS_SRC_ALPHA), (l.fx, vp, glow::SRC_ALPHA, glow::ONE), (l.glass, flat, glow::DST_COLOR, glow::ONE), (l.hud, flat, glow::SRC_ALPHA, glow::ONE_MINUS_SRC_ALPHA)] {
            if m == flat { gl.disable(glow::DEPTH_TEST); }
            gl.blend_func(from, to);
            let p = if from == glow::DST_COLOR { &self.glass } else { &self.flat };
            gl.use_program(Some(p.id));
            mat(p, "vp", m);
            gl.buffer_data_u8_slice(glow::ARRAY_BUFFER, bytes(&b.v), glow::STREAM_DRAW);
            gl.draw_arrays(glow::TRIANGLES, 0, (b.v.len() / 9) as i32);
        }
        gl.depth_mask(true);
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
