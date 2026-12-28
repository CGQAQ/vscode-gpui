//! Draws a window larger or smaller than usual. GPUI takes the scale of a window
//! from its display and has no other. So on macOS and Linux the app stands
//! between GPUI and the system: here a window has fewer, larger pixels than the
//! system says, and each place on it goes through the same factor. Windows can
//! do it with a message, see `frame/scale.rs`.
//!
//! GPUI has defaults for many of the methods below. One that is missing here
//! would go there instead of to the system.
use anyhow::Result;
use futures_channel::oneshot;
use gpui::*;
use raw_window_handle::{
    DisplayHandle, HandleError, HasDisplayHandle, HasWindowHandle, WindowHandle,
};
use smallvec::SmallVec;
use std::{
    cell::{Cell, RefCell},
    collections::HashMap,
    ffi::OsString,
    path::{Path, PathBuf},
    rc::{Rc, Weak},
    sync::Arc,
};

// The standalone example of web pages has this file from another folder.
#[cfg(target_os = "macos")]
#[path = "zoomed/cocoa.rs"]
mod cocoa;

thread_local! {
    static WINDOWS: RefCell<HashMap<WindowId, Weak<State>>> = RefCell::default();
}

type Resized = Box<dyn FnMut(Size<Pixels>, f32)>;

struct State {
    zoom: Cell<f32>,
    /// What the system said last.
    size: Cell<(Size<Pixels>, f32)>,
    resized: RefCell<Option<Resized>>,
    #[cfg(target_os = "macos")]
    view: Option<*const std::ffi::c_void>,
}

impl State {
    fn tell(&self) {
        let Some(mut callback) = self.resized.take() else {
            return;
        };
        let (size, scale) = self.size.get();
        let zoom = self.zoom.get();
        callback(size.map(|side| side / zoom), scale * zoom);
        self.resized.borrow_mut().get_or_insert(callback);
    }

    fn inward(&self, at: Point<Pixels>) -> Point<Pixels> {
        at.map(|side| side / self.zoom.get())
    }

    fn outward(&self, at: Point<Pixels>) -> Point<Pixels> {
        at.map(|side| side * self.zoom.get())
    }

    fn area_inward(&self, area: Bounds<Pixels>) -> Bounds<Pixels> {
        area.map(|side| side / self.zoom.get())
    }

    fn area_outward(&self, area: Bounds<Pixels>) -> Bounds<Pixels> {
        area.map(|side| side * self.zoom.get())
    }

    fn frame(&self, frame: WindowBounds) -> WindowBounds {
        match frame {
            WindowBounds::Windowed(area) => WindowBounds::Windowed(self.area_inward(area)),
            WindowBounds::Maximized(area) => WindowBounds::Maximized(self.area_inward(area)),
            WindowBounds::Fullscreen(area) => WindowBounds::Fullscreen(self.area_inward(area)),
        }
    }

    fn input(&self, mut input: PlatformInput) -> PlatformInput {
        if self.zoom.get() == 1. {
            return input;
        }
        let at = match &mut input {
            PlatformInput::MouseDown(event) => &mut event.position,
            PlatformInput::MouseUp(event) => &mut event.position,
            PlatformInput::MousePressure(event) => &mut event.position,
            PlatformInput::MouseMove(event) => &mut event.position,
            PlatformInput::MouseExited(event) => &mut event.position,
            PlatformInput::Scroll(event) => {
                if let ScrollDelta::Pixels(delta) = &mut event.delta {
                    *delta = self.inward(*delta);
                }
                &mut event.position
            }
            PlatformInput::Pinch(event) => &mut event.position,
            PlatformInput::Touch(event) => {
                event.predicted_position = event.predicted_position.map(|at| self.inward(at));
                &mut event.position
            }
            PlatformInput::FileDrop(
                FileDropEvent::Entered { position, .. }
                | FileDropEvent::Pending { position }
                | FileDropEvent::Submit { position },
            ) => position,
            // Keys have no place. GPUI makes the others itself.
            _ => return input,
        };
        *at = self.inward(*at);
        input
    }
}

/// How much larger than usual a window draws.
pub fn of(window: &gpui::Window) -> f32 {
    let id = window.window_handle().window_id();
    let state = WINDOWS.with_borrow(|windows| windows.get(&id).and_then(Weak::upgrade));
    state.map_or(1., |state| state.zoom.get())
}

/// Draws a window larger or smaller. GPUI must not be updating then.
pub fn set(window: WindowId, zoom: f32) {
    let state = WINDOWS.with_borrow(|windows| windows.get(&window).and_then(Weak::upgrade));
    if let Some(state) = state
        && state.zoom.replace(zoom) != zoom
    {
        state.tell();
    }
}

/// Whether this app can draw its windows larger.
#[cfg(all(windows, feature = "smoke"))]
pub fn is_on() -> bool {
    std::env::var_os("CODE_GPUI_APP_ZOOM_PROBE").is_some()
}

/// What GPUI takes for the system.
pub fn platform(inner: Rc<dyn Platform>) -> Rc<dyn Platform> {
    #[cfg(target_os = "macos")]
    cocoa::follow();
    Rc::new(System { inner })
}

struct System {
    inner: Rc<dyn Platform>,
}

struct Zoomed {
    id: WindowId,
    inner: Box<dyn PlatformWindow>,
    state: Rc<State>,
}

impl Drop for Zoomed {
    fn drop(&mut self) {
        WINDOWS.with_borrow_mut(|windows| windows.remove(&self.id));
    }
}

macro_rules! pass {
    ($($(#[$on:meta])* fn $name:ident(&$me:ident $(, $arg:ident: $kind:ty)* $(,)?) $(-> $out:ty)?;)*) => {
        $($(#[$on])* fn $name(&$me $(, $arg: $kind)*) $(-> $out)? {
            $me.inner.$name($($arg),*)
        })*
    };
}

impl Platform for System {
    fn open_window(
        &self,
        handle: AnyWindowHandle,
        options: WindowParams,
    ) -> Result<Box<dyn PlatformWindow>> {
        let id = handle.window_id();
        let inner = self.inner.open_window(handle, options)?;
        let state = Rc::new(State {
            zoom: Cell::new(1.),
            size: Cell::new((inner.content_size(), inner.scale_factor())),
            resized: RefCell::default(),
            #[cfg(target_os = "macos")]
            view: cocoa::view(&*inner),
        });
        WINDOWS.with_borrow_mut(|windows| windows.insert(id, Rc::downgrade(&state)));
        Ok(Box::new(Zoomed { id, inner, state }))
    }

    pass! {
        fn platform_info(&self) -> PlatformInfo;
        fn background_executor(&self) -> BackgroundExecutor;
        fn foreground_executor(&self) -> ForegroundExecutor;
        fn text_system(&self) -> Arc<dyn PlatformTextSystem>;
        fn run(&self, on_finish_launching: Box<dyn FnOnce()>);
        fn quit(&self);
        fn set_initial_windowing(&self, request: WindowingRequest);
        fn request_windowing(&self, request: WindowingRequest) -> Task<Result<()>>;
        fn restart(&self, binary_path: Option<PathBuf>, arguments: Vec<OsString>);
        fn activate(&self, ignoring_other_apps: bool);
        fn set_activation_policy(&self, policy: ActivationPolicy);
        fn hide(&self);
        fn hide_other_apps(&self);
        fn unhide_other_apps(&self);
        fn displays(&self) -> Vec<Rc<dyn PlatformDisplay>>;
        fn primary_display(&self) -> Option<Rc<dyn PlatformDisplay>>;
        fn on_displays_changed(&self, callback: Box<dyn FnMut()>);
        fn active_window(&self) -> Option<AnyWindowHandle>;
        fn window_stack(&self) -> Option<Vec<AnyWindowHandle>>;
        fn is_screen_capture_supported(&self) -> bool;
        fn screen_capture_sources(&self)
            -> oneshot::Receiver<Result<Vec<Rc<dyn ScreenCaptureSource>>>>;
        fn window_appearance(&self) -> WindowAppearance;
        fn set_window_appearance(&self, appearance: Option<WindowAppearance>);
        fn button_layout(&self) -> Option<WindowButtonLayout>;
        fn text_scale_factor(&self) -> f32;
        fn on_text_scale_factor_change(&self, callback: Box<dyn FnMut()>);
        fn open_url(&self, url: &str);
        fn on_open_urls(&self, callback: Box<dyn FnMut(Vec<String>)>);
        fn register_url_scheme(&self, url: &str) -> Task<Result<()>>;
        fn prompt_for_paths(&self, options: PathPromptOptions)
            -> oneshot::Receiver<Result<Option<Vec<PathBuf>>>>;
        fn prompt_for_new_path(&self, directory: &Path, suggested_name: Option<&str>)
            -> oneshot::Receiver<Result<Option<PathBuf>>>;
        fn can_select_mixed_files_and_dirs(&self) -> bool;
        fn reveal_path(&self, path: &Path);
        fn open_with_system(&self, path: &Path);
        fn on_quit(&self, callback: Box<dyn FnMut() -> bool>);
        fn on_reopen(&self, callback: Box<dyn FnMut()>);
        fn on_system_sleep(&self, callback: Box<dyn FnMut()>);
        fn on_system_wake(&self, callback: Box<dyn FnMut()>);
        fn on_app_lifecycle(&self, callback: Box<dyn FnMut(AppLifecyclePhase)>);
        fn on_memory_warning(&self, callback: Box<dyn FnMut()>);
        fn gestures(&self) -> Option<Rc<dyn PlatformGestures>>;
        fn set_menus(&self, menus: Vec<Menu>, keymap: &Keymap);
        fn get_menus(&self) -> Option<Vec<OwnedMenu>>;
        fn set_dock_menu(&self, menu: Vec<MenuItem>, keymap: &Keymap);
        fn perform_dock_menu_action(&self, action: usize);
        fn add_recent_document(&self, path: &Path);
        fn update_jump_list(&self, menus: Vec<MenuItem>, entries: Vec<SmallVec<[PathBuf; 2]>>)
            -> Task<Vec<SmallVec<[PathBuf; 2]>>>;
        fn on_app_menu_action(&self, callback: Box<dyn FnMut(&dyn Action)>);
        fn on_will_open_app_menu(&self, callback: Box<dyn FnMut()>);
        fn on_validate_app_menu_command(&self, callback: Box<dyn FnMut(&dyn Action) -> bool>);
        fn debug_state(&self) -> serde_json::Value;
        fn thermal_state(&self) -> ThermalState;
        fn on_thermal_state_change(&self, callback: Box<dyn FnMut()>);
        fn prevent_idle_sleep(&self, reason: &str) -> Task<Result<ActivityGuard>>;
        fn power_mode(&self) -> PowerMode;
        fn on_power_mode_change(&self, callback: Box<dyn FnMut()>);
        fn set_app_identity(&self, identifier: &str, name: &str);
        fn show_system_notification(&self, notification: SystemNotification);
        fn dismiss_system_notification(&self, tag: &str) -> Task<()>;
        fn on_system_notification_response(
            &self,
            callback: Box<dyn FnMut(SystemNotificationResponse)>,
        );
        fn compositor_name(&self) -> &'static str;
        fn graphical_environment(&self) -> Option<GraphicalEnvironment>;
        fn app_path(&self) -> Result<PathBuf>;
        fn path_for_auxiliary_executable(&self, name: &str) -> Result<PathBuf>;
        fn set_cursor_style(&self, style: CursorStyle);
        fn hide_cursor_until_mouse_moves(&self);
        fn is_cursor_visible(&self) -> bool;
        fn should_auto_hide_scrollbars(&self) -> bool;
        fn read_from_clipboard(&self) -> Option<ClipboardItem>;
        fn write_to_clipboard(&self, item: ClipboardItem);
        fn read_from_clipboard_async(&self)
            -> Task<Result<Option<ClipboardItem>, ClipboardReadError>>;
        #[cfg(target_os = "linux")]
        fn read_from_primary(&self) -> Option<ClipboardItem>;
        #[cfg(target_os = "linux")]
        fn write_to_primary(&self, item: ClipboardItem);
        #[cfg(target_os = "macos")]
        fn read_from_find_pasteboard(&self) -> Option<ClipboardItem>;
        #[cfg(target_os = "macos")]
        fn write_to_find_pasteboard(&self, item: ClipboardItem);
        fn write_credentials(&self, url: &str, username: &str, password: &[u8]) -> Task<Result<()>>;
        #[cfg(target_os = "macos")]
        fn write_credentials_if_not_exists(&self, url: &str, username: &str, password: &[u8])
            -> Task<Result<bool>>;
        fn read_credentials(&self, url: &str) -> Task<Result<Option<(String, Vec<u8>)>>>;
        fn delete_credentials(&self, url: &str) -> Task<Result<()>>;
        fn keyboard_layout(&self) -> Box<dyn PlatformKeyboardLayout>;
        fn keyboard_mapper(&self) -> Rc<dyn PlatformKeyboardMapper>;
        fn on_keyboard_layout_change(&self, callback: Box<dyn FnMut()>);
    }
}

impl HasWindowHandle for Zoomed {
    fn window_handle(&self) -> Result<WindowHandle<'_>, HandleError> {
        self.inner.window_handle()
    }
}

impl HasDisplayHandle for Zoomed {
    fn display_handle(&self) -> Result<DisplayHandle<'_>, HandleError> {
        self.inner.display_handle()
    }
}

impl PlatformWindow for Zoomed {
    fn bounds(&self) -> Bounds<Pixels> {
        self.state.area_inward(self.inner.bounds())
    }

    fn window_bounds(&self) -> WindowBounds {
        self.state.frame(self.inner.window_bounds())
    }

    fn inner_window_bounds(&self) -> WindowBounds {
        self.state.frame(self.inner.inner_window_bounds())
    }

    fn content_size(&self) -> Size<Pixels> {
        let zoom = self.state.zoom.get();
        self.inner.content_size().map(|side| side / zoom)
    }

    fn visual_viewport_bounds(&self) -> Bounds<Pixels> {
        self.state.area_inward(self.inner.visual_viewport_bounds())
    }

    fn resize(&mut self, size: Size<Pixels>) {
        let zoom = self.state.zoom.get();
        self.inner.resize(size.map(|side| side * zoom));
    }

    fn scale_factor(&self) -> f32 {
        self.inner.scale_factor() * self.state.zoom.get()
    }

    fn mouse_position(&self) -> Point<Pixels> {
        self.state.inward(self.inner.mouse_position())
    }

    fn on_input(&self, mut callback: Box<dyn FnMut(PlatformInput) -> DispatchEventResult>) {
        let state = self.state.clone();
        let own = Box::new(move |input| callback(state.input(input)));
        self.inner.on_input(own);
    }

    fn on_resize(&self, callback: Resized) {
        self.state.resized.replace(Some(callback));
        let state = self.state.clone();
        self.inner.on_resize(Box::new(move |size, scale| {
            state.size.set((size, scale));
            state.tell();
        }));
    }

    unsafe fn attach_native_view(
        &self,
        id: NativeViewId,
        view: std::ptr::NonNull<std::ffi::c_void>,
    ) -> Option<Box<dyn std::any::Any>> {
        // SAFETY: The caller promises the same.
        unsafe { self.inner.attach_native_view(id, view) }
    }

    fn on_hit_test_native_view(
        &self,
        mut callback: Box<dyn FnMut(Point<Pixels>) -> Option<NativeViewId>>,
    ) {
        let state = self.state.clone();
        let own = Box::new(move |at| callback(state.inward(at)));
        self.inner.on_hit_test_native_view(own);
    }

    fn show_window_menu(&self, position: Point<Pixels>) {
        self.inner.show_window_menu(self.state.outward(position));
    }

    fn set_exclusive_zone(&self, zone: Pixels) {
        self.inner.set_exclusive_zone(zone * self.state.zoom.get());
    }

    fn set_input_region(&self, region: Option<&[Bounds<Pixels>]>) {
        let region = region.map(|region| {
            let areas = region.iter().map(|area| self.state.area_outward(*area));
            areas.collect::<Vec<_>>()
        });
        self.inner.set_input_region(region.as_deref());
    }

    fn set_client_inset(&self, inset: Pixels) {
        self.inner.set_client_inset(inset * self.state.zoom.get());
    }

    fn set_client_corner_radii(&self, radii: Corners<Pixels>) {
        let zoom = self.state.zoom.get();
        let radii = radii.map(|radius| *radius * zoom);
        self.inner.set_client_corner_radii(radii);
    }

    fn update_ime_position(&self, bounds: Bounds<Pixels>) {
        self.inner
            .update_ime_position(self.state.area_outward(bounds));
    }

    fn set_input_handler(&mut self, input_handler: PlatformInputHandler) {
        self.inner.set_input_handler(input_handler);
    }

    fn take_input_handler(&mut self) -> Option<PlatformInputHandler> {
        self.inner.take_input_handler()
    }

    fn set_text_input_configuration(&mut self, configuration: TextInputConfiguration) {
        self.inner.set_text_input_configuration(configuration);
    }

    fn set_title(&mut self, title: &str) {
        self.inner.set_title(title);
    }

    fn set_edited(&mut self, edited: bool) {
        self.inner.set_edited(edited);
    }

    fn set_app_id(&mut self, app_id: &str) {
        self.inner.set_app_id(app_id);
    }

    fn map_window(&mut self) -> Result<()> {
        self.inner.map_window()
    }

    // These keep the size that the system gives them: the buttons of the
    // window on macOS.
    pass! {
        fn is_maximized(&self) -> bool;
        fn on_visual_viewport_changed(&self, callback: Box<dyn FnMut()>);
        fn prepare_frame(&self) -> bool;
        fn appearance(&self) -> WindowAppearance;
        fn display(&self) -> Option<Rc<dyn PlatformDisplay>>;
        fn modifiers(&self) -> Modifiers;
        fn capslock(&self) -> Capslock;
        fn prompt(
            &self,
            level: PromptLevel,
            msg: &str,
            detail: Option<&str>,
            answers: &[PromptButton],
        ) -> Option<oneshot::Receiver<usize>>;
        fn activate(&self);
        fn request_attention(&self);
        fn is_active(&self) -> bool;
        fn visibility(&self) -> WindowVisibility;
        fn is_hovered(&self) -> bool;
        fn background_appearance(&self) -> WindowBackgroundAppearance;
        fn set_background_appearance(&self, background_appearance: WindowBackgroundAppearance);
        fn minimize(&self);
        fn zoom(&self);
        fn toggle_fullscreen(&self);
        fn is_fullscreen(&self) -> bool;
        fn debug_state(&self) -> serde_json::Value;
        fn frame_waker(&self) -> Option<Rc<dyn Fn()>>;
        fn on_request_frame(&self, callback: Box<dyn FnMut(RequestFrameOptions)>);
        fn on_active_status_change(&self, callback: Box<dyn FnMut(bool)>);
        fn on_visibility_change(&self, callback: Box<dyn FnMut(WindowVisibility)>);
        fn on_hover_status_change(&self, callback: Box<dyn FnMut(bool)>);
        fn on_moved(&self, callback: Box<dyn FnMut()>);
        fn on_display_changed(&self, callback: Box<dyn FnMut()>);
        fn on_should_close(&self, callback: Box<dyn FnMut() -> bool>);
        fn on_hit_test_window_control(
            &self,
            callback: Box<dyn FnMut() -> Option<WindowControlArea>>,
        );
        fn on_close(&self, callback: Box<dyn FnOnce()>);
        fn set_focused_native_view(&self, id: Option<NativeViewId>);
        fn on_native_view_focused(&self, callback: Box<dyn FnMut(NativeViewId)>);
        fn on_key_down_before_native_view(&self, callback: Box<dyn FnMut(KeyDownEvent) -> bool>);
        fn on_appearance_changed(&self, callback: Box<dyn FnMut()>);
        fn on_button_layout_changed(&self, callback: Box<dyn FnMut()>);
        fn draw(&self, scene: &Scene);
        fn schedule_frame(&self);
        fn sprite_atlas(&self) -> Arc<dyn PlatformAtlas>;
        fn is_subpixel_rendering_supported(&self) -> bool;
        fn get_title(&self) -> String;
        fn tabbed_windows(&self) -> Option<Vec<SystemWindowTab>>;
        fn tab_bar_visible(&self) -> bool;
        fn set_document_path(&self, path: Option<&Path>);
        fn can_preview_files(&self) -> bool;
        fn preview_file(&self, path: &Path, dismiss_keystrokes: Vec<KeybindingKeystroke>);
        fn toggle_simple_fullscreen(&self);
        fn is_simple_fullscreen(&self) -> bool;
        #[cfg(target_os = "macos")]
        fn set_traffic_light_position(&self, position: Point<Pixels>);
        #[cfg(target_os = "macos")]
        fn set_native_titlebar_visibility(&self, visible: bool);
        fn show_character_palette(&self);
        fn titlebar_double_click(&self, is_resizable: bool, is_minimizable: bool);
        fn on_move_tab_to_new_window(&self, callback: Box<dyn FnMut()>);
        fn on_merge_all_windows(&self, callback: Box<dyn FnMut()>);
        fn on_select_previous_tab(&self, callback: Box<dyn FnMut()>);
        fn on_select_next_tab(&self, callback: Box<dyn FnMut()>);
        fn on_toggle_tab_bar(&self, callback: Box<dyn FnMut()>);
        fn merge_all_windows(&self);
        fn move_tab_to_new_window(&self);
        fn toggle_window_tab_overview(&self);
        fn set_tabbing_identifier(&self, identifier: Option<String>);
        fn native_window_state(&self) -> Option<Vec<u8>>;
        fn restore_native_window_state(&self, state: &[u8]);
        #[cfg(windows)]
        fn get_raw_handle(&self) -> gpui_windows::Win32::Foundation::HWND;
        fn request_decorations(&self, decorations: WindowDecorations);
        fn start_window_move(&self);
        fn can_start_external_drag(&self) -> bool;
        fn start_external_drag(&self, payload: &ExternalDragPayload) -> bool;
        fn start_window_resize(&self, edge: ResizeEdge);
        fn window_decorations(&self) -> Decorations;
        fn window_controls(&self) -> WindowControls;
        fn gpu_specs(&self) -> Option<GpuSpecs>;
        fn insets(&self) -> WindowInsets;
        fn on_insets_changed(&self, callback: Box<dyn FnMut(WindowInsets)>);
        fn set_back_handler(&self, callback: Box<dyn FnMut()>);
        fn set_back_enabled(&self, enabled: bool);
        fn show_soft_keyboard(&self);
        fn hide_soft_keyboard(&self);
        fn text_input_state_changed(&self, change: TextInputStateChange);
        fn play_system_bell(&self);
        fn a11y_init(&self, callbacks: A11yCallbacks);
        fn a11y_tree_update(&self, tree_update: accesskit::TreeUpdate);
        fn a11y_update_window_bounds(&self);
        #[cfg(feature = "smoke")]
        fn render_to_image(&self, scene: &Scene) -> Result<image::RgbaImage>;
    }
}

/// A place on the screen, seen from the corner of a window that grows.
#[cfg(any(target_os = "macos", test))]
fn moved(corner: [f64; 2], at: [f64; 2], factor: f64) -> [f64; 2] {
    std::array::from_fn(|side| corner[side] + (at[side] - corner[side]) * factor)
}

#[cfg(test)]
mod tests {
    use super::*;
    // GPUI has one of the same name.
    use std::prelude::v1::test;

    fn state(zoom: f32) -> State {
        State {
            zoom: Cell::new(zoom),
            size: Cell::new((size(px(800.), px(600.)), 2.)),
            resized: RefCell::default(),
            #[cfg(target_os = "macos")]
            view: None,
        }
    }

    #[test]
    fn a_larger_window_has_fewer_pixels_of_a_finer_kind() {
        let state = Rc::new(state(1.25));
        let told = Rc::new(Cell::new(None));
        let last = told.clone();
        state.resized.replace(Some(Box::new(move |size, scale| {
            last.set(Some((size, scale)))
        })));
        state.tell();
        assert_eq!(told.take(), Some((size(px(640.), px(480.)), 2.5)));
        state.zoom.set(1.);
        state.tell();
        assert_eq!(told.take(), Some((size(px(800.), px(600.)), 2.)));
        let area = Bounds::new(point(px(10.), px(20.)), size(px(100.), px(50.)));
        state.zoom.set(2.);
        assert_eq!(state.area_inward(state.area_outward(area)), area);
        assert_eq!(state.area_outward(area).size, size(px(200.), px(100.)));
    }

    #[test]
    fn the_pointer_and_a_trackpad_move_as_far_as_the_hand() {
        let state = state(2.);
        let at = point(px(300.), px(80.));
        let scrolled = PlatformInput::Scroll(ScrollEvent {
            position: at,
            delta: ScrollDelta::Pixels(point(px(0.), px(-30.))),
            ..Default::default()
        });
        let PlatformInput::Scroll(event) = state.input(scrolled) else {
            unreachable!()
        };
        assert_eq!(event.position, point(px(150.), px(40.)));
        assert_eq!(event.delta.pixel_delta(px(20.)).y, px(-15.));
        // A step of a wheel is a number of lines, whatever their size.
        let lines = PlatformInput::Scroll(ScrollEvent {
            delta: ScrollDelta::Lines(point(0., -3.)),
            ..Default::default()
        });
        let PlatformInput::Scroll(event) = state.input(lines) else {
            unreachable!()
        };
        assert_eq!(event.delta.pixel_delta(px(20.)).y, px(-60.));
        let dropped = PlatformInput::FileDrop(FileDropEvent::Submit { position: at });
        let PlatformInput::FileDrop(FileDropEvent::Submit { position }) = state.input(dropped)
        else {
            unreachable!()
        };
        assert_eq!(position, point(px(150.), px(40.)));
    }

    #[test]
    fn places_on_the_screen_grow_from_the_corner_of_the_window() {
        assert_eq!(moved([100., 900.], [140., 850.], 1.5), [160., 825.]);
        assert_eq!(moved([100., 900.], [160., 825.], 1. / 1.5), [140., 850.]);
    }
}
