//! The custom window frame: no native title bar, a Slint `TitleBar` instead.
//!
//! The OS keeps doing the work. Dragging the title bar hands the mouse to the system move loop (Aero Snap
//! and drag-to-restore included), dragging a border grip hands it to the system resize loop, and the shadow
//! and the Windows 11 rounded corners come from the OS frame the window still owns. Only Windows gets this;
//! elsewhere the native frame stays and the title bar is not drawn.

use slint::{
    ComponentHandle,
    winit_030::{
        WinitWindowAccessor,
        winit::{
            dpi::LogicalPosition,
            error::ExternalError,
            window::{ResizeDirection, Window},
        },
    },
};

use crate::{MainWindow, ResizeEdge};

/// Asks the winit backend for a frameless window that keeps its shadow and rounded corners. Call before the
/// first window exists. Returns false when the platform keeps its native frame or the backend can't be picked.
#[cfg(windows)]
pub fn install_backend() -> bool {
    use slint::winit_030::winit::platform::windows::{
        CornerPreference, WindowAttributesExtWindows,
    };

    let selected = slint::BackendSelector::new()
        .backend_name("winit".into())
        .with_winit_window_attributes_hook(|attributes| {
            attributes
                .with_undecorated_shadow(true)
                .with_corner_preference(CornerPreference::Round)
        })
        .select();
    match selected {
        Ok(()) => true,
        Err(e) => {
            log::warn!("custom window frame unavailable, using the native one: {e}");
            false
        }
    }
}

#[cfg(not(windows))]
pub fn install_backend() -> bool {
    false
}

/// Connects the title bar and the border grips of `window` to the OS window.
pub fn connect(window: &MainWindow) {
    window.set_custom_frame(true);

    let weak = window.as_weak();
    window.on_title_drag(move || {
        if let Some(window) = weak.upgrade() {
            with_os_window(&window, |os| os.drag_window());
        }
    });

    let weak = window.as_weak();
    window.on_title_menu(move |x, y| {
        let Some(window) = weak.upgrade() else { return };
        let position = LogicalPosition::new(f64::from(x), f64::from(y));
        with_os_window(&window, |os| {
            os.show_window_menu(position);
            Ok(())
        });
    });

    let weak = window.as_weak();
    window.on_resize_edge_pressed(move |edge| {
        let Some(window) = weak.upgrade() else { return };
        with_os_window(&window, |os| os.drag_resize_window(direction(edge)));
    });

    let weak = window.as_weak();
    window.on_minimize(move || {
        if let Some(window) = weak.upgrade() {
            window.window().set_minimized(true);
        }
    });

    let weak = window.as_weak();
    window.on_toggle_maximize(move || {
        if let Some(window) = weak.upgrade() {
            let slint_window = window.window();
            slint_window.set_maximized(!slint_window.is_maximized());
        }
    });

    let weak = window.as_weak();
    window.on_close_window(move || {
        if let Some(window) = weak.upgrade() {
            let _ = window.hide();
        }
    });
}

fn with_os_window(window: &MainWindow, request: impl FnOnce(&Window) -> Result<(), ExternalError>) {
    if let Some(Err(e)) = window.window().with_winit_window(request) {
        log::debug!("window request refused: {e}");
    }
}

fn direction(edge: ResizeEdge) -> ResizeDirection {
    match edge {
        ResizeEdge::North => ResizeDirection::North,
        ResizeEdge::South => ResizeDirection::South,
        ResizeEdge::East => ResizeDirection::East,
        ResizeEdge::West => ResizeDirection::West,
        ResizeEdge::NorthEast => ResizeDirection::NorthEast,
        ResizeEdge::NorthWest => ResizeDirection::NorthWest,
        ResizeEdge::SouthEast => ResizeDirection::SouthEast,
        ResizeEdge::SouthWest => ResizeDirection::SouthWest,
    }
}
