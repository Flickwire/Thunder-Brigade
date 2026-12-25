//! The editor's windows: lists of scenarios, options, the summary and information.
use crate::{hud::Pen, nav::{Hands, Nav}};
use thunder_brigade::assets::{draft::Draft, page::Book, source::Source};

pub enum Sheet { New, Load, Save, Options, Summary, /// About a kind of object.
    Info(String), /// Save changes? What was asked for comes after.
    Warning(After), /// A message with an OK button.
    Note(String) }
/// What waits for the player to decide about unsaved changes.
#[derive(Clone, Debug, PartialEq)]
pub enum After { New, Load, Leave }
pub enum Said { /// Start afresh from this template.
    Fresh(Draft), /// Another scenario was opened, by name.
    Opened(String, Draft), /// It was saved under this name.
    Saved(String), /// Go on, whether it was saved or not.
    Go(After) }

#[derive(Default)]
pub struct Windows { open: Vec<Sheet> }

#[allow(unused_variables)]
impl Windows {
    pub fn show(&mut self, s: Sheet) { self.open.push(s); }
    pub fn open(&self) -> bool { !self.open.is_empty() }
    pub fn typing(&self) -> bool { false }
    /// One frame of the top window's input, and drawing them all.
    pub fn run(&mut self, d: &mut Pen, book: &Book, nav: &Nav, hands: &Hands, src: &Source, draft: &mut Draft, team: u8, name: &str) -> Option<Said> { None }
}
