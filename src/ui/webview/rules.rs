//! The list of ads and trackers in WebKit. It turns the list into a file of its
//! own once for each new list, and opens that file in a moment after that. All
//! tabs share the result, so this happens once while initd runs.
use crate::blocklist;
use block2::RcBlock;
use eframe::egui;
use objc2::{Message, rc::Retained};
use objc2_foundation::{MainThreadMarker, NSArray, NSError, NSString, NSURL};
use objc2_web_kit::{WKContentRuleList, WKContentRuleListStore};
use std::{cell::RefCell, path::Path};

#[derive(Clone)]
pub(super) enum Rules {
    /// No page needed them yet.
    Unused,
    Loading,
    Ready(Retained<WKContentRuleList>),
    Failed,
}

thread_local! {
    // Only the main thread has web views.
    static RULES: RefCell<Rules> = const { RefCell::new(Rules::Unused) };
}

pub(super) fn get() -> Rules {
    RULES.with_borrow(Rules::clone)
}

#[cfg(debug_assertions)]
pub(super) fn set(rules: Rules) {
    RULES.set(rules);
}

/// Starts once, however often it is called.
pub(super) fn load(profile: &Path, ctx: &egui::Context, mtm: MainThreadMarker) {
    if !matches!(get(), Rules::Unused) {
        return;
    }
    let folder = profile.join("Rules");
    let store = std::fs::create_dir_all(&folder).ok().and_then(|()| {
        let url = NSURL::fileURLWithPath(&NSString::from_str(folder.to_str()?));
        unsafe { WKContentRuleListStore::storeWithURL(Some(&url), mtm) }
    });
    let Some(store) = store else {
        return RULES.set(Rules::Failed);
    };
    RULES.set(Rules::Loading);
    let name = NSString::from_str(blocklist::NAME);
    let ctx = ctx.clone();
    let done = move |store: &WKContentRuleListStore, list: Option<Retained<WKContentRuleList>>| {
        if list.is_some() {
            forget_older(store);
        }
        RULES.set(list.map_or(Rules::Failed, Rules::Ready));
        ctx.request_repaint();
    };
    let kept = store.clone();
    let found = RcBlock::new(move |list: *mut WKContentRuleList, _: *mut NSError| {
        // SAFETY: WebKit hands over a live list or nothing, on the main thread.
        if let Some(list) = unsafe { Retained::retain(list) } {
            return done(&kept, Some(list));
        }
        let (done, store) = (done.clone(), kept.clone());
        let made = RcBlock::new(move |list: *mut WKContentRuleList, _: *mut NSError| {
            // SAFETY: as above.
            done(&store, unsafe { Retained::retain(list) });
        });
        unsafe {
            kept.compileContentRuleListForIdentifier_encodedContentRuleList_completionHandler(
                Some(&NSString::from_str(blocklist::NAME)),
                Some(&NSString::from_str(&blocklist::rules())),
                Some(&made),
            );
        }
    });
    unsafe {
        store.lookUpContentRuleListForIdentifier_completionHandler(Some(&name), Some(&found));
    }
}

/// Each prepared list takes several megabytes.
fn forget_older(store: &WKContentRuleListStore) {
    let kept = store.retain();
    let names = RcBlock::new(move |names: *mut NSArray<NSString>| {
        // SAFETY: a live array for the length of this call.
        let Some(names) = (unsafe { names.as_ref() }) else {
            return;
        };
        for name in names.iter().filter(|n| n.to_string() != blocklist::NAME) {
            let ignore = RcBlock::new(|_: *mut NSError| {});
            unsafe {
                kept.removeContentRuleListForIdentifier_completionHandler(
                    Some(&name),
                    Some(&ignore),
                );
            }
        }
    });
    unsafe { store.getAvailableContentRuleListIdentifiers(Some(&names)) };
}
