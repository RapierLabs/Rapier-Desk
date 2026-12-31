use gpui::Window;

/// Validates that password input contains only printable ASCII characters (no CJK IME text,
/// full-width punctuation, emojis, or control characters).
pub fn is_valid_password_input(text: &str) -> bool {
    text.chars().all(|c| c.is_ascii() && !c.is_ascii_control())
}

/// Guards password fields against Chinese/non-ASCII IME composition.
///
/// On macOS, activating the guard:
/// 1. Discards any in-progress IME preedit/marked text.
/// 2. Restricts the window's `NSTextInputContext.allowedInputSourceLocales` to
///    `NSAllRomanInputSourcesLocaleIdentifier`, switching Apple's Pinyin/IME to ASCII.
/// 3. Enables Carbon Secure Event Input (`EnableSecureEventInput`) to block third-party IMEs
///    (e.g. Sogou, WeChat IME, Rime).
///
/// Deactivating reverses step 3 before step 2 so the user's previous input method is restored.
#[derive(Default)]
pub struct PasswordImeGuard {
    active: bool,
    #[cfg(all(target_os = "macos", not(test)))]
    secure_input_enabled: bool,
}

impl PasswordImeGuard {
    pub fn is_active(&self) -> bool {
        self.active
    }

    pub fn activate(&mut self, window: &Window) {
        if self.active {
            return;
        }
        #[cfg(all(target_os = "macos", not(test)))]
        {
            if !macos::is_appkit_window(window) {
                return;
            }
            macos::restrict_to_roman_input_source(Some(window));
            self.secure_input_enabled = macos::enable_secure_event_input();
        }
        #[cfg(not(all(target_os = "macos", not(test))))]
        let _ = window;
        self.active = true;
    }

    pub fn deactivate(&mut self, window: Option<&Window>) {
        if !self.active {
            return;
        }
        #[cfg(all(target_os = "macos", not(test)))]
        {
            if self.secure_input_enabled {
                macos::disable_secure_event_input();
                self.secure_input_enabled = false;
            }
            macos::restore_all_input_sources(window);
        }
        #[cfg(not(all(target_os = "macos", not(test))))]
        let _ = window;
        self.active = false;
    }
}

impl Drop for PasswordImeGuard {
    fn drop(&mut self) {
        self.deactivate(None);
    }
}

#[cfg(all(target_os = "macos", not(test)))]
mod macos {
    use gpui::Window;
    use objc2::MainThreadMarker;
    use objc2::rc::Retained;
    use objc2_app_kit::{NSAllRomanInputSourcesLocaleIdentifier, NSTextInputContext, NSView};
    use objc2_foundation::NSArray;
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};

    #[link(name = "Carbon", kind = "framework")]
    unsafe extern "C" {
        fn EnableSecureEventInput() -> i32;
        fn DisableSecureEventInput() -> i32;
    }

    pub fn is_appkit_window(window: &Window) -> bool {
        matches!(
            HasWindowHandle::window_handle(window).map(|h| h.as_raw()),
            Ok(RawWindowHandle::AppKit(_))
        )
    }

    fn text_input_context(window: Option<&Window>) -> Option<Retained<NSTextInputContext>> {
        if let Some(window) = window
            && let Ok(handle) = HasWindowHandle::window_handle(window)
            && let RawWindowHandle::AppKit(appkit) = handle.as_raw()
        {
            // SAFETY: `appkit.ns_view` is a valid AppKit `NSView` owned by the live GPUI window.
            let view: &NSView = unsafe { &*(appkit.ns_view.as_ptr().cast::<NSView>()) };
            if let Some(ctx) = view.inputContext() {
                return Some(ctx);
            }
        }
        MainThreadMarker::new().and_then(NSTextInputContext::currentInputContext)
    }

    pub fn restrict_to_roman_input_source(window: Option<&Window>) {
        let Some(ctx) = text_input_context(window) else {
            return;
        };
        ctx.discardMarkedText();
        // SAFETY: AppKit constant static `&NSString` on main thread.
        let roman_locale = unsafe { NSAllRomanInputSourcesLocaleIdentifier };
        let locales = NSArray::from_slice(&[roman_locale]);
        ctx.setAllowedInputSourceLocales(Some(&locales));
    }

    pub fn restore_all_input_sources(window: Option<&Window>) {
        let Some(ctx) = text_input_context(window) else {
            return;
        };
        ctx.setAllowedInputSourceLocales(None);
    }

    pub fn enable_secure_event_input() -> bool {
        // SAFETY: Carbon Secure Event Input API, balanced by `DisableSecureEventInput`.
        let status = unsafe { EnableSecureEventInput() };
        if status != 0 {
            tracing::warn!(status, "EnableSecureEventInput returned non-zero status");
            false
        } else {
            true
        }
    }

    pub fn disable_secure_event_input() {
        // SAFETY: Called only when `EnableSecureEventInput()` previously returned 0.
        let status = unsafe { DisableSecureEventInput() };
        if status != 0 {
            tracing::warn!(status, "DisableSecureEventInput returned non-zero status");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn password_validator_accepts_printable_ascii_only() {
        assert!(is_valid_password_input(""));
        assert!(is_valid_password_input(
            "abcXYZ123!@#$%^&*()_+-=[]{}|;':,.<>/?~` "
        ));
        assert!(!is_valid_password_input("中文"));
        assert!(!is_valid_password_input("pass中文123"));
        assert!(!is_valid_password_input("pass！"));
        assert!(!is_valid_password_input("pass🔒"));
        assert!(!is_valid_password_input("pass\n"));
        assert!(!is_valid_password_input("pass\t"));
    }

    #[test]
    fn password_ime_guard_deactivate_is_idempotent() {
        let mut guard = PasswordImeGuard::default();
        assert!(!guard.is_active());
        guard.deactivate(None);
        assert!(!guard.is_active());
    }
}
