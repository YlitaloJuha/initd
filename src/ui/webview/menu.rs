//! The Edit menu. Pages need it for copy and paste, and macOS adds AutoFill to
//! it, whose Passwords item opens a list that belongs to macOS. initd asks only
//! for the menu to be shown and learns nothing about the logins in the list.
use block2::RcBlock;
use objc2::{
    MainThreadOnly, define_class, msg_send,
    rc::Retained,
    runtime::{AnyObject, NSObjectProtocol},
    sel,
};
use objc2_app_kit::{NSApplication, NSMenu, NSMenuItem, NSView, NSWorkspace};
use objc2_foundation::{MainThreadMarker, NSObject, NSPoint, NSRunLoop, NSString, ns_string};
use std::cell::RefCell;

thread_local! {
    // An item does not keep its target, so that is kept here with the menu.
    static EDIT: RefCell<Option<(Retained<NSMenu>, Retained<Opener>)>> = const { RefCell::new(None) };
}

define_class!(
    // NSObject has no special subclassing requirements.
    #[unsafe(super = NSObject)]
    #[thread_kind = MainThreadOnly]
    #[name = "InitdPasswordsOpener"]
    struct Opener;

    unsafe impl NSObjectProtocol for Opener {}

    impl Opener {
        #[unsafe(method(openPasswordsApp:))]
        fn open(&self, _sender: Option<&AnyObject>) {
            let workspace = NSWorkspace::sharedWorkspace();
            if let Some(app) = workspace.URLForApplicationWithBundleIdentifier(passwords_app()) {
                workspace.openURL(&app);
            }
        }
    }
);

fn passwords_app() -> &'static NSString {
    ns_string!("com.apple.Passwords")
}

/// Call it once the app has its menu bar.
pub(crate) fn add_edit_menu() {
    let Some(mtm) = MainThreadMarker::new() else {
        return;
    };
    let app = NSApplication::sharedApplication(mtm);
    let Some(bar) = app.mainMenu() else { return };
    let menu = NSMenu::initWithTitle(NSMenu::alloc(mtm), ns_string!("Edit"));
    let add = |title: &str, action| unsafe {
        let title = NSString::from_str(title);
        menu.addItemWithTitle_action_keyEquivalent(&title, Some(action), ns_string!(""))
    };
    // Without a target they go to what has the keyboard, which can only be a
    // page: the rest of initd does not know them.
    add("Cut", sel!(cut:));
    add("Copy", sel!(copy:));
    add("Paste", sel!(paste:));
    add("Select All", sel!(selectAll:));
    let opener: Retained<Opener> = unsafe { msg_send![Opener::alloc(mtm), init] };
    // The way out when a login does not reach the page: copy it by hand.
    if NSWorkspace::sharedWorkspace()
        .URLForApplicationWithBundleIdentifier(passwords_app())
        .is_some()
    {
        menu.addItem(&NSMenuItem::separatorItem(mtm));
        let item = add("Open Passwords App", sel!(openPasswordsApp:));
        unsafe { item.setTarget(Some(&opener)) };
    }
    let item = NSMenuItem::new(mtm);
    item.setSubmenu(Some(&menu));
    bar.addItem(&item);
    // macOS adds its own items only to a menu bar that is new to the app.
    app.setMainMenu(None);
    app.setMainMenu(Some(&bar));
    EDIT.set(Some((menu, opener)));
}

/// A page gets ⌘C and the like only through a menu. A menu also takes them
/// from the rest of initd, even while its items can do nothing there. So it has
/// them only as long as a page has the keyboard.
pub(super) fn shortcuts(page: bool) {
    let Some(menu) = edit() else { return };
    for (item, key) in menu.itemArray().iter().zip(["x", "c", "v", "a"]) {
        let key = if page { key } else { "" };
        if item.keyEquivalent().to_string() != key {
            item.setKeyEquivalent(&NSString::from_str(key));
        }
    }
}

fn edit() -> Option<Retained<NSMenu>> {
    EDIT.with_borrow(|edit| edit.as_ref().map(|(menu, _)| menu.clone()))
}

/// Whether macOS has put a list of logins into the menu. Its title depends on
/// the language, so this looks at what the items are for.
pub(super) fn offers_logins() -> bool {
    edit().is_some_and(|menu| {
        menu.itemArray()
            .iter()
            .filter_map(|item| item.submenu())
            .any(|more| {
                more.itemArray().iter().any(|item| {
                    item.action()
                        .is_some_and(|a| a.name().to_string_lossy().contains("Passwords"))
                })
            })
    })
}

/// Opens the menu at a point of a view, once the frame that asked is over.
/// `ready` runs just before and may call it off. `closed` hears whether
/// something was chosen.
pub(super) fn open(
    view: Retained<NSView>,
    at: NSPoint,
    ready: impl Fn() -> bool + 'static,
    closed: impl Fn(bool) + 'static,
) {
    let block = RcBlock::new(move || {
        let chosen = ready()
            && edit().is_some_and(|m| {
                m.popUpMenuPositioningItem_atLocation_inView(None, at, Some(&view))
            });
        closed(chosen);
    });
    // SAFETY: the main thread makes the block and runs it.
    unsafe { NSRunLoop::mainRunLoop().performBlock(&block) };
}
