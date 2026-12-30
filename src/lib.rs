#[cfg(any(windows, target_os = "macos"))]
mod app_tools;
#[cfg(any(windows, target_os = "macos"))]
mod blocklist;
#[cfg(any(windows, target_os = "macos"))]
pub mod browser_tools;
mod coordination;
mod engine;
mod intelligence;
mod locations;
mod markitdown;
mod media;
mod model;
mod news;
mod plugins;
mod process;
mod provider;
mod review;
mod secrets;
#[cfg(any(windows, target_os = "macos"))]
mod shared;
pub mod sleep;
mod store;
#[cfg(test)]
mod test_support;
mod text;
mod ui;
mod usage;
#[cfg(windows)]
mod windows_renderer;
mod workspace;

const ICON: &[u8] = include_bytes!("../assets/initd.iconset/icon_256x256.png");

/// How Windows starts initd for a click on a notification that a crash left
/// behind. COM adds a word of its own.
pub const CLICKED: &str = "-ToastActivated";

/// The first use of OpenGL loads its driver, which would otherwise hold up the
/// window. The system keeps the driver, so the format itself is not needed.
#[cfg(target_os = "macos")]
fn load_graphics() {
    use std::ffi::c_void;
    #[link(name = "OpenGL", kind = "framework")]
    unsafe extern "C" {
        fn CGLChoosePixelFormat(wanted: *const i32, format: *mut *mut c_void, n: *mut i32) -> i32;
        fn CGLReleasePixelFormat(format: *mut c_void);
    }
    const ACCELERATED: i32 = 73;
    let (mut format, mut n) = (std::ptr::null_mut(), 0);
    // SAFETY: the list ends with zero and both results are writable. CGL takes
    // calls on any thread, and a failure here is met again by the window.
    let result = unsafe { CGLChoosePixelFormat([ACCELERATED, 0].as_ptr(), &mut format, &mut n) };
    if result == 0 && !format.is_null() {
        // SAFETY: a successful choice gives us one owned reference.
        unsafe { CGLReleasePixelFormat(format) };
    }
}

/// For `tests/webview.rs`. Not in release builds.
#[cfg(all(target_os = "macos", debug_assertions))]
#[doc(hidden)]
pub fn check_webview() -> anyhow::Result<()> {
    ui::check_webview()
}

pub fn run() -> eframe::Result {
    #[cfg(target_os = "macos")]
    std::thread::spawn(load_graphics);
    // Setting up a window takes longer than reading the profile, so do both at
    // once. The file list takes longer still, so it starts before the window is there.
    let profile = std::thread::spawn(|| {
        let (store, desk) = store::Store::open(store::Store::path()?)?;
        let args = std::env::args_os()
            .skip(1)
            .filter(|arg| !cfg!(windows) || (arg != CLICKED && arg != "-Embedding"))
            .map(std::path::PathBuf::from)
            .collect::<Vec<_>>();
        let chosen = (!args.is_empty()).then(|| model::folders(&args));
        let folders = match &chosen {
            Some(chosen) => chosen.as_deref().unwrap_or_default(),
            None => &desk.session().folders,
        };
        let files = workspace::scan_ahead(folders.to_vec());
        Ok::<_, anyhow::Error>((store, desk, chosen, files))
    });
    let notices = ui::Notices::listen();
    let options = eframe::NativeOptions {
        #[cfg(windows)]
        renderer: windows_renderer::select(),
        #[cfg(windows)]
        wgpu_options: eframe::egui_wgpu::WgpuConfiguration {
            desired_maximum_frame_latency: Some(1),
            ..Default::default()
        },
        viewport: eframe::egui::ViewportBuilder::default()
            .with_title("initd")
            .with_title_shown(false)
            .with_titlebar_shown(false)
            .with_fullsize_content_view(true)
            .with_inner_size([1240.0, 800.0])
            .with_min_inner_size([790.0, 570.0])
            .with_icon(eframe::icon_data::from_png_bytes(ICON).expect("app icon")),
        ..Default::default()
    };
    eframe::run_native(
        "initd",
        options,
        Box::new(move |cc| {
            ui::configure(&cc.egui_ctx);
            #[cfg(target_os = "macos")]
            ui::deliver_control_tab();
            #[cfg(target_os = "macos")]
            ui::add_edit_menu();
            let dir = store::Store::path()?;
            let (store, mut desk, chosen, files) = match profile.join().unwrap() {
                Ok(opened) => opened,
                Err(error) => {
                    if dir.join("sessions.previous.json").is_file()
                        && !error.to_string().contains("already open")
                        && rfd::MessageDialog::new()
                            .set_title("Recover previous sessions")
                            .set_description(format!("{error:#}\n\nExport the previous checkpoint as unencrypted JSON in the profile folder? This does not repair or overwrite your files. No tasks will run."))
                            .set_buttons(rfd::MessageButtons::YesNo)
                            .show() == rfd::MessageDialogResult::Yes {
                        let output = store::Store::export_previous(dir)?;
                        return Err(format!("Previous session text exported to {}. Back up the entire profile before restoring.",output.display()).into());
                    }
                    return Err(error.into());
                }
            };
            #[cfg(any(windows, target_os = "macos"))]
            shared::open(&store.dir);
            if let Some(folders) = chosen {
                let folders = folders?;
                if !desk.session().folders.is_empty()
                    || desk.session().draft != model::Draft::default()
                    || desk.folders_locked(desk.active)
                {
                    desk.new_session(false);
                }
                desk.session_mut().folders = folders;
            }
            let mut app = ui::App::new(store, desk);
            app.files = Some(files);
            notices.start(&cc.egui_ctx);
            app.notices = notices;
            Ok(Box::new(app))
        }),
    )
}
