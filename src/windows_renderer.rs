use eframe::Renderer;
use windows_sys::Win32::Graphics::Gdi::{
    DISPLAY_DEVICE_PRIMARY_DEVICE, DISPLAY_DEVICEW, EnumDisplayDevicesW,
};

// Parallels can expose only a CPU adapter to DX12 while its OpenGL driver
// forwards the same egui draw calls to Metal. Decide once, before opening a window.
pub fn select() -> Renderer {
    choose(std::env::var("INITD_RENDERER").ok().as_deref(), || {
        for index in 0.. {
            let mut device = DISPLAY_DEVICEW {
                cb: std::mem::size_of::<DISPLAY_DEVICEW>() as u32,
                ..Default::default()
            };
            // SAFETY: null enumerates adapters. The output structure is writable
            // and its size is set for the lifetime of this synchronous call.
            if unsafe { EnumDisplayDevicesW(std::ptr::null(), index, &mut device, 0) } == 0 {
                break;
            }
            if device.StateFlags & DISPLAY_DEVICE_PRIMARY_DEVICE != 0 {
                return String::from_utf16_lossy(&device.DeviceString).starts_with("Parallels ");
            }
        }
        false
    })
}

fn choose(setting: Option<&str>, parallels: impl FnOnce() -> bool) -> Renderer {
    match setting {
        Some("dx12") => Renderer::Wgpu,
        Some("glow") => Renderer::Glow,
        _ if parallels() => Renderer::Glow,
        _ => Renderer::Wgpu,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_parallels_defaults_to_gl_and_explicit_overrides_skip_detection() {
        assert_eq!(choose(None, || true), Renderer::Glow);
        assert_eq!(choose(None, || false), Renderer::Wgpu);
        assert_eq!(choose(Some("unknown"), || false), Renderer::Wgpu);
        assert_eq!(choose(Some("dx12"), || unreachable!()), Renderer::Wgpu);
        assert_eq!(choose(Some("glow"), || unreachable!()), Renderer::Glow);
    }
}
