//! The same program as `fetchcord`, built on Windows without a console window,
//! so a double click starts the background app and nothing flashes up.
#![cfg_attr(windows, windows_subsystem = "windows")]

include!("main.rs");
