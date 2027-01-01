//! Quilldown core library: portable behaviour shared by the desktop shell and
//! the test-suite. Nothing in here depends on a windowing system.

pub mod completion;
pub mod format;
pub mod settings;
pub mod stats;
pub mod system;
pub mod updater;

pub const APP_NAME: &str = "Quilldown";
pub const APP_ID: &str = "quilldown";
pub const APP_TAGLINE: &str = "轻巧落笔，安静成文";
pub const VERSION: &str = env!("CARGO_PKG_VERSION");
pub const AUTHOR: &str = "Sohoad";
pub const REPO_OWNER: &str = "Sohoad";
pub const REPO_NAME: &str = "quilldown";
pub const REPO_URL: &str = "https://github.com/Sohoad/quilldown";
pub const RELEASES_URL: &str = "https://github.com/Sohoad/quilldown/releases";

/// Files larger than this use a longer preview debounce and open the editor
/// without soft wrap (long table rows would otherwise be wrapped on every
/// frame). Rendering stays fully virtualised, so nothing visible changes.
pub const LARGE_FILE_BYTES: usize = 512 * 1024;
/// Above this size the preview debounce grows again so a burst of typing on
/// a multi-megabyte document queues at most one rebuild.
pub const HUGE_FILE_BYTES: usize = 3 * 1024 * 1024;
