//! The permission layer of the shell is `iyakki_core_local::osguard` (moved below the shell with F-SDK-1360, so the core builds the chat run starter
//! without the shell); the shell keeps its tests here.

pub use iyakki_core_local::osguard::OsGuard;

#[cfg(test)]
#[path = "shell_osguard_tests.rs"]
mod tests;
