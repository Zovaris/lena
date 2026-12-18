//! What the chrome and the pickers ask the app for. They emit intents through [`Intents`]
//! instead of calling the app's dispatch, and the app decides how each is carried out.

use rune::Tx;

use crate::actions::Action;
use crate::picker::{Picker, Response};

/// The app as the interface sees it.
pub trait Intents: 'static {
    /// Runs `action` as its shortcut would; false when it did not apply.
    fn act(&mut self, action: Action, tx: &mut Tx) -> bool;
    /// The open picker, if any.
    fn picker(&mut self) -> &mut Option<Picker>;
    /// Does what a picker's response asks: close it, open what was picked, and so on.
    fn respond(&mut self, response: Response, tx: &mut Tx);
}
