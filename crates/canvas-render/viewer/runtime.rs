//! Offline canvas runtime. The DOM adapter supplies viewport and scene geometry in CSS pixels.
//! Rebuild from this directory:
//! rustc --edition 2024 --target wasm32-unknown-unknown --crate-type cdylib -C opt-level=z -C panic=abort -C strip=symbols runtime.rs -o runtime.wasm

use std::cell::RefCell;

#[derive(Default, Clone, Copy)]
struct View {
    scene: usize,
    x: f64,
    y: f64,
    scale: f64,
    step: usize,
}

#[derive(Default)]
struct Runtime {
    current: View,
    history: Vec<View>,
}

thread_local! {
    static CANVAS: RefCell<Runtime> = RefCell::default();
}

#[unsafe(no_mangle)]
pub extern "C" fn navigate(scene: usize) {
    CANVAS.with_borrow_mut(|runtime| {
        if runtime.current.scene != scene {
            runtime.history.push(runtime.current);
            runtime.current = View { scene, ..View::default() };
        }
    });
}

#[unsafe(no_mangle)]
pub extern "C" fn back() {
    CANVAS.with_borrow_mut(|runtime| {
        if let Some(view) = runtime.history.pop() {
            runtime.current = view;
        }
    });
}

#[unsafe(no_mangle)]
pub extern "C" fn frame(x: f64, y: f64, w: f64, h: f64, width: f64, height: f64) {
    CANVAS.with_borrow_mut(|runtime| {
        let v = &mut runtime.current;
        v.scale = (width / (w + 96.)).min(height / (h + 96.)).clamp(0.001, 3.);
        v.x = width * 0.5 - (x + w * 0.5) * v.scale;
        v.y = height * 0.5 - (y + h * 0.5) * v.scale;
    });
}

#[unsafe(no_mangle)]
pub extern "C" fn zoom(x: f64, y: f64, factor: f64) {
    CANVAS.with_borrow_mut(|runtime| {
        let v = &mut runtime.current;
        let scale = (v.scale * factor).clamp(0.001, 12.);
        v.x = x + (v.x - x) * scale / v.scale;
        v.y = y + (v.y - y) * scale / v.scale;
        v.scale = scale;
    });
}

#[unsafe(no_mangle)]
pub extern "C" fn pan(dx: f64, dy: f64) {
    CANVAS.with_borrow_mut(|runtime| {
        runtime.current.x += dx;
        runtime.current.y += dy;
    });
}

#[unsafe(no_mangle)]
pub extern "C" fn step(delta: isize, count: usize) -> usize {
    CANVAS.with_borrow_mut(|runtime| {
        let index = &mut runtime.current.step;
        *index = index.saturating_add_signed(delta).min(count.saturating_sub(1));
        *index
    })
}

macro_rules! getter {
    ($name:ident, $ty:ty) => {
        #[unsafe(no_mangle)]
        pub extern "C" fn $name() -> $ty {
            CANVAS.with_borrow(|runtime| runtime.current.$name)
        }
    };
}
getter!(scene, usize);
getter!(scale, f64);
getter!(x, f64);
getter!(y, f64);

#[unsafe(no_mangle)]
pub extern "C" fn can_back() -> bool {
    CANVAS.with_borrow(|runtime| !runtime.history.is_empty())
}
