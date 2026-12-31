use std::time::Duration;

use viiiv_aivoice2::Failure;

pub(crate) type Result<T> = std::result::Result<T, Failure>;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Role {
    Button,
    Field,
    Image,
    Text,
    /// A dialog of the system that hangs on the window.
    Sheet,
}

/// One element of the window, in the order of the tree.
#[derive(Clone, Debug)]
pub(crate) struct Element {
    /// Nothing for what has no use here, such as groups.
    pub(crate) role: Option<Role>,
    pub(crate) depth: usize,
    /// Empty for a field, and for most of what the app has not named.
    pub(crate) label: String,
    /// Of a field. The app tells it only while the field has the focus.
    pub(crate) value: String,
    pub(crate) is_focused: bool,
}

#[derive(Clone, Debug)]
pub(crate) struct Screen {
    pub(crate) title: String,
    pub(crate) elements: Vec<Element>,
}

impl Screen {
    pub(crate) fn find(&self, role: Role, label: &str) -> Option<usize> {
        let mut elements = self.elements.iter();
        elements.position(|it| it.role == Some(role) && it.label == label)
    }
}

/// What can be done with the app from the background. An index is one of the last `screen`.
pub(crate) trait App {
    fn screen(&mut self) -> Result<Screen>;
    /// Makes the app describe its screen anew, since it sometimes goes on with an old one.
    fn renew(&mut self) -> Result<()>;
    fn press(&mut self, index: usize) -> Result<()>;
    fn focus(&mut self, index: usize) -> Result<()>;
    /// Replaces everything in the field that has the focus.
    fn replace_text(&mut self, text: &str) -> Result<()>;
    fn press_return(&mut self) -> Result<()>;
    /// Chooses from the menu bar. False if the item is not there or cannot be chosen now.
    fn choose(&mut self, path: &[&str]) -> Result<bool>;
    /// Fails once the time that `allow` gave is over.
    fn wait(&mut self, time: Duration) -> Result<()>;
    fn allow(&mut self, time: Duration);
}
