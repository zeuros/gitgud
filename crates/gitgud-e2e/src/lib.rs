//! End-to-end scenarios: a `Driver` clicks, types and reads the app by label, headless or on a real window.

pub mod demo_repo;
pub mod driver;
pub mod fake_claude;
pub mod headless;
pub mod live;
pub mod scenarios;

/// The window every scenario runs in, in points: HD.
pub const WINDOW_SIZE: [f32; 2] = [1280.0, 720.0];
