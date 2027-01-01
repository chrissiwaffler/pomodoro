//! POMODORO as a library, so the timer's brain can be tested without a window.
//!
//! The binary is a thin shell: [`app`] opens the panel and pumps the frame loop; everything
//! that can be decided without a screen lives in [`state`] and [`config`].

pub mod app;
pub mod config;
pub mod native;
pub mod session;
pub mod sound;
pub mod state;
pub mod ui;
