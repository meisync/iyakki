//! The STORE tile's side of the store: the trait the screens call (`engine`) and its fake (`fake`).

pub mod ai;
pub mod drivers;
pub mod engine;
pub mod facts;
pub mod port;
pub mod setup_hw;
pub mod shell;
pub mod switch;
pub mod setup_svc;
pub mod fake;
pub mod store;
pub mod store_drivers;

/// What the screen tells the shell after an event.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Flow {
    Stay,
    Back,
}

#[cfg(test)]
mod fake_tests;
