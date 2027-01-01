//! Share, inside EASI: the page that frames the editor keeps the file, so it is the one that can
//! copy a link to it. The editor only asks, with `<app>:share`. An editor with no host page (the
//! desktop app, a page of its own) has no link to give, and keeps its own Share.

use std::cell::Cell;

thread_local! {
    static HOSTED: Cell<bool> = const { Cell::new(false) };
    /// Requests no host took: what a test reads ([`take_shares`]).
    static ASKED: Cell<u32> = const { Cell::new(0) };
}

/// Whether an EASI page frames this editor, so Share copies a link.
pub fn hosted() -> bool {
    HOSTED.get()
}

/// [`crate::connect`] found the host page. Tests call it to play one.
pub fn set_hosted(hosted: bool) {
    HOSTED.set(hosted);
}

/// Asks the host page to share the file (`<app>:share`), and says whether there is one to ask:
/// on `false` the app does what its own Share does. Posted at once, as the browser lets a page
/// write the clipboard only shortly after the click.
pub fn share() -> bool {
    if !hosted() {
        return false;
    }
    #[cfg(target_arch = "wasm32")]
    crate::web::post_share();
    #[cfg(not(target_arch = "wasm32"))]
    ASKED.set(ASKED.get() + 1);
    true
}

/// How many times [`share`] asked since the last call, in a build with no page to ask.
pub fn take_shares() -> u32 {
    ASKED.take()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_hosted_editor_asks() {
        assert!(!share(), "no host page: the app's own Share runs");
        assert_eq!(take_shares(), 0);
        set_hosted(true);
        assert!(share());
        assert_eq!(take_shares(), 1);
        assert_eq!(take_shares(), 0, "taken once");
        set_hosted(false);
    }

    #[test]
    fn a_file_that_left_live_editing_can_still_be_shared() {
        set_hosted(true);
        crate::with(|live| live.leave(crate::PASSWORD));
        assert!(share());
        set_hosted(false);
    }
}
