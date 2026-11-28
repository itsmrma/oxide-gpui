//! The host shell integration of Core: opening links and showing folders.

use oxide_core::System;
use oxide_platform::system as os;

pub struct HostSystem;

impl HostSystem {
    pub fn new() -> Self {
        Self
    }
}

impl Default for HostSystem {
    fn default() -> Self {
        Self::new()
    }
}

impl System for HostSystem {
    fn open_url(&self, url: &str) {
        // Core passes only links it has checked: https GitHub pages and https links to other hosts the user confirmed.
        os::open_url(url);
    }

    fn reveal_in_finder(&self, path: &std::path::Path) {
        os::reveal_in_file_manager(path);
    }
}
