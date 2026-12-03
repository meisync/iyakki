//! FLOWS on the UI SDK, the shell's side: the app's `FlowsPort` over the account's flows jobs. The conversions moved to `iyakki-flows-sdkport` (F-SDK-3010) so
//! the agent's browser tile host reads the same engine the same way; this module is the shell's door to it.

pub use iyakki_flows_sdkport::port::*;

use super::AppCx;

/// The port over the person's flows environment; `None` where the program is not given the facet (the UI over the core's socket).
pub fn core_flows_port(cx: &AppCx) -> Option<CoreFlowsPort> {
    let env = cx.services.flows_jobs(&cx.session.user, &cx.session.policy)?;
    Some(CoreFlowsPort::over(env))
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_time_words_are_the_native_tiles_own() {
        for ms in [0, 1500, 5_000, 59_000, 180_000, 3_599_000, 7_200_000, 90_000_000, 400_000_000, 999, 1_000, 125_000, 3_780_000] {
            assert_eq!(iyakki_flows_sdkport::text::ago_text(ms), iyakki_tile_flows::flows_view::ago_text(ms));
            assert_eq!(iyakki_flows_sdkport::text::dur_text(ms), iyakki_tile_flows::flows_view::dur_text(ms));
        }
    }
}
