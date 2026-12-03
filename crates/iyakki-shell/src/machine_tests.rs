//! The made-up machine the core of a shell test answers from (F-SDK-2330): the function keys, the Touch Bar sliders and the screen saver ask the core
//! (`host().backlight_step`, `radio_toggle`, `panel_hold`), and in a test the core reads and writes a folder the test made instead of `/sys`.

use std::path::Path;

/// From now on the core of THIS thread answers from `sys` (as both its `/sys` and its `/proc`), and keeps the screen's old brightness in `restore` when
/// one is given. The guards are left on the thread, which ends with the test.
pub(crate) fn made_up_machine(sys: &Path, restore: Option<&Path>) {
    std::mem::forget(iyakki_agent::hostdevices::TestRoots::set(sys.to_path_buf(), sys.to_path_buf()));
    if let Some(r) = restore {
        std::mem::forget(iyakki_agent::hostdevices::TestRestore::set(r.to_path_buf()));
    }
}
