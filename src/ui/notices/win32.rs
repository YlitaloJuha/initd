//! The Windows notification centre. One thread talks to it, so a slow service
//! cannot hold up a frame. A call that fails costs a notification at most.
//!
//! Nobody has run this yet. It follows Microsoft's guide for unpackaged apps.
use super::{Notice, Reports, System};
use crate::store::Store;
use std::{
    cell::RefCell,
    ffi::c_void,
    sync::mpsc::{self, Receiver, Sender},
    time::Duration,
};
use windows::{
    Data::Xml::Dom::XmlDocument,
    UI::Notifications::{NotificationSetting, ToastNotification, ToastNotificationManager},
    Win32::{
        Foundation::{CLASS_E_NOAGGREGATION, E_POINTER, HWND},
        System::{
            Com::{
                CLSCTX_LOCAL_SERVER, COINIT_MULTITHREADED, CoInitializeEx, CoRegisterClassObject,
                CoRevokeClassObject, CoUninitialize, IClassFactory, IClassFactory_Impl,
                REGCLS_MULTIPLEUSE,
            },
            Registry::{HKEY_CURRENT_USER, REG_SZ, RegSetKeyValueW},
        },
        UI::{
            Notifications::{
                INotificationActivationCallback, INotificationActivationCallback_Impl,
                NOTIFICATION_USER_INPUT_DATA,
            },
            Shell::ShellExecuteW,
            WindowsAndMessaging::{
                GA_ROOTOWNER, GetAncestor, GetForegroundWindow, IsIconic, SW_SHOWNORMAL,
            },
        },
    },
    core::{BOOL, GUID, HSTRING, IUnknown, Interface, PCWSTR, Ref, Result, implement, w},
};

// Our group in the notification centre.
const GROUP: &str = "initd";

/// How Windows knows an app: its id, its name, and what it calls for a click.
struct Identity {
    id: String,
    name: &'static str,
    activator: GUID,
}

impl Identity {
    /// A development build has its own, or it would take over the clicks and
    /// the name of the installed one. The installer removes the installed one.
    fn new() -> Self {
        if cfg!(debug_assertions) {
            Self {
                id: "dev.initd.rust.dev".into(),
                name: "initd (development)",
                activator: GUID::from_u128(0x3f883190_c044_4268_a103_afcd60ee2165),
            }
        } else {
            Self {
                id: "dev.initd.rust".into(),
                name: "initd",
                activator: GUID::from_u128(0x43da7345_9a5c_4f20_b6bf_7a3d803f7233),
            }
        }
    }

    /// Tell Windows the name, the icon and what to call for a click. The start
    /// command is only used when initd is not running, as after a crash.
    fn register(&self) -> anyhow::Result<()> {
        let icon = Store::path()?.join("notification.png");
        if std::fs::read(&icon).ok().as_deref() != Some(crate::ICON) {
            std::fs::write(&icon, crate::ICON)?;
        }
        let activator = format!("{{{:?}}}", self.activator);
        let program = std::env::current_exe()?;
        let start = format!("\"{}\" {}", program.display(), crate::CLICKED);
        let app = format!("Software\\Classes\\AppUserModelId\\{}", self.id);
        let class = format!("Software\\Classes\\CLSID\\{activator}\\LocalServer32");
        set(&app, "DisplayName", self.name)?;
        set(&app, "IconUri", &icon.display().to_string())?;
        set(&app, "CustomActivator", &activator)?;
        set(&class, "", &start)?;
        Ok(())
    }
}

/// Write a text value for the current user, and its key if it is missing.
fn set(key: &str, name: &str, text: &str) -> Result<()> {
    let data: Vec<u16> = text.encode_utf16().chain([0]).collect();
    // SAFETY: the data is a text with its end, and the size counts its bytes.
    let status = unsafe {
        RegSetKeyValueW(
            HKEY_CURRENT_USER,
            &HSTRING::from(key),
            &HSTRING::from(name),
            REG_SZ.0,
            Some(data.as_ptr().cast()),
            size_of_val(data.as_slice()) as u32,
        )
    };
    status.ok()
}

// Windows calls this on a thread of its own when a notification is clicked.
#[implement(INotificationActivationCallback)]
struct Activator(Reports);

impl INotificationActivationCallback_Impl for Activator_Impl {
    fn Activate(
        &self,
        _app: &PCWSTR,
        key: &PCWSTR,
        _inputs: *const NOTIFICATION_USER_INPUT_DATA,
        _count: u32,
    ) -> Result<()> {
        if !key.is_null() {
            // SAFETY: Windows passes a text with its end.
            self.0.click(unsafe { key.to_string() }.unwrap_or_default());
        }
        Ok(())
    }
}

#[implement(IClassFactory)]
struct Factory(Reports);

impl IClassFactory_Impl for Factory_Impl {
    fn CreateInstance(
        &self,
        outer: Ref<IUnknown>,
        kind: *const GUID,
        object: *mut *mut c_void,
    ) -> Result<()> {
        if kind.is_null() || object.is_null() {
            return Err(E_POINTER.into());
        }
        // SAFETY: checked above. The caller owns the place for the result.
        unsafe { *object = std::ptr::null_mut() };
        if outer.is_some() {
            return Err(CLASS_E_NOAGGREGATION.into());
        }
        let activator: INotificationActivationCallback = Activator(self.0.clone()).into();
        // SAFETY: as above.
        unsafe { activator.query(kind, object).ok() }
    }

    fn LockServer(&self, _lock: BOOL) -> Result<()> {
        Ok(())
    }
}

// Ends COM on its thread after everything that uses it.
struct Apartment;

impl Apartment {
    fn enter() -> Result<Self> {
        // SAFETY: matched by the drop on the same thread.
        unsafe { CoInitializeEx(None, COINIT_MULTITHREADED).ok()? };
        Ok(Self)
    }
}

impl Drop for Apartment {
    fn drop(&mut self) {
        unsafe { CoUninitialize() }
    }
}

// What Windows calls for clicks, until this is dropped.
struct Listening(u32);

impl Listening {
    fn new(activator: GUID, reports: Reports) -> Result<Self> {
        let factory: IClassFactory = Factory(reports).into();
        // SAFETY: COM is on in this thread and keeps its own reference.
        let cookie = unsafe {
            CoRegisterClassObject(
                &activator,
                &factory,
                CLSCTX_LOCAL_SERVER,
                REGCLS_MULTIPLEUSE,
            )?
        };
        Ok(Self(cookie))
    }
}

impl Drop for Listening {
    fn drop(&mut self) {
        // SAFETY: the number comes from the registration above.
        let _ = unsafe { CoRevokeClassObject(self.0) };
    }
}

/// The text goes in as text, never as a part of the XML.
fn content(notice: &Notice) -> Result<XmlDocument> {
    let quiet = if notice.sound {
        ""
    } else {
        r#"<audio silent="true"/>"#
    };
    let toast = XmlDocument::new()?;
    toast.LoadXml(&HSTRING::from(format!(
        r#"<toast><visual><binding template="ToastGeneric"><text/><text/></binding></visual>{quiet}</toast>"#
    )))?;
    // This comes back with a click.
    toast
        .DocumentElement()?
        .SetAttribute(&"launch".into(), &HSTRING::from(&notice.key))?;
    for (place, text) in [("//text[1]", &notice.title), ("//text[2]", &notice.body)] {
        toast
            .SelectSingleNode(&place.into())?
            .SetInnerText(&HSTRING::from(text))?;
    }
    Ok(toast)
}

fn show(app: &HSTRING, notice: &Notice) -> Result<()> {
    let toast = ToastNotification::CreateToastNotification(&content(notice)?)?;
    // One with the same tag takes the place of the earlier one.
    toast.SetTag(&HSTRING::from(&notice.key))?;
    toast.SetGroup(&GROUP.into())?;
    toast.SetSuppressPopup(!notice.banner)?;
    ToastNotificationManager::CreateToastNotifierWithId(app)?.Show(&toast)
}

enum Order {
    Show(Notice),
    Clear(String),
    Check,
    Quit(Sender<()>),
}

fn work(orders: Receiver<Order>, reports: Reports) {
    let Ok(_apartment) = Apartment::enter() else {
        return;
    };
    let identity = Identity::new();
    let app = HSTRING::from(&identity.id);
    let _listening = Listening::new(identity.activator, reports.clone());
    let clear = || ToastNotificationManager::History()?.ClearWithId(&app);
    let _ = clear();
    let mut known = false;
    for order in orders {
        // Windows has to know the app before its first notification.
        if !known && matches!(order, Order::Show(_) | Order::Check) {
            known = identity.register().is_ok();
        }
        match order {
            Order::Show(notice) => {
                let _ = show(&app, &notice);
            }
            Order::Check => {
                // Without an answer it says nothing about it.
                let setting = ToastNotificationManager::CreateToastNotifierWithId(&app)
                    .and_then(|notifier| notifier.Setting());
                reports.off(setting.is_ok_and(|s| s != NotificationSetting::Enabled));
            }
            Order::Clear(key) => {
                let _ = ToastNotificationManager::History().and_then(|list| {
                    list.RemoveGroupedTagWithId(&HSTRING::from(key), &GROUP.into(), &app)
                });
            }
            Order::Quit(done) => {
                let _ = clear();
                let _ = done.send(());
            }
        }
    }
}

struct Toasts {
    orders: Sender<Order>,
    // What the thread needs, until it starts.
    idle: RefCell<Option<(Receiver<Order>, Reports)>>,
}

pub(super) fn system(reports: Reports) -> Option<Box<dyn System>> {
    let (orders, received) = mpsc::channel();
    Some(Box::new(Toasts {
        orders,
        idle: RefCell::new(Some((received, reports))),
    }))
}

impl System for Toasts {
    fn start(&self) {
        if let Some((orders, reports)) = self.idle.take() {
            // Without the thread every order goes nowhere.
            let _ = std::thread::Builder::new()
                .name("notifications".into())
                .spawn(move || work(orders, reports));
        }
    }

    // Windows does not ask for permission.
    fn ask(&self) {}

    fn show(&self, notice: Notice) {
        let _ = self.orders.send(Order::Show(notice));
    }

    fn clear(&self, key: String) {
        let _ = self.orders.send(Order::Clear(key));
    }

    fn check(&self) {
        let _ = self.orders.send(Order::Check);
    }

    fn settings(&self) {
        // SAFETY: only fixed texts, and no window to give it.
        unsafe {
            ShellExecuteW(
                None,
                w!("open"),
                w!("ms-settings:notifications"),
                None,
                None,
                SW_SHOWNORMAL,
            )
        };
    }

    fn quit(&self, wait: Duration) {
        let (tx, rx) = mpsc::channel();
        if self.orders.send(Order::Quit(tx)).is_ok() {
            let _ = rx.recv_timeout(wait);
        }
    }
}

/// Whether the user works in the window of initd or in one that belongs to it,
/// such as a page in the Browser or a dialog for files.
pub(super) fn in_front(window: isize) -> bool {
    let window = HWND(window as _);
    // SAFETY: these only look at windows and accept any handle.
    unsafe {
        !window.is_invalid()
            && !IsIconic(window).as_bool()
            && GetAncestor(GetForegroundWindow(), GA_ROOTOWNER) == window
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::System::{
        Com::CoCreateInstance,
        Registry::{RRF_RT_REG_SZ, RegDeleteTreeW, RegGetValueW},
    };

    fn random() -> GUID {
        GUID::from_u128(uuid::Uuid::new_v4().as_u128())
    }

    #[test]
    fn text_stays_text() -> Result<()> {
        let _apartment = Apartment::enter()?;
        let mut notice = Notice {
            key: "chat-\"1\"".into(),
            title: "<text>&amp;".into(),
            body: "</toast> 'a' & \"b\"".into(),
            banner: true,
            sound: true,
        };
        let toast = content(&notice)?;
        let read = |path: &str| -> Result<String> {
            let node = toast.SelectSingleNode(&path.into())?;
            Ok(node.InnerText()?.to_string())
        };
        assert_eq!(read("//text[1]")?, notice.title);
        assert_eq!(read("//text[2]")?, notice.body);
        let launch = toast.DocumentElement()?.GetAttribute(&"launch".into())?;
        assert_eq!(launch.to_string(), notice.key);
        assert!(!toast.GetXml()?.to_string().contains("silent"));
        notice.sound = false;
        assert!(content(&notice)?.GetXml()?.to_string().contains("silent"));
        Ok(())
    }

    #[test]
    fn a_registry_value_is_written_with_its_key() -> Result<()> {
        let app = format!("dev.initd.test.{}", uuid::Uuid::new_v4());
        let key = format!("Software\\Classes\\AppUserModelId\\{app}");
        set(&key, "DisplayName", "initd ä")?;
        let key = HSTRING::from(key);
        let mut text = [0_u16; 32];
        let mut size = size_of_val(&text) as u32;
        // SAFETY: the size is that of the buffer. The key is only of this test.
        unsafe {
            let read = RegGetValueW(
                HKEY_CURRENT_USER,
                &key,
                &HSTRING::from("DisplayName"),
                RRF_RT_REG_SZ,
                None,
                Some(text.as_mut_ptr().cast()),
                Some(&mut size),
            );
            RegDeleteTreeW(HKEY_CURRENT_USER, &key).ok()?;
            read.ok()?;
        }
        let text = String::from_utf16_lossy(&text[..size as usize / 2 - 1]);
        assert_eq!(text, "initd ä");
        Ok(())
    }

    #[test]
    fn a_click_reaches_the_running_app() -> Result<()> {
        let _apartment = Apartment::enter()?;
        let notices = crate::ui::Notices::default();
        let activator = random();
        let _listening = Listening::new(activator, notices.reports.clone())?;
        // SAFETY: COM is on in this thread, and the texts outlive the call.
        unsafe {
            let click: INotificationActivationCallback =
                CoCreateInstance(&activator, None, CLSCTX_LOCAL_SERVER)?;
            click.Activate(
                &HSTRING::from("dev.initd.test"),
                &HSTRING::from("chat-1"),
                &[],
            )?;
        }
        assert_eq!(notices.clicked.try_iter().collect::<Vec<_>>(), ["chat-1"]);
        Ok(())
    }
}
