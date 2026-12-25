//! Notification Center. It stops the whole app when the program is not in an
//! app bundle, so nothing here is called without one.
use super::{Notice, Reports, System};
use block2::{DynBlock, RcBlock};
use objc2::{
    AnyThread, DefinedClass, MainThreadMarker, define_class, msg_send,
    rc::Retained,
    runtime::{Bool, NSObject, NSObjectProtocol, ProtocolObject},
};
use objc2_app_kit::{NSApplication, NSView, NSWorkspace};
use objc2_foundation::{NSArray, NSBundle, NSError, NSSet, NSString, NSURL, ns_string};
use objc2_user_notifications::{
    UNAuthorizationOptions, UNAuthorizationStatus, UNMutableNotificationContent, UNNotification,
    UNNotificationCategory, UNNotificationCategoryOptions, UNNotificationInterruptionLevel,
    UNNotificationPresentationOptions, UNNotificationRequest, UNNotificationResponse,
    UNNotificationSettings, UNNotificationSound, UNUserNotificationCenter,
    UNUserNotificationCenterDelegate,
};
use std::{cell::Cell, ptr::NonNull, sync::mpsc, time::Duration};

define_class!(
    // NSObject has no special subclassing requirements. The system may call
    // from any thread, and Reports can be used from all of them.
    #[unsafe(super = NSObject)]
    #[thread_kind = AnyThread]
    #[ivars = Reports]
    #[name = "InitdNotificationDelegate"]
    struct Delegate;

    unsafe impl NSObjectProtocol for Delegate {}

    unsafe impl UNUserNotificationCenterDelegate for Delegate {
        // Without this the system shows nothing while initd is in front.
        #[unsafe(method(userNotificationCenter:willPresentNotification:withCompletionHandler:))]
        fn present(
            &self,
            _center: &UNUserNotificationCenter,
            notification: &UNNotification,
            show: &DynBlock<dyn Fn(UNNotificationPresentationOptions)>,
        ) {
            use UNNotificationPresentationOptions as Show;
            let level = notification.request().content().interruptionLevel();
            show.call((if level == UNNotificationInterruptionLevel::Passive {
                Show::List
            } else {
                Show::List | Show::Banner | Show::Sound
            },));
        }

        #[unsafe(method(userNotificationCenter:didReceiveNotificationResponse:withCompletionHandler:))]
        fn clicked(
            &self,
            _center: &UNUserNotificationCenter,
            response: &UNNotificationResponse,
            done: &DynBlock<dyn Fn()>,
        ) {
            let request = response.notification().request();
            self.ivars().click(request.identifier().to_string());
            done.call(());
        }
    }
);

struct Center {
    center: Retained<UNUserNotificationCenter>,
    // The center does not keep it.
    _delegate: Retained<Delegate>,
    reports: Reports,
    asked: Cell<bool>,
}

/// Listen for clicks. Apple wants this before the app has finished launching,
/// or the click that started it is lost.
pub(super) fn system(reports: Reports) -> Option<Box<dyn System>> {
    NSBundle::mainBundle().bundleIdentifier()?;
    let center = UNUserNotificationCenter::currentNotificationCenter();
    let delegate = Delegate::alloc().set_ivars(reports.clone());
    // SAFETY: init of NSObject, on an object made for it.
    let delegate: Retained<Delegate> = unsafe { msg_send![super(delegate), init] };
    center.setDelegate(Some(ProtocolObject::from_ref(&*delegate)));
    Some(Box::new(Center {
        center,
        _delegate: delegate,
        reports,
        asked: Cell::new(false),
    }))
}

/// Takes the answer of the user, or a refusal by macOS without a question.
fn answer(reports: Reports) -> RcBlock<dyn Fn(Bool, *mut NSError)> {
    RcBlock::new(move |granted: Bool, _: *mut NSError| reports.off(!granted.as_bool()))
}

/// Whether macOS keeps notifications away. Before the user has decided it does
/// not know, and a refusal it gave without asking still counts.
fn off(status: UNAuthorizationStatus) -> Option<bool> {
    (status != UNAuthorizationStatus::NotDetermined)
        .then_some(status == UNAuthorizationStatus::Denied)
}

impl System for Center {
    fn start(&self) {
        // What the banner says where previews are hidden.
        let kind =
            UNNotificationCategory::categoryWithIdentifier_actions_intentIdentifiers_hiddenPreviewsBodyPlaceholder_options(
                ns_string!("chat"),
                &NSArray::new(),
                &NSArray::new(),
                ns_string!("Click to open initd."),
                UNNotificationCategoryOptions::empty(),
            );
        self.center
            .setNotificationCategories(&NSSet::from_retained_slice(&[kind]));
        self.center.removeAllDeliveredNotifications();
    }

    fn ask(&self) {
        if self.asked.replace(true) {
            return;
        }
        // Only the first time ever shows a question.
        self.center
            .requestAuthorizationWithOptions_completionHandler(
                UNAuthorizationOptions::Alert | UNAuthorizationOptions::Sound,
                &answer(self.reports.clone()),
            );
    }

    fn show(&self, notice: Notice) {
        let content = UNMutableNotificationContent::new();
        content.setTitle(&NSString::from_str(&notice.title));
        content.setBody(&NSString::from_str(&notice.body));
        content.setCategoryIdentifier(ns_string!("chat"));
        if notice.sound {
            content.setSound(Some(&UNNotificationSound::defaultSound()));
        }
        if !notice.banner {
            content.setInterruptionLevel(UNNotificationInterruptionLevel::Passive);
        }
        // One with the same identifier takes the place of the earlier one.
        let request = UNNotificationRequest::requestWithIdentifier_content_trigger(
            &NSString::from_str(&notice.key),
            &content,
            None,
        );
        self.center
            .addNotificationRequest_withCompletionHandler(&request, None);
    }

    fn clear(&self, key: String) {
        let keys = NSArray::from_retained_slice(&[NSString::from_str(&key)]);
        self.center
            .removeDeliveredNotificationsWithIdentifiers(&keys);
    }

    fn check(&self) {
        let reports = self.reports.clone();
        let done = RcBlock::new(move |settings: NonNull<UNNotificationSettings>| {
            // SAFETY: the system passes its settings for the time of the call.
            let status = unsafe { settings.as_ref() }.authorizationStatus();
            if let Some(off) = off(status) {
                reports.off(off);
            }
        });
        self.center
            .getNotificationSettingsWithCompletionHandler(&done);
    }

    fn settings(&self) {
        let Some(id) = NSBundle::mainBundle().bundleIdentifier() else {
            return;
        };
        let page = format!("x-apple.systempreferences:com.apple.preference.notifications?id={id}");
        if let Some(page) = NSURL::URLWithString(&NSString::from_str(&page)) {
            NSWorkspace::sharedWorkspace().openURL(&page);
        }
    }

    fn quit(&self, wait: Duration) {
        self.center.removeAllDeliveredNotifications();
        // The center works in order, so an answer means that they are gone.
        let (tx, rx) = mpsc::channel();
        let done = RcBlock::new(move |_: NonNull<NSArray<UNNotification>>| {
            let _ = tx.send(());
        });
        self.center
            .getDeliveredNotificationsWithCompletionHandler(&done);
        let _ = rx.recv_timeout(wait);
    }
}

/// Whether initd is the active app and its window can be seen. An app stays
/// active after its only window is minimized.
pub(super) fn in_front(view: isize) -> bool {
    let Some(main) = MainThreadMarker::new() else {
        return false;
    };
    // SAFETY: the view belongs to the open window, which outlives this frame.
    let Some(view) = (unsafe { (view as *const NSView).as_ref() }) else {
        return false;
    };
    NSApplication::sharedApplication(main).isActive()
        && view.window().is_some_and(|w| !w.isMiniaturized())
}

/// The window cannot come to the front while the app is hidden.
pub(super) fn unhide() {
    if let Some(main) = MainThreadMarker::new() {
        NSApplication::sharedApplication(main).unhide(None);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::Ordering::Relaxed;

    #[test]
    fn a_refusal_is_known_until_macos_says_otherwise() {
        use UNAuthorizationStatus as Status;
        let reports = crate::ui::Notices::default().reports;
        let blocked = || reports.off.load(Relaxed);
        let answer = answer(reports.clone());
        answer.call((Bool::YES, std::ptr::null_mut()));
        assert!(!blocked());
        answer.call((Bool::NO, std::ptr::null_mut()));
        assert!(blocked());
        // macOS may refuse and still say that nobody was asked.
        assert_eq!(off(Status::NotDetermined), None);
        assert_eq!(off(Status::Denied), Some(true));
        assert_eq!(off(Status::Authorized), Some(false));
        assert_eq!(off(Status::Provisional), Some(false));
    }

    // This very program has no bundle. A call to the center would end it.
    #[test]
    fn a_program_without_a_bundle_is_left_alone() {
        assert!(NSBundle::mainBundle().bundleIdentifier().is_none());
        assert!(system(crate::ui::Notices::default().reports).is_none());
        assert!(!in_front(0));
    }

    // Copy the test program into a bundle of its own to run this. It never asks
    // for permission, so nothing shows on the screen.
    #[test]
    #[ignore]
    fn every_call_works_in_a_bundle_without_permission() {
        use objc2::{ClassType, sel};
        let start = std::time::Instant::now();
        let reports = crate::ui::Notices::default().reports;
        let system = system(reports.clone()).expect("a bundle");
        println!("listening after {:?}", start.elapsed());
        for method in [
            sel!(userNotificationCenter:willPresentNotification:withCompletionHandler:),
            sel!(userNotificationCenter:didReceiveNotificationResponse:withCompletionHandler:),
        ] {
            assert!(Delegate::class().instance_method(method).is_some());
        }
        system.start();
        for banner in [true, false] {
            system.show(Notice {
                key: "chat-test".into(),
                title: "Claude finished".into(),
                body: "Click to open the chat.".into(),
                banner,
                sound: banner,
            });
        }
        system.clear("chat-test".into());
        system.check();
        let start = std::time::Instant::now();
        system.quit(Duration::from_secs(5));
        println!("quit after {:?}", start.elapsed());
        assert!(start.elapsed() < Duration::from_secs(5));
        // Not asked yet is not the same as turned off.
        assert!(!reports.off.load(Relaxed));
    }
}
