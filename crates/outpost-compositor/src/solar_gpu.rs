//! Optional close-body shading inside the existing renderer child. Scene, camera,
//! texture preparation, compositing and overlays remain owned by cosmic.rs.
use super::*;
use smithay::backend::{
    allocator::gbm::GbmDevice,
    drm::{DrmNode, NodeType},
    egl::{self, EGLContext, EGLDevice, EGLDisplay},
    renderer::gles::ffi as gl,
};
use std::{
    ffi::{CStr, CString},
    ptr,
};

const VERTEX: &str = "#version 300 es\nvoid main(){ vec2 p=vec2(float((gl_VertexID<<1)&2),float(gl_VertexID&2)); gl_Position=vec4(p*2.0-1.0,0,1); }";
const FRAGMENT: &str = include_str!("solar_body.frag");

type Frame = (ImageSurface, usize, usize);
pub(super) fn shade(
    assets: &SolarAssets,
    body: &SolarBody,
    cam: Camera,
    w: usize,
    h: usize,
) -> Option<Frame> {
    with_gpu(|gpu| gpu.render(assets, body, cam, w, h))
}
pub(super) fn sky(
    assets: &SolarAssets,
    cam: Camera,
    w: usize,
    h: usize,
    bend: f64,
) -> Option<ImageSurface> {
    with_gpu(|gpu| gpu.sky(assets, cam, w, h, bend))
}
#[derive(Clone, Copy)]
pub(super) struct RingView {
    pub left: f64,
    pub top: f64,
    pub width: f64,
    pub height: f64,
    pub sw: usize,
    pub sh: usize,
    pub viewport: (f64, f64),
}
pub(super) fn rings(
    texture: &Texture,
    body: &SolarBody,
    cam: Camera,
    view: RingView,
) -> Option<Frame> {
    with_gpu(|gpu| gpu.rings(texture, body, cam, view))
}
fn with_gpu<T>(render: impl FnOnce(&mut Gpu) -> Result<T, String>) -> Option<T> {
    if cfg!(test) && std::env::var_os("OUTPOST_SOLAR_GPU_TEST").is_none() {
        return None;
    }
    thread_local! { static GPU: RefCell<Option<Result<Gpu, String>>> = const { RefCell::new(None) }; }
    GPU.with(|state| {
        let mut state = state.borrow_mut();
        if state.is_none() {
            *state = Some(Gpu::new());
            match state.as_ref().unwrap() {
                Ok(_) => eprintln!("outpost solar: GPU shading enabled"),
                Err(e) => eprintln!("outpost solar: CPU fallback: {e}"),
            }
        }
        let gpu = state.as_mut()?.as_mut().ok()?;
        match render(gpu) {
            Ok(frame) => Some(frame),
            Err(e) => {
                eprintln!("outpost solar: disabling GPU shading: {e}");
                *state = Some(Err(e));
                None
            }
        }
    })
}

struct Gpu {
    context: EGLContext,
    gl: gl::Gles2,
    program: u32,
    sky_program: u32,
    stars_program: u32,
    rings_program: u32,
    scale_program: u32,
    sky_map: u32,
    sky_framebuffer: u32,
    sky_output: u32,
    sky_dimensions: (usize, usize),
    stars_buffer: u32,
    stars_count: i32,
    framebuffer: u32,
    output: u32,
    dimensions: (usize, usize),
    maps: Vec<(usize, usize, u32)>,
    night: u32,
    night_first: usize,
    rings: u32,
}
fn select_gpu<T>(
    arg: Option<&str>,
    bound: impl FnOnce(u64) -> Result<T, String>,
    unbound: impl FnOnce() -> Result<T, String>,
) -> Result<T, String> {
    match arg {
        None => unbound(),
        Some("cpu") => Err("display has no render node".into()),
        Some(id) => bound(id.parse().map_err(|_| "invalid display render node")?),
    }
}

fn open_display_gpu(id: u64) -> Result<EGLDisplay, String> {
    // Reopen only the unprivileged render node. Enumerating EGL devices can
    // open every GPU on the machine even when we filter before context creation.
    let path = DrmNode::from_dev_id(id)
        .ok()
        .filter(|node| node.ty() == NodeType::Render)
        .and_then(|node| node.dev_path())
        .ok_or("display render node unavailable")?;
    let file = std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .open(path)
        .map_err(|e| e.to_string())?;
    if DrmNode::from_file(&file).ok().map(|node| node.dev_id()) != Some(id) {
        return Err("display render node changed".into());
    }
    let gbm = GbmDevice::new(std::sync::Arc::new(file)).map_err(|e| e.to_string())?;
    unsafe { EGLDisplay::new(gbm) }.map_err(|e| e.to_string())
}

#[test]
fn explicit_device_never_degrades_to_unbound_selection() {
    let unexpected = || -> Result<u64, String> { panic!("enumerated unrelated GPUs") };
    assert_eq!(select_gpu(None, Ok, || Ok(7)).unwrap(), 7);
    assert_eq!(select_gpu(Some("42"), Ok, unexpected).unwrap(), 42);
    let failed = select_gpu(Some("42"), |_| Err("unavailable".into()), unexpected);
    assert_eq!(failed.unwrap_err(), "unavailable");
    for arg in ["cpu", "bad"] {
        assert!(select_gpu(Some(arg), |_| panic!("opened a GPU"), unexpected).is_err());
    }
    assert!(open_display_gpu(0).is_err());
}

impl Gpu {
    fn new() -> Result<Self, String> {
        if !cfg!(target_endian = "little") {
            return Err("CPU pixel format required on big-endian hosts".into());
        }
        let mut args = std::env::args().skip(1);
        let target = if args.next().as_deref() == Some("--screensaver-renderer") {
            args.next()
        } else {
            None
        };
        select_gpu(
            target.as_deref(),
            |id| Self::from_display(open_display_gpu(id)?),
            Self::unbound,
        )
    }

    fn unbound() -> Result<Self, String> {
        // Standalone asset generation and offscreen tests have no seat.
        let devices = EGLDevice::enumerate().map_err(|e| e.to_string())?;
        let mut failure = String::from("no hardware EGL device");
        for device in devices.filter(|d| !d.is_software()) {
            match unsafe { EGLDisplay::new(device) }
                .map_err(|e| e.to_string())
                .and_then(Self::from_display)
            {
                Ok(gpu) => return Ok(gpu),
                Err(e) => failure = e,
            }
        }
        Err(failure)
    }

    fn from_display(display: EGLDisplay) -> Result<Self, String> {
        let context = EGLContext::new(&display).map_err(|e| e.to_string())?;
        unsafe { context.make_current() }.map_err(|e| e.to_string())?;
        let gl = gl::Gles2::load_with(|s| unsafe { egl::get_proc_address(s) });
        let name = unsafe { gl.GetString(gl::RENDERER) };
        if name.is_null() {
            return Err("GPU context unavailable".into());
        }
        let renderer = unsafe { CStr::from_ptr(name.cast()) }.to_string_lossy();
        let mut major = 0;
        unsafe {
            gl.GetIntegerv(gl::MAJOR_VERSION, &mut major);
        }
        if major < 3 {
            return Err("OpenGL ES 3 required".into());
        }
        if ["llvmpipe", "softpipe", "software", "swrast"]
            .iter()
            .any(|s| renderer.to_lowercase().contains(s))
        {
            return Err("software GL device".into());
        }
        let program = unsafe { compile(&gl, VERTEX, FRAGMENT) }?;
        let mut gpu = Self {
            context,
            gl,
            program,
            sky_program: 0,
            stars_program: 0,
            rings_program: 0,
            scale_program: 0,
            sky_map: 0,
            sky_framebuffer: 0,
            sky_output: 0,
            sky_dimensions: (0, 0),
            stars_buffer: 0,
            stars_count: 0,
            framebuffer: 0,
            output: 0,
            dimensions: (0, 0),
            maps: Vec::new(),
            night: 0,
            night_first: 0,
            rings: 0,
        };
        unsafe {
            gpu.gl.GenFramebuffers(1, &mut gpu.framebuffer);
            gpu.gl.GenTextures(1, &mut gpu.output);
        }
        eprintln!("outpost solar: {renderer}");
        Ok(gpu)
    }
    fn location(&self, name: &str) -> i32 {
        location(&self.gl, self.program, name)
    }
    fn scalar(&self, name: &str, value: f64) {
        unsafe {
            self.gl.Uniform1f(self.location(name), value as f32);
        }
    }
    fn vector(&self, name: &str, value: V) {
        unsafe {
            self.gl.Uniform3f(
                self.location(name),
                value.x as f32,
                value.y as f32,
                value.z as f32,
            );
        }
    }
    fn upload(&self, levels: &[Texture]) -> Result<u32, String> {
        let g = &self.gl;
        let mut texture = 0;
        let mut max = 0;
        unsafe {
            g.GetIntegerv(gl::MAX_TEXTURE_SIZE, &mut max);
        }
        if levels
            .iter()
            .any(|t| t.width > max as usize || t.height > max as usize)
        {
            return Err("photographic map exceeds GPU texture limit".into());
        }
        unsafe {
            g.GenTextures(1, &mut texture);
            g.BindTexture(gl::TEXTURE_2D, texture);
            g.TexParameteri(
                gl::TEXTURE_2D,
                gl::TEXTURE_MAX_LEVEL,
                levels.len() as i32 - 1,
            );
            g.TexParameteri(
                gl::TEXTURE_2D,
                gl::TEXTURE_MIN_FILTER,
                gl::NEAREST_MIPMAP_NEAREST as i32,
            );
            g.TexParameteri(gl::TEXTURE_2D, gl::TEXTURE_MAG_FILTER, gl::NEAREST as i32);
            for (level, t) in levels.iter().enumerate() {
                // Cairo/native little-endian BGRA bytes; shader swizzles on
                // sample/output. No large staging copy or hidden resampling.
                g.TexImage2D(
                    gl::TEXTURE_2D,
                    level as i32,
                    gl::RGBA8 as i32,
                    t.width as i32,
                    t.height as i32,
                    0,
                    gl::RGBA,
                    gl::UNSIGNED_BYTE,
                    t.pixels.as_ptr().cast(),
                );
            }
        }
        if let Err(e) = self.check() {
            unsafe {
                g.DeleteTextures(1, &texture);
            }
            return Err(e);
        }
        Ok(texture)
    }
    fn check(&self) -> Result<(), String> {
        let e = unsafe { self.gl.GetError() };
        if e == gl::NO_ERROR {
            Ok(())
        } else {
            Err(format!("GL error {e:#x}"))
        }
    }
    fn sky(
        &mut self,
        assets: &SolarAssets,
        cam: Camera,
        w: usize,
        h: usize,
        bend: f64,
    ) -> Result<ImageSurface, String> {
        if w == 0 || h == 0 || w.checked_mul(h).is_none_or(|n| n > 3840 * 2160) {
            return Err("invalid bounded viewport".into());
        }
        unsafe { self.context.make_current() }.map_err(|e| e.to_string())?;
        if self.sky_program == 0 {
            self.sky_program =
                unsafe { compile(&self.gl, VERTEX, include_str!("solar_sky.frag"))? };
            self.stars_program = unsafe {
                compile(
                    &self.gl,
                    include_str!("solar_stars.vert"),
                    include_str!("solar_stars.frag"),
                )?
            };
            self.sky_map = self.upload(std::slice::from_ref(&assets.sky))?;
            unsafe {
                if self.sky_framebuffer == 0 {
                    self.gl.GenFramebuffers(1, &mut self.sky_framebuffer);
                    self.gl.GenTextures(1, &mut self.sky_output);
                }
            }
            let vertices: Vec<f32> = assets
                .stars
                .iter()
                .flat_map(|(v, b, r)| [v.x as f32, v.y as f32, v.z as f32, *b as f32, *r as f32])
                .collect();
            unsafe {
                self.gl.GenBuffers(1, &mut self.stars_buffer);
                self.gl.BindBuffer(gl::ARRAY_BUFFER, self.stars_buffer);
                self.gl.BufferData(
                    gl::ARRAY_BUFFER,
                    (vertices.len() * 4) as isize,
                    vertices.as_ptr().cast(),
                    gl::STATIC_DRAW,
                );
            }
            self.stars_count = assets.stars.len() as i32;
        }
        let g = &self.gl;
        unsafe {
            g.BindFramebuffer(gl::FRAMEBUFFER, self.framebuffer);
            if self.dimensions != (w, h) {
                g.BindTexture(gl::TEXTURE_2D, self.output);
                g.TexImage2D(
                    gl::TEXTURE_2D,
                    0,
                    gl::RGBA8 as i32,
                    w as i32,
                    h as i32,
                    0,
                    gl::RGBA,
                    gl::UNSIGNED_BYTE,
                    ptr::null(),
                );
                g.FramebufferTexture2D(
                    gl::FRAMEBUFFER,
                    gl::COLOR_ATTACHMENT0,
                    gl::TEXTURE_2D,
                    self.output,
                    0,
                );
                self.dimensions = (w, h);
            }
            if g.CheckFramebufferStatus(gl::FRAMEBUFFER) != gl::FRAMEBUFFER_COMPLETE {
                return Err("incomplete GPU framebuffer".into());
            }
            g.Viewport(0, 0, w as i32, h as i32);
            g.Disable(gl::SCISSOR_TEST);
            g.Disable(gl::BLEND);
            for program in [self.sky_program, self.stars_program] {
                g.UseProgram(program);
                g.Uniform2f(location(g, program, "viewport"), w as f32, h as f32);
                for (name, v) in [
                    ("camera_right", cam.right),
                    ("camera_up", cam.up),
                    ("camera_forward", cam.forward),
                ] {
                    g.Uniform3f(
                        location(g, program, name),
                        v.x as f32,
                        v.y as f32,
                        v.z as f32,
                    );
                }
                for (name, v) in [
                    ("zoom", cam.zoom),
                    ("bend", bend),
                    ("exposure", SKY_EXPOSURE),
                ] {
                    g.Uniform1f(location(g, program, name), v as f32);
                }
            }
            g.UseProgram(self.sky_program);
            g.ActiveTexture(gl::TEXTURE0);
            g.BindTexture(gl::TEXTURE_2D, self.sky_map);
            g.Uniform1i(location(g, self.sky_program, "sky_map"), 0);
            let sw = 384;
            let sh = (384.0 * h as f64 / w as f64).round().max(1.0) as usize;
            g.BindFramebuffer(gl::FRAMEBUFFER, self.sky_framebuffer);
            if self.sky_dimensions != (sw, sh) {
                g.ActiveTexture(gl::TEXTURE1);
                g.BindTexture(gl::TEXTURE_2D, self.sky_output);
                g.TexImage2D(
                    gl::TEXTURE_2D,
                    0,
                    gl::RGBA8 as i32,
                    sw as i32,
                    sh as i32,
                    0,
                    gl::RGBA,
                    gl::UNSIGNED_BYTE,
                    ptr::null(),
                );
                g.FramebufferTexture2D(
                    gl::FRAMEBUFFER,
                    gl::COLOR_ATTACHMENT0,
                    gl::TEXTURE_2D,
                    self.sky_output,
                    0,
                );
                self.sky_dimensions = (sw, sh);
            }
            if g.CheckFramebufferStatus(gl::FRAMEBUFFER) != gl::FRAMEBUFFER_COMPLETE {
                return Err("incomplete sky framebuffer".into());
            }
            g.Viewport(0, 0, sw as i32, sh as i32);
            g.DrawArrays(gl::TRIANGLES, 0, 3);
            g.BindFramebuffer(gl::READ_FRAMEBUFFER, self.sky_framebuffer);
            g.BindFramebuffer(gl::DRAW_FRAMEBUFFER, self.framebuffer);
            g.BlitFramebuffer(
                0,
                0,
                sw as i32,
                sh as i32,
                0,
                0,
                w as i32,
                h as i32,
                gl::COLOR_BUFFER_BIT,
                gl::LINEAR,
            );
            g.BindFramebuffer(gl::FRAMEBUFFER, self.framebuffer);
            g.Viewport(0, 0, w as i32, h as i32);
            g.UseProgram(self.stars_program);
            g.Enable(gl::BLEND);
            g.BlendFunc(gl::ONE, gl::ONE_MINUS_SRC_ALPHA);
            g.BindBuffer(gl::ARRAY_BUFFER, self.stars_buffer);
            g.EnableVertexAttribArray(0);
            g.VertexAttribPointer(0, 3, gl::FLOAT, gl::FALSE, 20, ptr::null());
            g.EnableVertexAttribArray(1);
            g.VertexAttribPointer(1, 2, gl::FLOAT, gl::FALSE, 20, 12usize as *const _);
            g.DrawArrays(gl::POINTS, 0, self.stars_count);
            g.DisableVertexAttribArray(0);
            g.DisableVertexAttribArray(1);
            g.Disable(gl::BLEND);
        }
        let mut image =
            ImageSurface::create(Format::ARgb32, w as i32, h as i32).map_err(|e| e.to_string())?;
        {
            let mut pixels = image.data().map_err(|e| e.to_string())?;
            unsafe {
                g.ReadPixels(
                    0,
                    0,
                    w as i32,
                    h as i32,
                    gl::RGBA,
                    gl::UNSIGNED_BYTE,
                    pixels.as_mut_ptr().cast(),
                );
            }
        }
        self.check()?;
        image.mark_dirty();
        Ok(image)
    }
    fn rings(
        &mut self,
        texture: &Texture,
        body: &SolarBody,
        cam: Camera,
        view: RingView,
    ) -> Result<Frame, String> {
        unsafe { self.context.make_current() }.map_err(|e| e.to_string())?;
        if self.rings_program == 0 {
            self.rings_program =
                unsafe { compile(&self.gl, VERTEX, include_str!("solar_rings.frag"))? };
        }
        if self.rings == 0 {
            self.rings = self.upload(std::slice::from_ref(texture))?;
        }
        if self.scale_program == 0 {
            self.scale_program =
                unsafe { compile(&self.gl, VERTEX, include_str!("solar_scale.frag"))? };
        }
        let g = &self.gl;
        let program = self.rings_program;
        let RingView {
            left,
            top,
            width,
            height,
            sw,
            sh,
            viewport: (w, h),
        } = view;
        if sw == 0 || sh == 0 || sw > 641 || sh > 641 {
            return Err("invalid ring viewport".into());
        }
        unsafe {
            if self.sky_framebuffer == 0 {
                g.GenFramebuffers(1, &mut self.sky_framebuffer);
                g.GenTextures(1, &mut self.sky_output);
            }
            g.BindFramebuffer(gl::FRAMEBUFFER, self.sky_framebuffer);
            if self.sky_dimensions != (sw, sh) {
                g.ActiveTexture(gl::TEXTURE1);
                g.BindTexture(gl::TEXTURE_2D, self.sky_output);
                g.TexImage2D(
                    gl::TEXTURE_2D,
                    0,
                    gl::RGBA8 as i32,
                    sw as i32,
                    sh as i32,
                    0,
                    gl::RGBA,
                    gl::UNSIGNED_BYTE,
                    ptr::null(),
                );
                g.FramebufferTexture2D(
                    gl::FRAMEBUFFER,
                    gl::COLOR_ATTACHMENT0,
                    gl::TEXTURE_2D,
                    self.sky_output,
                    0,
                );
                self.sky_dimensions = (sw, sh);
            }
            if g.CheckFramebufferStatus(gl::FRAMEBUFFER) != gl::FRAMEBUFFER_COMPLETE {
                return Err("incomplete ring framebuffer".into());
            }
            g.Viewport(0, 0, sw as i32, sh as i32);
            g.Disable(gl::SCISSOR_TEST);
            g.Disable(gl::BLEND);
            g.UseProgram(program);
            g.ActiveTexture(gl::TEXTURE0);
            g.BindTexture(gl::TEXTURE_2D, self.rings);
            g.Uniform1i(location(g, program, "ring_map"), 0);
            g.Uniform2f(location(g, program, "viewport"), w as f32, h as f32);
            g.Uniform2f(location(g, program, "grid"), sw as f32, sh as f32);
            g.Uniform4f(
                location(g, program, "bounds"),
                left as f32,
                top as f32,
                width as f32,
                height as f32,
            );
            let axis = V::new(0.0, -body.tilt.sin(), body.tilt.cos());
            let sunlight = body.p.mul(-1.0).unit();
            for (name, v) in [
                ("eye", cam.eye.sub(body.p).mul(1.0 / body.radius)),
                ("axis", axis),
                ("sunlight", sunlight),
                ("camera_right", cam.right),
                ("camera_up", cam.up),
                ("camera_forward", cam.forward),
            ] {
                g.Uniform3f(
                    location(g, program, name),
                    v.x as f32,
                    v.y as f32,
                    v.z as f32,
                );
            }
            g.Uniform1f(location(g, program, "zoom"), cam.zoom as f32);
            g.Uniform1f(
                location(g, program, "lighting"),
                (0.42 + 0.58 * axis.dot(sunlight).abs().sqrt()) as f32,
            );
            g.DrawArrays(gl::TRIANGLES, 0, 3);
        }
        let x = left.floor() as usize;
        let y = top.floor() as usize;
        let cw = (left + width).ceil() as usize - x;
        let ch = (top + height).ceil() as usize - y;
        unsafe {
            g.BindFramebuffer(gl::FRAMEBUFFER, self.framebuffer);
            if self.dimensions.0 < cw || self.dimensions.1 < ch {
                g.BindTexture(gl::TEXTURE_2D, self.output);
                g.TexImage2D(
                    gl::TEXTURE_2D,
                    0,
                    gl::RGBA8 as i32,
                    cw as i32,
                    ch as i32,
                    0,
                    gl::RGBA,
                    gl::UNSIGNED_BYTE,
                    ptr::null(),
                );
                g.FramebufferTexture2D(
                    gl::FRAMEBUFFER,
                    gl::COLOR_ATTACHMENT0,
                    gl::TEXTURE_2D,
                    self.output,
                    0,
                );
                self.dimensions = (cw, ch);
            }
            if g.CheckFramebufferStatus(gl::FRAMEBUFFER) != gl::FRAMEBUFFER_COMPLETE {
                return Err("incomplete ring scale framebuffer".into());
            }
            let program = self.scale_program;
            g.UseProgram(program);
            g.Viewport(0, 0, cw as i32, ch as i32);
            g.ActiveTexture(gl::TEXTURE0);
            g.BindTexture(gl::TEXTURE_2D, self.sky_output);
            // This scratch target has one level; texelFetch still requires a
            // complete sampler even though interpolation is explicit below.
            g.TexParameteri(gl::TEXTURE_2D, gl::TEXTURE_MAX_LEVEL, 0);
            g.TexParameteri(gl::TEXTURE_2D, gl::TEXTURE_MIN_FILTER, gl::NEAREST as i32);
            g.Uniform1i(location(g, program, "source_image"), 0);
            g.Uniform2f(location(g, program, "offset"), x as f32, y as f32);
            g.Uniform4f(
                location(g, program, "bounds"),
                left as f32,
                top as f32,
                width as f32,
                height as f32,
            );
            g.DrawArrays(gl::TRIANGLES, 0, 3);
        }
        let mut image = ImageSurface::create(Format::ARgb32, cw as i32, ch as i32)
            .map_err(|e| e.to_string())?;
        {
            let mut data = image.data().map_err(|e| e.to_string())?;
            unsafe {
                g.ReadPixels(
                    0,
                    0,
                    cw as i32,
                    ch as i32,
                    gl::RGBA,
                    gl::UNSIGNED_BYTE,
                    data.as_mut_ptr().cast(),
                );
            }
        }
        self.check()?;
        image.mark_dirty();
        Ok((image, x, y))
    }
    fn render(
        &mut self,
        assets: &SolarAssets,
        body: &SolarBody,
        cam: Camera,
        w: usize,
        h: usize,
    ) -> Result<Frame, String> {
        if w == 0 || h == 0 || w.checked_mul(h).is_none_or(|n| n > 3840 * 2160) {
            return Err("invalid bounded viewport".into());
        }
        unsafe { self.context.make_current() }.map_err(|e| e.to_string())?;
        let texture = if body.map == SUN_MAP {
            &assets.sun
        } else {
            &assets.maps[body.map]
        };
        let eye = cam.eye.sub(body.p).mul(1.0 / body.radius);
        let apparent =
            (h as f64 * 1.9 * cam.zoom / (eye.dot(eye) - 1.0).max(1e-12).sqrt()).ceil() as usize;
        let shading = BodyShading::new(assets, body, apparent.max(1));
        // Upload only levels the reference shader can sample at this distance.
        // This preserves detail while avoiding a duplicate 16K Earth allocation
        // for a distant disc that samples the prefiltered 4K level or smaller.
        let first = if body.map == SUN_MAP {
            0
        } else {
            shading.lod.floor() as usize
        };
        let map = if let Some(i) = self
            .maps
            .iter()
            .position(|(key, level, _)| *key == body.map && *level == first)
        {
            let entry = self.maps.remove(i);
            let id = entry.2;
            self.maps.push(entry);
            id
        } else {
            // Keep at most two close-body maps, enough for shared Earth/Moon
            // passes; distant unresolved bodies stay on the lightweight path.
            if self.maps.len() == 2 {
                let (_, _, old) = self.maps.remove(0);
                unsafe {
                    self.gl.DeleteTextures(1, &old);
                }
            }
            let id = self.upload(&texture.levels[first..])?;
            self.maps.push((body.map, first, id));
            id
        };
        if body.map == 0 {
            let first = shading.night_lod.floor() as usize;
            if self.night == 0 || self.night_first != first {
                if self.night != 0 {
                    unsafe {
                        self.gl.DeleteTextures(1, &self.night);
                    }
                    self.night = 0;
                }
                self.night = self.upload(&assets.night.levels[first..])?;
                self.night_first = first;
            }
        }
        if body.map == 3 && self.rings == 0 {
            self.rings = self.upload(std::slice::from_ref(&assets.rings))?;
        }
        let center = V::new(-eye.dot(cam.right), -eye.dot(cam.up), -eye.dot(cam.forward));
        let (x0, x1, y0, y1) = sphere_pixel_bounds(center, w, h, cam.zoom);
        if x0 >= x1 || y0 >= y1 {
            return ImageSurface::create(Format::ARgb32, 1, 1)
                .map(|image| (image, 0, 0))
                .map_err(|e| e.to_string());
        }
        let g = &self.gl;
        unsafe {
            g.BindFramebuffer(gl::FRAMEBUFFER, self.framebuffer);
            if self.dimensions != (w, h) {
                g.BindTexture(gl::TEXTURE_2D, self.output);
                g.TexImage2D(
                    gl::TEXTURE_2D,
                    0,
                    gl::RGBA8 as i32,
                    w as i32,
                    h as i32,
                    0,
                    gl::RGBA,
                    gl::UNSIGNED_BYTE,
                    ptr::null(),
                );
                g.FramebufferTexture2D(
                    gl::FRAMEBUFFER,
                    gl::COLOR_ATTACHMENT0,
                    gl::TEXTURE_2D,
                    self.output,
                    0,
                );
                self.dimensions = (w, h);
            }
            if g.CheckFramebufferStatus(gl::FRAMEBUFFER) != gl::FRAMEBUFFER_COMPLETE {
                return Err("incomplete GPU framebuffer".into());
            }
            g.Viewport(0, 0, w as i32, h as i32);
            g.Enable(gl::SCISSOR_TEST);
            g.Scissor(x0 as i32, y0 as i32, (x1 - x0) as i32, (y1 - y0) as i32);
            g.Disable(gl::BLEND);
            g.UseProgram(self.program);
            for (unit, (name, id)) in [
                ("surface_map", map),
                ("night_map", if self.night == 0 { map } else { self.night }),
                ("ring_map", if self.rings == 0 { map } else { self.rings }),
            ]
            .iter()
            .enumerate()
            {
                g.ActiveTexture(gl::TEXTURE0 + unit as u32);
                g.BindTexture(gl::TEXTURE_2D, *id);
                g.Uniform1i(self.location(name), unit as i32);
            }
            g.Uniform2f(self.location("viewport"), w as f32, h as f32);
            g.Uniform1i(self.location("body_map"), body.map as i32);
            g.Uniform2f(self.location("tilt"), shading.st as f32, shading.ct as f32);
            g.Uniform2f(
                self.location("max_lod"),
                (texture.levels.len() - first - 1) as f32,
                (assets.night.levels.len() - self.night_first - 1) as f32,
            );
        }
        self.vector("eye", eye);
        self.vector("camera_right", cam.right);
        self.vector("camera_up", cam.up);
        self.vector("camera_forward", cam.forward);
        self.vector("sunlight", shading.sunlight);
        self.scalar("zoom", cam.zoom);
        self.scalar("spin", body.spin);
        self.scalar("base_lod", shading.lod - first as f64);
        self.scalar("night_lod", shading.night_lod - self.night_first as f64);
        self.scalar("pixel_footprint", shading.pixel_footprint);
        self.scalar(
            "edge_band",
            3.0 * eye.length() / (h as f64 * 0.95 * cam.zoom),
        );
        let cw = x1 - x0;
        let ch = y1 - y0;
        let mut image = ImageSurface::create(Format::ARgb32, cw as i32, ch as i32)
            .map_err(|e| e.to_string())?;
        unsafe {
            g.DrawArrays(gl::TRIANGLES, 0, 3);
            let mut pixels = image.data().map_err(|e| e.to_string())?;
            g.ReadPixels(
                x0 as i32,
                y0 as i32,
                cw as i32,
                ch as i32,
                gl::RGBA,
                gl::UNSIGNED_BYTE,
                pixels.as_mut_ptr().cast(),
            );
        }
        self.check()?;
        image.mark_dirty();
        Ok((image, x0, y0))
    }
}
impl Drop for Gpu {
    fn drop(&mut self) {
        if unsafe { self.context.make_current() }.is_ok() {
            unsafe {
                for (_, _, id) in &self.maps {
                    self.gl.DeleteTextures(1, id);
                }
                for id in [self.output, self.night, self.rings] {
                    self.gl.DeleteTextures(1, &id);
                }
                self.gl.DeleteFramebuffers(1, &self.framebuffer);
                self.gl.DeleteProgram(self.program);
                self.gl.DeleteProgram(self.sky_program);
                self.gl.DeleteProgram(self.stars_program);
                self.gl.DeleteProgram(self.rings_program);
                self.gl.DeleteProgram(self.scale_program);
                self.gl.DeleteTextures(1, &self.sky_map);
                self.gl.DeleteTextures(1, &self.sky_output);
                self.gl.DeleteFramebuffers(1, &self.sky_framebuffer);
                self.gl.DeleteBuffers(1, &self.stars_buffer);
            }
        }
    }
}
fn location(g: &gl::Gles2, program: u32, name: &str) -> i32 {
    let name = CString::new(name).unwrap();
    unsafe { g.GetUniformLocation(program, name.as_ptr()) }
}
unsafe fn compile(g: &gl::Gles2, vertex: &str, fragment: &str) -> Result<u32, String> {
    // All pointers below refer to live, bounded source/log buffers for the
    // duration of the driver call. Shader objects are released on every path.
    unsafe {
        let program = g.CreateProgram();
        for (kind, source) in [(gl::VERTEX_SHADER, vertex), (gl::FRAGMENT_SHADER, fragment)] {
            let shader = g.CreateShader(kind);
            let source = CString::new(source).unwrap();
            g.ShaderSource(shader, 1, &source.as_ptr(), ptr::null());
            g.CompileShader(shader);
            let mut ok = 0;
            g.GetShaderiv(shader, gl::COMPILE_STATUS, &mut ok);
            if ok == 0 {
                let mut log = vec![0u8; 4096];
                let mut len = 0;
                g.GetShaderInfoLog(shader, 4096, &mut len, log.as_mut_ptr().cast());
                g.DeleteShader(shader);
                g.DeleteProgram(program);
                return Err(String::from_utf8_lossy(&log[..len.max(0) as usize]).into_owned());
            }
            g.AttachShader(program, shader);
            g.DeleteShader(shader);
        }
        g.LinkProgram(program);
        let mut ok = 0;
        g.GetProgramiv(program, gl::LINK_STATUS, &mut ok);
        if ok == 0 {
            g.DeleteProgram(program);
            return Err("GPU shader link failed".into());
        }
        Ok(program)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    #[ignore = "requires hardware EGL; compares Saturn ring geometry and shadows"]
    fn rings_match_cpu_occlusion_and_shadows() {
        let assets = SolarAssets::load().unwrap();
        let mut gpu = Gpu::new().unwrap();
        let bodies = solar_bodies_at(1250.0, 2461396.5);
        let body = bodies.iter().find(|b| b.map == 3).unwrap();
        for side in [-1.0, 1.0] {
            let cam = Camera::new(
                body.p
                    .add(body.p.mul(-1.0).unit().mul(3.0 * body.radius))
                    .add(V::new(0.0, 0.0, side * body.radius)),
                body.p,
            );
            let view = saturn_ring_view(body, cam, 640.0, 400.0).unwrap();
            let (image, x, y) = gpu.rings(&assets.rings, body, cam, view).unwrap();
            let accelerated = ImageSurface::create(Format::ARgb32, 640, 400).unwrap();
            let c = Context::new(&accelerated).unwrap();
            c.set_source_surface(&image, x as f64, y as f64).unwrap();
            c.source().set_filter(cairo::Filter::Bilinear);
            c.paint().unwrap();
            drop(c);
            let cpu = ImageSurface::create(Format::ARgb32, 640, 400).unwrap();
            saturn_rings(
                &Context::new(&cpu).unwrap(),
                body,
                cam,
                640.0,
                400.0,
                &assets.rings,
            )
            .unwrap();
            let mut reference = Vec::new();
            cpu.with_data(|p| reference.extend_from_slice(p)).unwrap();
            accelerated
                .with_data(|p| {
                    let mean = p
                        .iter()
                        .zip(&reference)
                        .map(|(a, b)| a.abs_diff(*b) as u64)
                        .sum::<u64>() as f64
                        / p.len() as f64;
                    let bad = p
                        .as_chunks::<4>()
                        .0
                        .iter()
                        .zip(reference.as_chunks::<4>().0.iter())
                        .filter(|(a, b)| a.iter().zip(*b).any(|(a, b)| a.abs_diff(*b) > 20))
                        .count();
                    eprintln!(
                        "rings side {side}: mean channel error {mean:.3}, differing pixels {bad}"
                    );
                    assert!(mean < 1.0);
                    assert!(bad < 640 * 400 / 100);
                })
                .unwrap();
        }
    }
    #[test]
    #[ignore = "requires hardware EGL; compares the existing sky and stars"]
    fn starfield_matches_cpu_geometry_and_exposure() {
        let assets = SolarAssets::load().unwrap();
        let mut gpu = Gpu::new().unwrap();
        for (time, bend) in [(8.0, 0.0), (350.0, 0.08), (1100.0, 0.12)] {
            let cam = solar_camera_at(time, 2461396.5);
            let cpu = ImageSurface::create(Format::ARgb32, 640, 400).unwrap();
            sky_view_cpu(
                &Context::new(&cpu).unwrap(),
                640.0,
                400.0,
                cam,
                &assets,
                bend,
            )
            .unwrap();
            let image = gpu.sky(&assets, cam, 640, 400, bend).unwrap();
            let mut reference = Vec::new();
            cpu.with_data(|p| reference.extend_from_slice(p)).unwrap();
            image.with_data(|p| {
                let mean=p.iter().zip(&reference).map(|(a,b)|a.abs_diff(*b) as u64).sum::<u64>() as f64/p.len() as f64;
                let bad=p.as_chunks::<4>().0.iter().zip(reference.as_chunks::<4>().0.iter()).filter(|(a,b)|a.iter().zip(*b).any(|(a,b)|a.abs_diff(*b)>30)).count();
                eprintln!("sky {time} bend {bend}: mean channel error {mean:.3}, differing pixels {bad}");
                assert!(mean<1.0);assert!(bad<640*400/100);
            }).unwrap();
        }
    }
    #[test]
    #[ignore = "hardware timing probe; run offscreen with release optimizations"]
    fn profile_solar_stages() {
        let assets = SolarAssets::load().unwrap();
        let mut gpu = Gpu::new().unwrap();
        let w = 2880;
        let h = 1800;
        let time = 1250.0;
        let day = 2461396.5;
        let cam = solar_camera_at(time, day);
        let bodies = solar_bodies_at(time, day);
        let body = bodies
            .iter()
            .filter(|b| {
                uses_viewport_projection(b, cam)
                    && cam.sphere_visible(b.p, b.radius, w as f64, h as f64)
            })
            .min_by(|a, b| {
                a.p.sub(cam.eye)
                    .length()
                    .total_cmp(&b.p.sub(cam.eye).length())
            })
            .unwrap();
        eprintln!("profile primary map {}", body.map);
        let image = ImageSurface::create(Format::ARgb32, w, h).unwrap();
        let c = Context::new(&image).unwrap();
        for _ in 0..12 {
            let start = std::time::Instant::now();
            let cam = solar_camera_at(time, day);
            let speed = travel_speed_c(time, day);
            let camera = start.elapsed();
            let sky_image = gpu
                .sky(
                    &assets,
                    cam,
                    w as usize,
                    h as usize,
                    sky_bend_strength(speed),
                )
                .unwrap();
            c.set_source_surface(&sky_image, 0.0, 0.0).unwrap();
            c.paint().unwrap();
            let sky = start.elapsed();
            let (image, x, y) = gpu
                .render(&assets, body, cam, w as usize, h as usize)
                .unwrap();
            let shading = start.elapsed();
            c.set_source_surface(&image, x as f64, y as f64).unwrap();
            c.paint().unwrap();
            let compositing = start.elapsed();
            if let Some(saturn) = bodies.iter().find(|b| {
                b.map == 3 && cam.sphere_visible(b.p, b.radius * 2.33, w as f64, h as f64)
            }) && let Some(view) = saturn_ring_view(saturn, cam, w as f64, h as f64)
            {
                let begin = std::time::Instant::now();
                let (image, x, y) = gpu.rings(&assets.rings, saturn, cam, view).unwrap();
                let render = begin.elapsed();
                c.save().unwrap();
                c.set_source_surface(&image, x as f64, y as f64).unwrap();
                c.source().set_filter(cairo::Filter::Bilinear);
                c.paint().unwrap();
                c.restore().unwrap();
                eprintln!(
                    "rings render {render:?} composite {:?}",
                    begin.elapsed() - render
                );
            }
            draw_navigation(&c, w as f64, h as f64, time, cam, &bodies).unwrap();
            draw_travel_speed(&c, w as f64, h as f64, time, day).unwrap();
            eprintln!(
                "camera={camera:?} sky={:?} shading={:?} composite={:?} labels={:?}",
                sky - camera,
                shading - sky,
                compositing - shading,
                start.elapsed() - compositing
            );
        }
    }
    #[test]
    #[ignore = "requires a hardware EGL device; run in the isolated renderer test process"]
    fn photographic_gpu_shading_matches_cpu() {
        let assets = SolarAssets::load().unwrap();
        let mut gpu = Gpu::new().expect("hardware EGL renderer");
        let bodies = solar_bodies_at(350.0, 2461396.5);
        for map in [SUN_MAP, 0, 3, 5, 8] {
            let body = bodies.iter().find(|b| b.map == map).unwrap();
            for offset in [0.0, 0.35] {
                let cam = Camera::new(
                    body.p.add(V::new(body.radius * 3.0, body.radius, 0.0)),
                    body.p.add(V::new(0.0, body.radius * offset, 0.0)),
                );
                let cpu = ImageSurface::create(Format::ARgb32, 320, 240).unwrap();
                draw_close_body_cpu(
                    &Context::new(&cpu).unwrap(),
                    &assets,
                    body,
                    cam,
                    320.0,
                    240.0,
                )
                .unwrap();
                let (image, x, y) = gpu.render(&assets, body, cam, 320, 240).unwrap();
                let accelerated = ImageSurface::create(Format::ARgb32, 320, 240).unwrap();
                let c = Context::new(&accelerated).unwrap();
                c.set_source_surface(&image, x as f64, y as f64).unwrap();
                c.paint().unwrap();
                drop(c);
                let mut reference = Vec::new();
                cpu.with_data(|p| reference.extend_from_slice(p)).unwrap();
                accelerated.with_data(|pixels| {
                    let error: u64=pixels.iter().zip(&reference).map(|(a,b)|a.abs_diff(*b) as u64).sum();
                    let mean=error as f64/pixels.len() as f64;
                    let bad=pixels.as_chunks::<4>().0.iter().zip(reference.as_chunks::<4>().0.iter()).filter(|(a,b)|a.iter().zip(*b).any(|(a,b)|a.abs_diff(*b)>20)).count();
                    eprintln!("map {map} offset {offset}: mean channel error {mean:.3}, differing pixels {bad}");
                    assert!(mean<2.0,"map {map}: mean error {mean}");
                    assert!(bad<320*240/100,"map {map}: excessive spatial difference {bad}");
                }).unwrap();
            }
        }
    }
}
