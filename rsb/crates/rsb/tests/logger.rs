//! The panic hook is process-wide, so this test has its own test binary.

use std::panic;
use std::sync::Arc;

#[test]
fn the_cleanup_hook_is_installed_even_when_the_log_cannot_open() {
    let not_a_directory = std::env::current_exe().unwrap();
    let original = panic::take_hook();
    // Replacing the hook drops its capture. No actual panic or appbar needed.
    let marker = Arc::new(());
    let previous = Arc::downgrade(&marker);
    panic::set_hook(Box::new(move |_| {
        let _ = &marker;
    }));
    let result = rsb_app::logger::init(&not_a_directory);
    let replaced = previous.upgrade().is_none();
    panic::set_hook(original);
    assert!(result.is_err());
    assert!(replaced);
}
