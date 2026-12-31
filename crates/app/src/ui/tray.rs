use std::sync::Arc;
use std::sync::atomic::AtomicBool;

use crossbeam_channel::Sender;

use crate::engine::types::EngineCommand;

/// Pre-rendered 36×36 px (`18×18 pt` @2x Retina) monochrome template PNG for macOS menu bar.
#[cfg_attr(not(any(all(target_os = "macos", not(test)), test)), allow(dead_code))]
const TRAY_ICON_PNG: &[u8] = include_bytes!("../../../../assets/tray-icon@2x.png");

/// Cross-platform system menu bar / tray status item controller.
///
/// On macOS, wraps an `NSStatusItem` on `NSStatusBar::systemStatusBar()` with a template
/// icon that automatically adapts to Light and Dark menu bars, and a native `NSMenu` for
/// restoring, hiding, or quitting Rapier Desk.
///
/// On other platforms (and during unit tests), compiles to a zero-sized no-op.
pub struct StatusBarTray {
    #[cfg(all(target_os = "macos", not(test)))]
    inner: Option<macos::Inner>,
}

impl StatusBarTray {
    pub fn new(cmd_tx: Sender<EngineCommand>, allow_quit: Arc<AtomicBool>) -> Self {
        #[cfg(all(target_os = "macos", not(test)))]
        {
            Self {
                inner: macos::Inner::new(cmd_tx, allow_quit),
            }
        }
        #[cfg(not(all(target_os = "macos", not(test))))]
        {
            let _ = (cmd_tx, allow_quit);
            Self {}
        }
    }

    pub fn update_locale(&self) {
        #[cfg(all(target_os = "macos", not(test)))]
        if let Some(inner) = &self.inner {
            inner.update_locale();
        }
    }

    pub fn remove(&self) {
        #[cfg(all(target_os = "macos", not(test)))]
        if let Some(inner) = &self.inner {
            inner.remove();
        }
    }
}

#[cfg(all(target_os = "macos", not(test)))]
mod macos {
    use std::cell::Cell;
    use std::panic::{AssertUnwindSafe, catch_unwind};
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering};

    use crossbeam_channel::Sender;
    use objc2::rc::Retained;
    use objc2::runtime::{AnyObject, NSObject};
    use objc2::{
        AnyThread, DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send, sel,
    };
    use objc2_app_kit::{
        NSApplication, NSImage, NSMenu, NSMenuItem, NSStatusBar, NSStatusItem,
        NSVariableStatusItemLength,
    };
    use objc2_foundation::{NSData, NSSize, NSString};
    use rust_i18n::t;

    use super::TRAY_ICON_PNG;
    use crate::engine::types::EngineCommand;

    struct TrayTargetIvars {
        cmd_tx: Sender<EngineCommand>,
        allow_quit: Arc<AtomicBool>,
    }

    define_class!(
        // SAFETY:
        // - `NSObject` has no subclassing requirements.
        // - `TrayActionTarget` does not implement `Drop`.
        #[unsafe(super(NSObject))]
        #[thread_kind = MainThreadOnly]
        #[ivars = TrayTargetIvars]
        struct TrayActionTarget;

        impl TrayActionTarget {
            #[unsafe(method(showWindow:))]
            fn show_window(&self, _sender: Option<&AnyObject>) {
                let _ = catch_unwind(AssertUnwindSafe(|| {
                    let Some(mtm) = MainThreadMarker::new() else {
                        return;
                    };
                    let app = NSApplication::sharedApplication(mtm);
                    app.unhide(None);
                    for window in app.windows().iter() {
                        if window.isMiniaturized() {
                            window.deminiaturize(None);
                        }
                    }
                    #[allow(deprecated)]
                    app.activateIgnoringOtherApps(true);
                }));
            }

            #[unsafe(method(hideWindow:))]
            fn hide_window(&self, _sender: Option<&AnyObject>) {
                let _ = catch_unwind(AssertUnwindSafe(|| {
                    let Some(mtm) = MainThreadMarker::new() else {
                        return;
                    };
                    NSApplication::sharedApplication(mtm).hide(None);
                }));
            }

            #[unsafe(method(quitApp:))]
            fn quit_app(&self, _sender: Option<&AnyObject>) {
                let _ = catch_unwind(AssertUnwindSafe(|| {
                    self.ivars().allow_quit.store(true, Ordering::SeqCst);
                    let _ = self.ivars().cmd_tx.try_send(EngineCommand::Shutdown);
                    let Some(mtm) = MainThreadMarker::new() else {
                        return;
                    };
                    NSApplication::sharedApplication(mtm).terminate(None);
                }));
            }
        }
    );

    impl TrayActionTarget {
        fn new(
            mtm: MainThreadMarker,
            cmd_tx: Sender<EngineCommand>,
            allow_quit: Arc<AtomicBool>,
        ) -> Retained<Self> {
            let this = mtm
                .alloc::<Self>()
                .set_ivars(TrayTargetIvars { cmd_tx, allow_quit });
            // SAFETY: `NSObject`'s `init` is the designated initializer.
            unsafe { msg_send![super(this), init] }
        }
    }

    pub struct Inner {
        status_item: Retained<NSStatusItem>,
        _menu: Retained<NSMenu>,
        show_item: Retained<NSMenuItem>,
        hide_item: Retained<NSMenuItem>,
        quit_item: Retained<NSMenuItem>,
        // `NSMenuItem.target` is a weak reference in AppKit, so we retain the target here.
        _target: Retained<TrayActionTarget>,
        removed: Cell<bool>,
    }

    impl Inner {
        pub fn new(cmd_tx: Sender<EngineCommand>, allow_quit: Arc<AtomicBool>) -> Option<Self> {
            let mtm = MainThreadMarker::new()?;
            let status_bar = NSStatusBar::systemStatusBar();
            let status_item = status_bar.statusItemWithLength(NSVariableStatusItemLength);

            if let Some(button) = status_item.button(mtm) {
                let data = NSData::with_bytes(TRAY_ICON_PNG);
                if let Some(image) = NSImage::initWithData(NSImage::alloc(), &data) {
                    image.setSize(NSSize::new(18.0, 18.0));
                    image.setTemplate(true);
                    button.setImage(Some(&image));
                }
                button.setToolTip(Some(&NSString::from_str("Rapier Desk")));
            }

            let target = TrayActionTarget::new(mtm, cmd_tx, allow_quit);
            let target_obj: &AnyObject = target.as_ref();

            let menu = NSMenu::initWithTitle(mtm.alloc(), &NSString::from_str("Rapier Desk"));
            let empty_key = NSString::new();

            let show_label = t!("common.menu.show_window").into_owned();
            let hide_label = t!("common.menu.hide_window").into_owned();
            let quit_label = t!("common.menu.quit").into_owned();

            // SAFETY: Selectors match the methods declared on `TrayActionTarget` above, and
            // `target` is retained inside `Inner` for the entire lifetime of `menu`.
            let show_item = unsafe {
                let item = NSMenuItem::initWithTitle_action_keyEquivalent(
                    mtm.alloc(),
                    &NSString::from_str(&show_label),
                    Some(sel!(showWindow:)),
                    &empty_key,
                );
                item.setTarget(Some(target_obj));
                item
            };
            let hide_item = unsafe {
                let item = NSMenuItem::initWithTitle_action_keyEquivalent(
                    mtm.alloc(),
                    &NSString::from_str(&hide_label),
                    Some(sel!(hideWindow:)),
                    &empty_key,
                );
                item.setTarget(Some(target_obj));
                item
            };
            let separator = NSMenuItem::separatorItem(mtm);
            let quit_item = unsafe {
                let item = NSMenuItem::initWithTitle_action_keyEquivalent(
                    mtm.alloc(),
                    &NSString::from_str(&quit_label),
                    Some(sel!(quitApp:)),
                    &empty_key,
                );
                item.setTarget(Some(target_obj));
                item
            };

            menu.addItem(&show_item);
            menu.addItem(&hide_item);
            menu.addItem(&separator);
            menu.addItem(&quit_item);
            status_item.setMenu(Some(&menu));

            Some(Self {
                status_item,
                _menu: menu,
                show_item,
                hide_item,
                quit_item,
                _target: target,
                removed: Cell::new(false),
            })
        }

        pub fn update_locale(&self) {
            self.show_item
                .setTitle(&NSString::from_str(&t!("common.menu.show_window")));
            self.hide_item
                .setTitle(&NSString::from_str(&t!("common.menu.hide_window")));
            self.quit_item
                .setTitle(&NSString::from_str(&t!("common.menu.quit")));
        }

        pub fn remove(&self) {
            if !self.removed.replace(true) {
                NSStatusBar::systemStatusBar().removeStatusItem(&self.status_item);
            }
        }
    }

    impl Drop for Inner {
        fn drop(&mut self) {
            self.remove();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn embedded_tray_icon_is_valid_png() {
        assert!(TRAY_ICON_PNG.len() > 100);
        assert_eq!(
            &TRAY_ICON_PNG[..8],
            &[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A]
        );
    }

    #[test]
    fn status_bar_tray_noop_in_tests() {
        let (tx, _rx) = crossbeam_channel::bounded(4);
        let allow_quit = Arc::new(AtomicBool::new(false));
        let tray = StatusBarTray::new(tx, allow_quit);
        tray.update_locale();
        tray.remove();
    }
}
