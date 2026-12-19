#[cfg(any(windows, target_os = "macos"))]
pub mod browser_tools;
mod engine;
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
mod workflow;
mod workspace;

pub fn run() -> eframe::Result {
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
            let (store, mut desk) = store::Store::open(store::Store::path()?)?;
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
                desk.show_session(desk.active);
            }
            Ok(Box::new(ui::App::new(store, desk)))
        }),
    )
}
