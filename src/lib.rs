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
mod process;
mod provider;
pub mod sleep;
mod store;
mod ui;
mod usage;
#[cfg(windows)]
mod windows_renderer;
mod workspace;

pub fn run() -> eframe::Result {
    // Setting up a window takes longer than reading the profile, so do both at once.
    let profile = std::thread::spawn(|| store::Store::open(store::Store::path()?));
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
            .with_icon(
                eframe::icon_data::from_png_bytes(include_bytes!(
                    "../assets/initd.iconset/icon_256x256.png"
                ))
                .expect("app icon"),
            ),
        ..Default::default()
    };
    eframe::run_native(
        "initd",
        options,
        Box::new(|cc| {
            ui::configure(&cc.egui_ctx);
            #[cfg(target_os = "macos")]
            ui::deliver_control_tab();
            let dir = store::Store::path()?;
            let (store, mut desk) = match profile.join().unwrap() {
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
            let args = std::env::args_os()
                .skip(1)
                .map(std::path::PathBuf::from)
                .collect::<Vec<_>>();
            if !args.is_empty() {
                let folders = model::folders(&args)?;
                if !desk.session().folders.is_empty()
                    || desk.session().draft != model::Draft::default()
                    || desk.folders_locked(desk.active)
                {
                    desk.new_session(false);
                }
                desk.session_mut().folders = folders;
            }
            Ok(Box::new(ui::App::new(store, desk)))
        }),
    )
}
