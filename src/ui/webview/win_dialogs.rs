//! What a page or WebView2 asks the user. initd shows it in its own bar, as on
//! macOS. Nobody has run this on Windows yet.
//!
//! The file chooser is WebView2's own and stays as it is.
use super::*;
use crate::ui::webview::{Ask, Dialog, Said};
use std::sync::atomic::{AtomicU64, Ordering};
use webview2_com::{
    BasicAuthenticationRequestedEventHandler, PermissionRequestedEventHandler,
    ScriptDialogOpeningEventHandler,
};
use windows::core::Result;

enum Way {
    Script(ICoreWebView2ScriptDialogOpeningEventArgs),
    Permission(ICoreWebView2PermissionRequestedEventArgs),
    SignIn(ICoreWebView2BasicAuthenticationRequestedEventArgs),
}

/// An answer that is still to come. The page waits for it, so it says no by
/// itself when it is dropped.
struct Open {
    id: u64,
    way: Way,
    said: Said,
    deferral: ICoreWebView2Deferral,
}
impl Drop for Open {
    fn drop(&mut self) {
        let said = std::mem::replace(&mut self.said, Said::No);
        let _ = self.way.say(said);
        // SAFETY: made on this thread, and completed only here.
        let _ = unsafe { self.deferral.Complete() };
    }
}

impl Way {
    fn say(&self, said: Said) -> Result<()> {
        let yes = !matches!(said, Said::No);
        // SAFETY: the arguments stay valid until the deferral is complete.
        unsafe {
            match (self, said) {
                (Self::Script(_), Said::No) => Ok(()),
                (Self::Script(args), said) => {
                    if let Said::Text(text) = said {
                        args.SetResultText(&HSTRING::from(text))?;
                    }
                    args.Accept()
                }
                (Self::Permission(args), _) => args.SetState(if yes {
                    COREWEBVIEW2_PERMISSION_STATE_ALLOW
                } else {
                    COREWEBVIEW2_PERMISSION_STATE_DENY
                }),
                (Self::SignIn(args), Said::SignIn { name, password }) => {
                    let response = args.Response()?;
                    response.SetUserName(&HSTRING::from(name))?;
                    response.SetPassword(&HSTRING::from(password))
                }
                (Self::SignIn(args), _) => args.SetCancel(true),
            }
        }
    }
}

#[derive(Default)]
pub(super) struct Dialogs {
    open: RefCell<VecDeque<Open>>,
    count: Cell<usize>,
    quiet: Cell<bool>,
}

fn text(read: impl FnOnce(*mut PWSTR) -> Result<()>) -> Result<String> {
    let mut value = PWSTR::null();
    read(&mut value)?;
    Ok(take_pwstr(value))
}

fn origin(address: &str) -> String {
    url::Url::parse(address)
        .map(|url| url.origin().ascii_serialization())
        .unwrap_or_default()
}

impl State {
    fn asks(&self, ask: Ask, text: &str, from: &str, way: Way, deferral: ICoreWebView2Deferral) {
        static LAST: AtomicU64 = AtomicU64::new(0);
        const MOST: usize = 8;
        let id = LAST.fetch_add(1, Ordering::Relaxed) + 1;
        let open = Open {
            id,
            way,
            said: Said::No,
            deferral,
        };
        let dialogs = &self.dialogs;
        let message = ask.is_message();
        if message && dialogs.quiet.get() || dialogs.open.borrow().len() >= MOST {
            return;
        }
        if message {
            dialogs.count.set(dialogs.count.get() + 1);
        }
        dialogs.open.borrow_mut().push_back(open);
        self.send(Event::Dialog(Dialog {
            id,
            ask,
            text: text.chars().take(2000).collect(),
            from: origin(from),
            again: message && dialogs.count.get() > 1,
        }));
    }

    fn answer(&self, id: u64, said: Said) {
        let mut dialogs = self.dialogs.open.borrow_mut();
        let Some(n) = dialogs.iter().position(|open| open.id == id) else {
            return;
        };
        let open = dialogs.remove(n);
        drop(dialogs);
        if let Some(mut open) = open {
            open.said = said;
        }
        self.send(Event::Answered(id));
    }

    pub(super) fn settle(&self) {
        loop {
            let id = self.dialogs.open.borrow().front().map(|open| open.id);
            let Some(id) = id else { return };
            self.answer(id, Said::No);
        }
    }

    pub(super) fn new_page(&self) {
        self.settle();
        self.dialogs.count.set(0);
        self.dialogs.quiet.set(false);
    }

    /// Whether this is about the page itself, and not a picture from another
    /// host that asks in its own name.
    fn own(&self, address: &str) -> bool {
        let wanted = origin(address);
        web_url(address)
            && [&self.next, &self.page]
                .iter()
                .any(|at| origin(&at.borrow()) == wanted)
    }

    pub(super) fn listen_for_dialogs(self: &Rc<Self>, view: &ICoreWebView2) -> Result<()> {
        let mut token = 0;
        // SAFETY: WebView2 calls these on the thread that made the view.
        unsafe {
            view.Settings()?.SetAreDefaultScriptDialogsEnabled(false)?;
            let weak = Rc::downgrade(self);
            view.add_ScriptDialogOpening(
                &ScriptDialogOpeningEventHandler::create(Box::new(move |_, args| {
                    let (Some(state), Some(args)) = (weak.upgrade(), args) else {
                        return Ok(());
                    };
                    let mut kind = COREWEBVIEW2_SCRIPT_DIALOG_KIND::default();
                    args.Kind(&mut kind)?;
                    let default = text(|p| args.DefaultText(p))?;
                    let ask = match kind {
                        COREWEBVIEW2_SCRIPT_DIALOG_KIND_CONFIRM => Ask::Confirm,
                        COREWEBVIEW2_SCRIPT_DIALOG_KIND_PROMPT => Ask::Prompt {
                            default: default.chars().take(2000).collect(),
                        },
                        COREWEBVIEW2_SCRIPT_DIALOG_KIND_BEFOREUNLOAD => {
                            Ask::Leave { closes: false }
                        }
                        _ => Ask::Alert,
                    };
                    // The browser's own words are not those of the page.
                    let said = match ask {
                        Ask::Leave { .. } => String::new(),
                        _ => text(|p| args.Message(p))?,
                    };
                    let from = text(|p| args.Uri(p))?;
                    let deferral = args.GetDeferral()?;
                    state.asks(ask, &said, &from, Way::Script(args), deferral);
                    Ok(())
                })),
                &mut token,
            )?;
            let weak = Rc::downgrade(self);
            view.add_PermissionRequested(
                &PermissionRequestedEventHandler::create(Box::new(move |_, args| {
                    let (Some(state), Some(args)) = (weak.upgrade(), args) else {
                        return Ok(());
                    };
                    let mut kind = COREWEBVIEW2_PERMISSION_KIND::default();
                    args.PermissionKind(&mut kind)?;
                    let what = match kind {
                        COREWEBVIEW2_PERMISSION_KIND_CAMERA => "use your camera",
                        COREWEBVIEW2_PERMISSION_KIND_MICROPHONE => "use your microphone",
                        COREWEBVIEW2_PERMISSION_KIND_GEOLOCATION => "know your location",
                        COREWEBVIEW2_PERMISSION_KIND_NOTIFICATIONS => "send you notifications",
                        COREWEBVIEW2_PERMISSION_KIND_CLIPBOARD_READ => "read your clipboard",
                        // WebView2 decides or asks by itself.
                        _ => return Ok(()),
                    };
                    if let Ok(args) = args.cast::<ICoreWebView2PermissionRequestedEventArgs3>() {
                        args.SetSavesInProfile(false)?;
                    }
                    let from = text(|p| args.Uri(p))?;
                    let deferral = args.GetDeferral()?;
                    let way = Way::Permission(args);
                    state.asks(Ask::Permission(what), "", &from, way, deferral);
                    Ok(())
                })),
                &mut token,
            )?;
            let Ok(view) = view.cast::<ICoreWebView2_10>() else {
                return Ok(());
            };
            let weak = Rc::downgrade(self);
            let failed = RefCell::new(String::new());
            view.add_BasicAuthenticationRequested(
                &BasicAuthenticationRequestedEventHandler::create(Box::new(move |_, args| {
                    let (Some(state), Some(args)) = (weak.upgrade(), args) else {
                        return Ok(());
                    };
                    let from = text(|p| args.Uri(p))?;
                    if !state.own(&from) {
                        return args.SetCancel(true);
                    }
                    let secure = from.starts_with("https:") || crate::blocklist::local(&from);
                    let ask = Ask::SignIn {
                        secure,
                        again: *failed.borrow() == from,
                    };
                    failed.replace(from.clone());
                    let deferral = args.GetDeferral()?;
                    state.asks(ask, "", &from, Way::SignIn(args), deferral);
                    Ok(())
                })),
                &mut token,
            )?;
        }
        Ok(())
    }
}

impl WebView {
    pub(in crate::ui) fn answer(&self, id: u64, said: Said) {
        self.state.answer(id, said);
    }

    /// The user wants no more messages from this page.
    pub(in crate::ui) fn no_more_dialogs(&self) {
        self.state.dialogs.quiet.set(true);
    }

    /// WebView2 opens its own window for files.
    pub(in crate::ui) fn choose_files(&self, _id: u64, _many: bool, _folders: bool) {}

    /// WebView2 asks a page only when it goes elsewhere, not when its tab closes.
    pub(in crate::ui) fn may_close(&self) -> bool {
        self.state.settle();
        true
    }

    /// WebView2 knows by itself whether the page was used.
    pub(in crate::ui) fn used(&self) {}
}
