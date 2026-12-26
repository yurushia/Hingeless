//! SDL owns the window and swapchain. The shared queue and any imported
//! compositor texture are used only on the presentation thread.
use sdl3::{
    render::{FRect, Texture, WindowCanvas},
    sys::{properties::*, render::*},
    video::Window,
};
use std::sync::Arc;
use zakuro_gpu::{PresentImage, SharedDevice};

/// Fit the guest picture once. Use the same calculation in window points
/// for pointer input and in drawable pixels for the presentation target.
pub fn viewport((w, h): (u32, u32), aspect: f32) -> FRect {
    let height = (h as f32).min(w as f32 / aspect);
    let width = height * aspect;
    FRect::new(
        (w as f32 - width) * 0.5,
        (h as f32 - height) * 0.5,
        width,
        height,
    )
}

pub fn pixel_size(dst: FRect) -> (u32, u32) {
    // A minimized window can momentarily report zero drawable pixels.
    ((dst.w.round() as u32).max(1), (dst.h.round() as u32).max(1))
}

#[test]
fn target_fits_the_drawable_even_for_fractional_letterboxing() {
    for (out, aspect, expected) in [
        ((1280, 800), 1.6, (1280, 800)),
        ((2560, 1600), 1.6, (2560, 1600)),
        ((2560, 1600), 16. / 9., (2560, 1440)),
        ((1920, 1080), 5. / 3., (1800, 1080)),
        ((1281, 900), 21. / 9., (1281, 549)),
        ((901, 600), 16. / 9., (901, 507)),
        ((0, 0), 1.6, (1, 1)),
    ] {
        let dst = viewport(out, aspect);
        assert_eq!(pixel_size(dst), expected);
        assert!((2. * dst.x + dst.w - out.0 as f32).abs() < 0.001);
        assert!((2. * dst.y + dst.h - out.1 as f32).abs() < 0.001);
    }
}

fn open(window: Window) -> crate::Result<(WindowCanvas, Arc<SharedDevice>)> {
    let device = Arc::new(SharedDevice::for_window(
        &window.vulkan_instance_extensions()?,
    )?);
    let (instance, physical, logical, family) = device.presentation_handles();
    // SAFETY: The window and the handles refer to the same Vulkan loader.
    // The desktop drops its canvas before releasing the shared device.
    unsafe {
        if !sdl3::sys::vulkan::SDL_Vulkan_GetPresentationSupport(
            instance as _,
            physical as _,
            family,
        ) {
            return Err("Vulkan graphics queue cannot present to this window".into());
        }
        let props = SDL_CreateProperties();
        if props.0 == 0 {
            return Err(sdl3::get_error().into());
        }
        let ok = SDL_SetStringProperty(
            props,
            SDL_PROP_RENDERER_CREATE_NAME_STRING,
            c"vulkan".as_ptr(),
        ) && SDL_SetPointerProperty(
            props,
            SDL_PROP_RENDERER_CREATE_WINDOW_POINTER,
            window.raw().cast(),
        ) && SDL_SetPointerProperty(
            props,
            SDL_PROP_RENDERER_CREATE_VULKAN_INSTANCE_POINTER,
            instance as _,
        ) && SDL_SetPointerProperty(
            props,
            SDL_PROP_RENDERER_CREATE_VULKAN_PHYSICAL_DEVICE_POINTER,
            physical as _,
        ) && SDL_SetPointerProperty(
            props,
            SDL_PROP_RENDERER_CREATE_VULKAN_DEVICE_POINTER,
            logical as _,
        ) && SDL_SetNumberProperty(
            props,
            SDL_PROP_RENDERER_CREATE_VULKAN_GRAPHICS_QUEUE_FAMILY_INDEX_NUMBER,
            family.into(),
        ) && SDL_SetNumberProperty(
            props,
            SDL_PROP_RENDERER_CREATE_VULKAN_PRESENT_QUEUE_FAMILY_INDEX_NUMBER,
            family.into(),
        );
        let raw = if ok {
            SDL_CreateRendererWithProperties(props)
        } else {
            std::ptr::null_mut()
        };
        SDL_DestroyProperties(props);
        if raw.is_null() {
            return Err(sdl3::get_error().into());
        }
        let canvas = WindowCanvas::from_window_and_renderer(window, raw);
        let actual = SDL_GetPointerProperty(
            SDL_GetRendererProperties(raw),
            SDL_PROP_RENDERER_VULKAN_DEVICE_POINTER,
            std::ptr::null_mut(),
        );
        if actual as u64 != logical {
            return Err("SDL did not use the shared Vulkan device".into());
        }
        Ok((canvas, device))
    }
}

/// A queued copy can outlive display_top. Drain it on texture replacement
/// or a CPU upload, including early returns and renderer shutdown.
pub struct FrameTexture<'a> {
    pub texture: Texture<'a>,
    // Drop the SDL texture and its image view before releasing the image.
    storage: Option<zakuro_gpu::DisplayTexture>,
    pending: std::cell::Cell<bool>,
    device: Option<Arc<SharedDevice>>,
}

impl<'a> FrameTexture<'a> {
    fn new(texture: Texture<'a>, device: Option<Arc<SharedDevice>>) -> Self {
        Self {
            texture,
            device,
            storage: None,
            pending: std::cell::Cell::new(false),
        }
    }
    fn storage(
        creator: &'a sdl3::render::TextureCreator<sdl3::video::WindowContext>,
        device: Arc<SharedDevice>,
        (w, h): (u32, u32),
    ) -> Option<Self> {
        // SAFETY: the renderer and external image share this device. SDL
        // borrows the handle, creates its own view and performs the initial
        // layout transition on the first update. Keep older SDL versions on
        // their normal streaming texture path.
        unsafe {
            if sdl3::sys::version::SDL_GetVersion() < 3_004_000 {
                return None;
            }
            // Linear renderer output requires an sRGB view, which cannot
            // be used interchangeably with the RGBA8 storage image.
            let output = SDL_GetNumberProperty(
                SDL_GetRendererProperties(creator.raw()),
                SDL_PROP_RENDERER_OUTPUT_COLORSPACE_NUMBER,
                0,
            );
            if output != sdl3::sys::pixels::SDL_COLORSPACE_SRGB.0 as i64 {
                return None;
            }
            let storage = zakuro_gpu::DisplayTexture::new(device.clone(), [w, h]).ok()?;
            let props = SDL_CreateProperties();
            if props.0 == 0 {
                return None;
            }
            let settings = [
                (
                    SDL_PROP_TEXTURE_CREATE_FORMAT_NUMBER,
                    sdl3::sys::pixels::SDL_PIXELFORMAT_RGBA32.0 as i64,
                ),
                (
                    SDL_PROP_TEXTURE_CREATE_ACCESS_NUMBER,
                    SDL_TEXTUREACCESS_STREAMING.0 as i64,
                ),
                (SDL_PROP_TEXTURE_CREATE_WIDTH_NUMBER, i64::from(w)),
                (SDL_PROP_TEXTURE_CREATE_HEIGHT_NUMBER, i64::from(h)),
                (
                    SDL_PROP_TEXTURE_CREATE_VULKAN_TEXTURE_NUMBER,
                    storage.handle() as i64,
                ),
                (SDL_PROP_TEXTURE_CREATE_VULKAN_LAYOUT_NUMBER, 0),
            ];
            let set = settings
                .into_iter()
                .all(|(k, v)| SDL_SetNumberProperty(props, k, v));
            let raw = set.then(|| SDL_CreateTextureWithProperties(creator.raw(), props));
            SDL_DestroyProperties(props);
            let raw = raw.filter(|p| !p.is_null())?;
            let mut texture = creator.raw_create_texture(raw);
            let props = SDL_GetTextureProperties(raw);
            if SDL_GetNumberProperty(props, SDL_PROP_TEXTURE_VULKAN_TEXTURE_NUMBER, 0) as u64
                != storage.handle()
            {
                return None;
            }
            texture.set_scale_mode(sdl3::render::ScaleMode::Linear);
            log::debug!("Shared Vulkan storage texture {w}x{h}");
            let mut frame = Self::new(texture, Some(device));
            frame.storage = Some(storage);
            Some(frame)
        }
    }

    pub fn finish(&mut self) {
        if self.pending.get() {
            if let Some(device) = &self.device {
                // SAFETY: SDL rendering and submission both run on this thread.
                unsafe { device.finish_presentation() };
            }
            self.pending.set(false);
        }
    }
}
impl Drop for FrameTexture<'_> {
    fn drop(&mut self) {
        self.finish();
    }
}

pub fn canvas(
    driver: &str,
    share: bool,
    window: impl Fn(bool) -> crate::Result<Window>,
) -> crate::Result<(WindowCanvas, Option<Arc<SharedDevice>>)> {
    if share
        && matches!(driver, "windows" | "wayland" | "x11" | "android")
        && std::env::var_os("SDL_RENDER_DRIVER").is_none()
    {
        match window(true).and_then(open) {
            Ok((canvas, device)) => {
                println!("presentation=shared-vulkan");
                println!("gpu={}", device.description());
                return Ok((canvas, Some(device)));
            }
            // A handheld cannot run the CPU renderer at a playable speed.
            Err(e) if cfg!(target_os = "android") => {
                return Err(format!(
                    "This GPU driver cannot run the game ({e}). Vulkan 1.3 is required. Choose another GPU driver in the launcher."
                )
                .into())
            }
            Err(e) => log::warn!("Vulkan presentation unavailable: {e}"),
        }
    }
    println!("presentation=sdl-upload");
    Ok((sdl3::render::create_renderer(window(false)?, None)?, None))
}

pub fn surface<'a>(
    creator: &'a sdl3::render::TextureCreator<sdl3::video::WindowContext>,
    shared: Option<Arc<SharedDevice>>,
    (w, h): (u32, u32),
) -> crate::Result<FrameTexture<'a>> {
    let mut picture = creator.create_texture_streaming(sdl3::pixels::PixelFormat::RGBA32, w, h)?;
    picture.set_scale_mode(sdl3::render::ScaleMode::Linear);
    Ok(FrameTexture::new(picture, shared))
}

pub fn target<'a, 't>(
    canvas: &'a mut WindowCanvas,
    shared: &'a Option<Arc<SharedDevice>>,
    creator: &'t sdl3::render::TextureCreator<sdl3::video::WindowContext>,
    composed: &'a mut Option<FrameTexture<'t>>,
    size: (u32, u32),
) -> crate::Result<Option<PresentImage<'a>>> {
    let Some(device) = shared.as_ref() else {
        return Ok(None);
    };
    if composed.as_ref().is_none_or(|frame| {
        let q = frame.texture.query();
        (q.width, q.height) != size
    }) {
        // SDL records the initial layout transition in its command buffer.
        // An ordinary one-pixel upload followed by a flush establishes
        // shader-read layout on this queue, even before the first present.
        // The compositor writes every pixel before the texture is sampled.
        let mut fresh = match FrameTexture::storage(creator, device.clone(), size) {
            Some(frame) => frame,
            None => surface(creator, Some(device.clone()), size)?,
        };
        fresh
            .texture
            .update(sdl3::rect::Rect::new(0, 0, 1, 1), &[0; 4], 4)?;
        // SAFETY: the renderer is live and owned by the current thread.
        if !unsafe { SDL_FlushRenderer(canvas.raw()) } {
            return Err(sdl3::get_error().into());
        }
        *composed = Some(fresh);
    }
    let surface = composed.as_ref().unwrap();
    if !surface
        .device
        .as_deref()
        .is_some_and(|d| std::ptr::eq(d, device.as_ref()))
    {
        return Ok(None);
    }
    // SAFETY: this RGBA32 texture has been initialized on SDL's own
    // graphics queue. FrameTexture drains it before upload or destruction.
    unsafe {
        if let Some(storage) = &surface.storage {
            surface.pending.set(true);
            return Ok(Some(storage.queued()));
        }
        let props = SDL_GetTextureProperties(surface.texture.raw());
        let image = SDL_GetNumberProperty(props, SDL_PROP_TEXTURE_VULKAN_TEXTURE_NUMBER, 0) as u64;
        Ok((image != 0).then(|| {
            surface.pending.set(true);
            PresentImage::queued(device, image, [size.0, size.1])
        }))
    }
}

/// The retry window closes permanently on interaction or after startup.
/// A session owns its desktop and GPU so both drop before the next attempt.
/// The caller owns the save lock and startup backup across both attempts.
#[derive(Default)]
pub struct Startup {
    shared_boot: bool,
    frame: u64,
}

impl Startup {
    pub fn opened(&mut self, shared: bool) {
        self.shared_boot = shared;
    }
    pub fn frame(&mut self, frame: u64) {
        self.frame = frame;
        self.shared_boot &= frame <= 600;
    }
    pub fn interactive(&mut self) {
        self.shared_boot = false;
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Renderer {
    Shared,
    Upload,
    Software,
}

impl Renderer {
    pub fn canvas(
        self,
        driver: &str,
        share: bool,
        window: impl Fn(bool) -> crate::Result<Window>,
    ) -> crate::Result<(WindowCanvas, Option<Arc<SharedDevice>>)> {
        if self == Self::Software {
            println!("presentation=software");
            return Ok((
                sdl3::render::create_renderer(window(false)?, Some(c"software"))?,
                None,
            ));
        }
        canvas(driver, self == Self::Shared && share, window)
    }
}

/// For callers that support independent GPU rendering but no CPU fallback.
pub fn run<T>(mut session: impl FnMut(bool, &mut Startup) -> crate::Result<T>) -> crate::Result<T> {
    run_inner(false, |mode, startup| {
        session(mode == Renderer::Shared, startup)
    })
}

/// The caller must disable guest Vulkan as well as SDL Vulkan on Software.
pub fn run_with_software<T>(
    session: impl FnMut(Renderer, &mut Startup) -> crate::Result<T>,
) -> crate::Result<T> {
    run_inner(true, session)
}

fn run_inner<T>(
    software: bool,
    mut session: impl FnMut(Renderer, &mut Startup) -> crate::Result<T>,
) -> crate::Result<T> {
    let mut start = Startup::default();
    let err = match session(Renderer::Shared, &mut start) {
        Err(err) if start.shared_boot => err,
        result => return result,
    };
    // A stalled fence can time out well after the first upload. Never reuse
    // its device. The first session has dropped before we open another window.
    let message = err.to_string();
    let mode = if start.frame <= 120 && allocation_failed(&message) {
        Renderer::Upload
    } else if software
        && (message.contains("VK_ERROR_DEVICE_LOST")
            || message.contains("The logical device has been lost."))
    {
        Renderer::Software
    } else {
        return Err(err);
    };
    log::warn!(
        "Shared Vulkan startup failed on frame {} ({err}). Retrying with {mode:?}.",
        start.frame
    );
    session(mode, &mut Startup::default())
}

#[test]
fn lost_device_is_discarded_once_only_during_unattended_startup() {
    use Renderer::*;
    for (frame, shared, interactive, message, expected) in [
        (
            1,
            true,
            false,
            "SDL error: vkQueueSubmit(): VK_ERROR_DEVICE_LOST",
            vec![Shared, Software],
        ),
        (
            600,
            true,
            false,
            "could not ask the GPU, The logical device has been lost. See ...",
            vec![Shared, Software],
        ),
        (601, true, false, "VK_ERROR_DEVICE_LOST", vec![Shared]),
        (2, true, true, "VK_ERROR_DEVICE_LOST", vec![Shared]),
        (2, false, false, "VK_ERROR_DEVICE_LOST", vec![Shared]),
        (2, true, false, "VK_ERROR_OUT_OF_HOST_MEMORY", vec![Shared]),
        (
            120,
            true,
            false,
            "SDL error: vkAllocateMemory(): VK_ERROR_OUT_OF_DEVICE_MEMORY",
            vec![Shared, Upload],
        ),
    ] {
        let mut attempts = vec![];
        let result: crate::Result<()> = run_with_software(|mode, start| {
            attempts.push(mode);
            start.opened(shared);
            if interactive {
                start.interactive();
            }
            start.frame(frame);
            Err(message.into())
        });
        assert_eq!(result.unwrap_err().to_string(), message);
        assert_eq!(attempts, expected);
    }
}

#[test]
fn retry_is_limited_to_one_noninteractive_shared_boot() {
    for (shared, frame, menu, expected) in [
        (true, 120, false, vec![true, false]),
        (true, 121, false, vec![true]),
        (true, 1, true, vec![true]),
        (false, 1, false, vec![true]),
    ] {
        let mut attempts = Vec::new();
        let result: crate::Result<()> = run(|direct, startup| {
            attempts.push(direct);
            startup.opened(shared && direct);
            startup.frame(frame);
            if menu {
                startup.interactive();
            }
            Err("SDL error: vkAllocateMemory(): VK_ERROR_OUT_OF_DEVICE_MEMORY".into())
        });
        assert!(result.is_err());
        assert_eq!(attempts, expected);
    }
}

// Upload bypasses the shared SDL allocation but still needs a healthy GPU.
fn allocation_failed(error: &str) -> bool {
    error.contains("vkAllocateMemory(): VK_ERROR_OUT_OF_DEVICE_MEMORY")
}

#[test]
fn only_retry_sdl_device_memory_failures() {
    assert!(allocation_failed(
        "SDL error: vkAllocateMemory(): VK_ERROR_OUT_OF_DEVICE_MEMORY"
    ));
    for other in [
        "vkAllocateMemory(): VK_ERROR_OUT_OF_HOST_MEMORY",
        "vkAllocateMemory(): VK_ERROR_DEVICE_LOST",
        "pipeline: VK_ERROR_OUT_OF_DEVICE_MEMORY",
        "vkAllocateMemory(): VK_ERROR_UNKNOWN",
    ] {
        assert!(!allocation_failed(other));
    }
}
