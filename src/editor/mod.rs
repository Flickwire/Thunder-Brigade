//! The scenario editor's screen: a map to put things on, with menus of its own.
mod windows;
use crate::{hud::Pen, map::Chart, nav::{Hands, Nav}, render::Renderer};
use thunder_brigade::assets::{draft::Draft, page::Book, source::Source, ui::Atlas};
use windows::{Said, Windows};

pub struct Editor { draft: Draft, /// As the title shows it: "Untitled" until it's saved.
    name: String, /// The side being edited.
    team: u8, windows: Windows }

#[allow(unused_variables)]
impl Editor {
    /// Opens a scenario, by its path without the ending.
    pub fn open(src: &Source, mission: &str) -> Result<Self, String> {
        let draft = Draft::parse(&src.read(&format!("{mission}.sce")).map_err(|e| e.to_string())?)?;
        Ok(Self { draft, name: crate::menu::title(src, mission), team: 0, windows: Windows::default() })
    }
    pub fn pictures(&self) -> Vec<String> { std::iter::once("ScenarioEditorBackground").chain(windows::PICTURES).map(Into::into).collect() }
    /// The turning model that a window shows, and where.
    pub fn model(&self) -> Option<(String, [f32; 4])> { self.windows.model() }
    pub fn typing(&self) -> bool { self.windows.typing() }
    /// One frame: takes the input, and draws all that goes under the map. Gives the
    /// scenario to go back to once it's time to leave.
    pub fn run(&mut self, d: &mut Pen, book: &Book, nav: &Nav, hands: &Hands, src: &Source, dt: f32, sound: &dyn Fn(&str)) -> Option<String> { nav.back.then(|| self.name.clone()) }
    /// The map, and what goes over it: menus, windows and the pointer. `laid` is the
    /// scale of the screen and where its 640x480 middle starts.
    pub fn over(&mut self, r: &Renderer, chart: &mut Chart, a: &Atlas, size: (u32, u32), laid: (f32, f32, f32)) -> Result<(), String> { Ok(()) }
}
