//! The operating system's clipboard, which winit does not offer.
//!
//! The view never sees it: the platform takes the selected text from the view to
//! copy it, and hands pasted text to the view as an input.

/// The clipboard, opened the first time it is used and then kept. On Linux what
/// an app copies is served by that app, so closing it early would lose it.
#[derive(Default)]
pub(super) struct Clipboard {
    system: Option<arboard::Clipboard>,
}

impl Clipboard {
    /// The text on the clipboard. `None` if it holds none or cannot be read.
    pub fn text(&mut self) -> Option<String> {
        match self.system()?.get_text() {
            Ok(text) => Some(text),
            // An empty clipboard, or one holding a picture, is not a failure.
            Err(arboard::Error::ContentNotAvailable) => None,
            Err(error) => {
                eprintln!("cindra: could not paste: {error}");
                None
            }
        }
    }

    /// Puts `text` on the clipboard. Returns whether it got there, so that a cut
    /// does not delete what was never copied.
    pub fn set_text(&mut self, text: &str) -> bool {
        let Some(system) = self.system() else {
            return false;
        };
        match system.set_text(text) {
            Ok(()) => true,
            Err(error) => {
                eprintln!("cindra: could not copy: {error}");
                false
            }
        }
    }

    fn system(&mut self) -> Option<&mut arboard::Clipboard> {
        if self.system.is_none() {
            match arboard::Clipboard::new() {
                Ok(system) => self.system = Some(system),
                Err(error) => eprintln!("cindra: no clipboard: {error}"),
            }
        }
        self.system.as_mut()
    }
}
