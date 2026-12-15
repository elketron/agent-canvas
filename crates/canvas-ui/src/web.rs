//! Browser host for the same editor and Lua workspace as the desktop shell.
use aether_components::{AppView, Theme};
use wasm_bindgen::prelude::*;

use crate::{CanvasAppView, ClientConfig, ServerUrl};

mod offline;

struct BrowserApp(CanvasAppView);

impl eframe::App for BrowserApp {
    fn ui(&mut self, ui: &mut egui::Ui, _: &mut eframe::Frame) {
        egui::CentralPanel::default()
            .frame(egui::Frame::new())
            .show(ui, |ui| self.0.ui(ui));
    }
}

#[wasm_bindgen]
pub async fn start(canvas: web_sys::HtmlCanvasElement) -> Result<(), JsValue> {
    let location = web_sys::window().ok_or("Missing window")?.location();
    let query = web_sys::UrlSearchParams::new_with_str(&location.search()?)?;
    let config = ClientConfig {
        server_url: ServerUrl::parse(&location.origin()?)?,
        auto_start: false,
        root_dir: Default::default(),
        initial_canvas: query.get("canvas"),
        initial_session: query.get("session"),
    };
    let view = CanvasAppView::start(config).map_err(|e| e.to_string())?;
    eframe::WebRunner::new()
        .start(
            canvas,
            eframe::WebOptions::default(),
            Box::new(move |cc| {
                Theme::noema().apply(&cc.egui_ctx);
                Ok(Box::new(BrowserApp(view)))
            }),
        )
        .await
}

// Rust and Lua's WASI libc must not maintain competing heaps in the same linear memory.
#[allow(unsafe_code)]
mod allocator {
    use std::alloc::{GlobalAlloc, Layout};
    use std::ffi::c_void;

    struct Wasi;
    unsafe extern "C" {
        fn posix_memalign(out: *mut *mut c_void, align: usize, size: usize) -> i32;
        fn free(ptr: *mut c_void);
    }

    // SAFETY: libc provides aligned, disjoint allocations and accepts them back via free.
    unsafe impl GlobalAlloc for Wasi {
        unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
            let mut out = std::ptr::null_mut();
            let align = layout.align().max(size_of::<usize>());
            // SAFETY: out is writable and align is a power of two at least pointer-sized.
            if unsafe { posix_memalign(&mut out, align, layout.size()) } == 0 {
                out.cast()
            } else {
                std::ptr::null_mut()
            }
        }
        unsafe fn dealloc(&self, ptr: *mut u8, _: Layout) {
            // SAFETY: GlobalAlloc's caller supplies a live allocation from alloc above.
            unsafe { free(ptr.cast()) }
        }
    }

    #[global_allocator]
    static HEAP: Wasi = Wasi;
}
