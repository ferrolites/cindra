//! Describing a window, and what can go wrong opening one.

use std::fmt;

/// How the window should look when it opens.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WindowConfig {
    /// Shown in the title bar.
    pub title: String,
    /// Inner size in pixels.
    pub size: (u32, u32),
    /// The smallest the user may make it.
    pub min_size: Option<(u32, u32)>,
}

impl WindowConfig {
    /// A window with this title and a default size.
    pub fn new(title: impl Into<String>) -> Self {
        Self {
            title: title.into(),
            size: (960, 640),
            min_size: None,
        }
    }

    /// Sets the inner size in pixels.
    pub fn size(mut self, width: u32, height: u32) -> Self {
        self.size = (width, height);
        self
    }

    /// Sets the smallest inner size the user may resize to.
    pub fn min_size(mut self, width: u32, height: u32) -> Self {
        self.min_size = Some((width, height));
        self
    }
}

impl Default for WindowConfig {
    fn default() -> Self {
        Self::new("Cindra")
    }
}

/// The operating system refused something. The text comes from the system.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PlatformError {
    /// The event loop could not start or stopped with an error.
    EventLoop(String),
    /// The window could not be created.
    Window(String),
    /// The window's drawing surface could not be set up.
    Surface(String),
}

impl fmt::Display for PlatformError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::EventLoop(why) => write!(f, "event loop failed: {why}"),
            Self::Window(why) => write!(f, "could not create the window: {why}"),
            Self::Surface(why) => write!(f, "could not set up drawing: {why}"),
        }
    }
}

impl std::error::Error for PlatformError {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builder_sets_each_part() {
        let config = WindowConfig::new("Team").size(800, 500).min_size(400, 300);
        assert_eq!(config.title, "Team");
        assert_eq!(config.size, (800, 500));
        assert_eq!(config.min_size, Some((400, 300)));
        assert_eq!(WindowConfig::default().min_size, None);
    }
}
