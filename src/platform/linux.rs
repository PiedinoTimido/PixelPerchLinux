//! Native Linux clock overlay. Tab integrations are added as their native
//! services and rendering paths are ported.

use std::ffi::{CString, c_char, c_int, c_uint, c_void};
use std::io;
use std::path::PathBuf;
use std::sync::atomic::{AtomicPtr, Ordering};

use chrono::Local;
use serde::Deserialize;

const GTK_PRIORITY_APPLICATION: c_uint = 600;
const G_APPLICATION_FLAGS_NONE: c_uint = 0;
const GTK_ORIENTATION_HORIZONTAL: c_int = 0;
const GTK_ALIGN_CENTER: c_int = 3;
const GTK_LAYER_SHELL_TOP: c_int = 2;
const GTK_LAYER_SHELL_EDGE_TOP: c_int = 2;
const GTK_LAYER_SHELL_KEYBOARD_MODE_NONE: c_int = 0;
const RTLD_NOW: c_int = 2;

static ACTIVE_WINDOW: AtomicPtr<GtkWindow> = AtomicPtr::new(std::ptr::null_mut());

#[repr(C)]
struct GtkApplication(c_void);

#[repr(C)]
struct GtkWidget(c_void);

#[repr(C)]
struct GtkWindow(c_void);

#[repr(C)]
struct GtkCssProvider(c_void);

#[repr(C)]
struct GdkDisplay(c_void);

#[link(name = "gtk-4")]
unsafe extern "C" {
    fn gtk_application_new(application_id: *const c_char, flags: c_uint) -> *mut GtkApplication;
    fn gtk_application_window_new(application: *mut GtkApplication) -> *mut GtkWidget;
    fn gtk_window_set_title(window: *mut GtkWindow, title: *const c_char);
    fn gtk_window_set_decorated(window: *mut GtkWindow, setting: c_int);
    fn gtk_window_set_resizable(window: *mut GtkWindow, setting: c_int);
    fn gtk_window_set_default_size(window: *mut GtkWindow, width: c_int, height: c_int);
    fn gtk_window_set_child(window: *mut GtkWindow, child: *mut GtkWidget);
    fn gtk_window_present(window: *mut GtkWindow);
    fn gtk_box_new(orientation: c_int, spacing: c_int) -> *mut GtkWidget;
    fn gtk_box_append(container: *mut GtkWidget, child: *mut GtkWidget);
    fn gtk_label_new(text: *const c_char) -> *mut GtkWidget;
    fn gtk_label_set_text(label: *mut GtkWidget, text: *const c_char);
    fn gtk_widget_set_halign(widget: *mut GtkWidget, align: c_int);
    fn gtk_widget_set_valign(widget: *mut GtkWidget, align: c_int);
    fn gtk_widget_set_size_request(widget: *mut GtkWidget, width: c_int, height: c_int);
    fn gtk_widget_add_css_class(widget: *mut GtkWidget, css_class: *const c_char);
    fn gtk_css_provider_new() -> *mut GtkCssProvider;
    fn gtk_css_provider_load_from_data(
        provider: *mut GtkCssProvider,
        data: *const c_char,
        length: isize,
    );
    fn gtk_style_context_add_provider_for_display(
        display: *mut GdkDisplay,
        provider: *mut GtkCssProvider,
        priority: c_uint,
    );
    fn gdk_display_get_default() -> *mut GdkDisplay;
}

#[link(name = "gio-2.0")]
unsafe extern "C" {
    fn g_application_run(
        application: *mut GtkApplication,
        argc: c_int,
        argv: *mut *mut c_char,
    ) -> c_int;
}

#[link(name = "gobject-2.0")]
unsafe extern "C" {
    fn g_object_unref(object: *mut c_void);
    fn g_signal_connect_data(
        instance: *mut c_void,
        signal: *const c_char,
        callback: Option<unsafe extern "C" fn(*mut GtkApplication, *mut c_void)>,
        data: *mut c_void,
        destroy: Option<unsafe extern "C" fn(*mut c_void, *mut c_void)>,
        flags: c_uint,
    ) -> u64;
}

#[link(name = "glib-2.0")]
unsafe extern "C" {
    fn g_timeout_add_seconds_full(
        priority: c_int,
        interval: c_uint,
        callback: Option<unsafe extern "C" fn(*mut c_void) -> c_int>,
        data: *mut c_void,
        destroy: Option<unsafe extern "C" fn(*mut c_void)>,
    ) -> c_uint;
}

#[link(name = "dl")]
unsafe extern "C" {
    fn dlopen(filename: *const c_char, flags: c_int) -> *mut c_void;
    fn dlsym(handle: *mut c_void, symbol: *const c_char) -> *mut c_void;
}

type LayerInit = unsafe extern "C" fn(*mut GtkWindow);
type LayerIsSupported = unsafe extern "C" fn() -> c_int;
type LayerSetLayer = unsafe extern "C" fn(*mut GtkWindow, c_int);
type LayerSetAnchor = unsafe extern "C" fn(*mut GtkWindow, c_int, c_int);
type LayerSetExclusiveZone = unsafe extern "C" fn(*mut GtkWindow, c_int);
type LayerSetKeyboardMode = unsafe extern "C" fn(*mut GtkWindow, c_int);

#[derive(Clone, Copy, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
enum Idle {
    #[default]
    Clock,
    Line,
    Pill,
    Hidden,
}

#[derive(Clone, Copy, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
enum ClockDate {
    None,
    Weekday,
    Short,
    Iso,
    #[default]
    Day,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct IslandConfig {
    idle: Idle,
    clock_date: ClockDate,
    clock_size: f32,
    opacity: Option<f32>,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct LinuxConfig {
    island: IslandConfig,
}

pub fn run() -> Result<(), Box<dyn std::error::Error>> {
    let paths = DataPaths::discover()?;
    std::fs::create_dir_all(&paths.config)?;
    std::fs::create_dir_all(&paths.data)?;
    let config = match std::fs::read_to_string(paths.config.join("config.toml")) {
        Ok(text) => toml::from_str::<LinuxConfig>(&text)?,
        Err(error) if error.kind() == io::ErrorKind::NotFound => LinuxConfig::default(),
        Err(error) => return Err(error.into()),
    };
    if matches!(config.island.idle, Idle::Hidden) {
        return Ok(());
    }

    let app_id = CString::new("io.github.pixelperch.PixelPerch")?;
    let app = unsafe { gtk_application_new(app_id.as_ptr(), G_APPLICATION_FLAGS_NONE) };
    if app.is_null() {
        return Err("GTK could not create the application".into());
    }
    let launch = Box::new(Launch {
        config: config.island,
    });
    let launch_ptr = Box::into_raw(launch).cast::<c_void>();
    let signal = CString::new("activate")?;
    unsafe {
        g_signal_connect_data(
            app.cast(),
            signal.as_ptr(),
            Some(activate),
            launch_ptr,
            Some(drop_launch),
            0,
        );
        let result = g_application_run(app, 0, std::ptr::null_mut());
        g_object_unref(app.cast());
        if result != 0 {
            return Err(format!("GTK application exited with status {result}").into());
        }
    }
    Ok(())
}

struct DataPaths {
    config: PathBuf,
    data: PathBuf,
}

impl DataPaths {
    fn discover() -> io::Result<Self> {
        let home = std::env::var_os("HOME")
            .map(PathBuf::from)
            .ok_or_else(|| io::Error::other("HOME is not set"))?;
        let config_home = std::env::var_os("XDG_CONFIG_HOME").map(PathBuf::from);
        let data_home = std::env::var_os("XDG_DATA_HOME").map(PathBuf::from);
        Ok(xdg_paths(
            &home,
            config_home.as_deref(),
            data_home.as_deref(),
        ))
    }
}

struct Launch {
    config: IslandConfig,
}

unsafe extern "C" fn activate(app: *mut GtkApplication, data: *mut c_void) {
    let active = ACTIVE_WINDOW.load(Ordering::Relaxed);
    if !active.is_null() {
        unsafe { gtk_window_present(active) };
        return;
    }
    let launch = unsafe { &*data.cast::<Launch>() };
    let window = unsafe { gtk_application_window_new(app) };
    let window_ptr = window.cast::<GtkWindow>();
    ACTIVE_WINDOW.store(window_ptr, Ordering::Relaxed);
    let title = c"PixelPerch";
    unsafe {
        gtk_window_set_title(window_ptr, title.as_ptr());
        gtk_window_set_decorated(window_ptr, 0);
        gtk_window_set_resizable(window_ptr, 0);
    }

    let scale = if launch.config.clock_size.is_finite() {
        launch.config.clock_size.clamp(100.0, 150.0) / 100.0
    } else {
        1.0
    };
    let (width, height) = if matches!(launch.config.idle, Idle::Line) {
        (120, 6)
    } else {
        (200, 34)
    };
    let (width, height) = (
        (width as f32 * scale).round() as i32,
        (height as f32 * scale).round() as i32,
    );
    unsafe { gtk_window_set_default_size(window_ptr, width, height) };

    let container = unsafe { gtk_box_new(GTK_ORIENTATION_HORIZONTAL, 0) };
    let css_class = c"island";
    unsafe {
        gtk_widget_add_css_class(container, css_class.as_ptr());
        if matches!(launch.config.idle, Idle::Line) {
            gtk_widget_add_css_class(container, c"line".as_ptr());
        }
        gtk_widget_set_halign(container, GTK_ALIGN_CENTER);
        gtk_widget_set_valign(container, GTK_ALIGN_CENTER);
        gtk_widget_set_size_request(container, width, height);
    }
    let label = if matches!(launch.config.idle, Idle::Clock) {
        let initial = clock_text(launch.config.clock_date);
        let initial = CString::new(initial).unwrap_or_default();
        let label = unsafe { gtk_label_new(initial.as_ptr()) };
        unsafe {
            gtk_widget_set_halign(label, GTK_ALIGN_CENTER);
            gtk_widget_set_valign(label, GTK_ALIGN_CENTER);
            gtk_box_append(container, label);
        }
        label
    } else {
        std::ptr::null_mut()
    };
    unsafe { gtk_window_set_child(window_ptr, container) };
    install_style(launch.config.opacity, scale);
    if !label.is_null() {
        let ticker = Box::new(ClockTicker {
            label,
            date: launch.config.clock_date,
        });
        unsafe {
            g_timeout_add_seconds_full(
                0,
                1,
                Some(refresh_clock),
                Box::into_raw(ticker).cast(),
                Some(drop_clock_ticker),
            );
        }
    }
    configure_layer_shell(window_ptr);
    unsafe { gtk_window_present(window_ptr) };
}

struct ClockTicker {
    label: *mut GtkWidget,
    date: ClockDate,
}

unsafe extern "C" fn drop_launch(data: *mut c_void, _notify: *mut c_void) {
    drop(unsafe { Box::from_raw(data.cast::<Launch>()) });
}

unsafe extern "C" fn drop_clock_ticker(data: *mut c_void) {
    drop(unsafe { Box::from_raw(data.cast::<ClockTicker>()) });
}

unsafe extern "C" fn refresh_clock(data: *mut c_void) -> c_int {
    let ticker = unsafe { &*data.cast::<ClockTicker>() };
    let text = match CString::new(clock_text(ticker.date)) {
        Ok(text) => text,
        Err(_) => return 1,
    };
    unsafe { gtk_label_set_text(ticker.label, text.as_ptr()) };
    1
}

fn clock_text(date: ClockDate) -> String {
    let now = Local::now();
    match date {
        ClockDate::None => now.format("%H:%M").to_string(),
        ClockDate::Weekday => now.format("%H:%M · %a").to_string(),
        ClockDate::Short => now.format("%H:%M · %x").to_string(),
        ClockDate::Iso => now.format("%H:%M · %Y-%m-%d").to_string(),
        ClockDate::Day => now.format("%H:%M · %a %-d %b").to_string(),
    }
}

fn install_style(opacity: Option<f32>, scale: f32) {
    let alpha = opacity
        .filter(|value| value.is_finite())
        .map_or(0.502, |value| value.clamp(20.0, 100.0) / 100.0);
    let css = format!(
        "window {{ background-color: transparent; }} .island {{ background-color: rgba(28, 28, 30, {alpha:.3}); color: white; border-radius: {:.1}px; padding: 0 {:.1}px; font-family: sans-serif; font-size: {:.1}px; }} .island.line {{ background-color: #2be4ea; border-radius: {:.1}px; padding: 0; }}",
        17.0 * scale,
        16.0 * scale,
        14.0 * scale,
        3.0 * scale
    );
    let Ok(css) = CString::new(css) else { return };
    unsafe {
        let display = gdk_display_get_default();
        let provider = gtk_css_provider_new();
        if display.is_null() || provider.is_null() {
            return;
        }
        gtk_css_provider_load_from_data(provider, css.as_ptr(), -1);
        gtk_style_context_add_provider_for_display(display, provider, GTK_PRIORITY_APPLICATION);
        g_object_unref(provider.cast());
    }
}

fn configure_layer_shell(window: *mut GtkWindow) {
    let library = unsafe { dlopen(c"libgtk4-layer-shell.so.0".as_ptr(), RTLD_NOW) };
    if library.is_null() {
        eprintln!("PixelPerch: gtk4-layer-shell is missing; showing a regular GTK window");
        return;
    }
    unsafe {
        let is_supported = load_symbol::<LayerIsSupported>(library, c"gtk_layer_is_supported");
        let Some(is_supported) = is_supported else {
            eprintln!(
                "PixelPerch: gtk4-layer-shell has no support query; showing a regular GTK window"
            );
            return;
        };
        if is_supported() == 0 {
            eprintln!(
                "PixelPerch: this display does not support layer shell; showing a regular GTK window"
            );
            return;
        }
        let (Some(init), Some(set_layer), Some(set_anchor), Some(set_zone), Some(set_keyboard)) = (
            load_symbol::<LayerInit>(library, c"gtk_layer_init_for_window"),
            load_symbol::<LayerSetLayer>(library, c"gtk_layer_set_layer"),
            load_symbol::<LayerSetAnchor>(library, c"gtk_layer_set_anchor"),
            load_symbol::<LayerSetExclusiveZone>(library, c"gtk_layer_set_exclusive_zone"),
            load_symbol::<LayerSetKeyboardMode>(library, c"gtk_layer_set_keyboard_mode"),
        ) else {
            eprintln!("PixelPerch: gtk4-layer-shell is incomplete; showing a regular GTK window");
            return;
        };
        init(window);
        set_layer(window, GTK_LAYER_SHELL_TOP);
        set_anchor(window, GTK_LAYER_SHELL_EDGE_TOP, 1);
        set_zone(window, 0);
        set_keyboard(window, GTK_LAYER_SHELL_KEYBOARD_MODE_NONE);
    }
}

unsafe fn load_symbol<T: Copy>(library: *mut c_void, name: &std::ffi::CStr) -> Option<T> {
    let symbol = unsafe { dlsym(library, name.as_ptr()) };
    (!symbol.is_null()).then(|| unsafe { std::mem::transmute_copy(&symbol) })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn xdg_paths_follow_the_environment() {
        let home = PathBuf::from("/home/tester");
        let config = PathBuf::from("/tmp/config");
        let data = PathBuf::from("/tmp/data");
        assert_eq!(
            xdg_paths(&home, Some(&config), Some(&data)).config,
            config.join("pixelperch")
        );
        assert_eq!(
            xdg_paths(&home, None, None).data,
            home.join(".local/share/pixelperch")
        );
    }

    #[test]
    fn island_settings_read_the_shared_clock_options() {
        let config: LinuxConfig =
            toml::from_str("[island]\nidle = 'line'\nclock_date = 'iso'\nopacity = 72.0\n")
                .unwrap();
        assert!(matches!(config.island.idle, Idle::Line));
        assert!(matches!(config.island.clock_date, ClockDate::Iso));
        assert_eq!(config.island.opacity, Some(72.0));
    }
}

fn xdg_paths(
    home: &std::path::Path,
    config_home: Option<&std::path::Path>,
    data_home: Option<&std::path::Path>,
) -> DataPaths {
    DataPaths {
        config: config_home
            .map(PathBuf::from)
            .unwrap_or_else(|| home.join(".config"))
            .join("pixelperch"),
        data: data_home
            .map(PathBuf::from)
            .unwrap_or_else(|| home.join(".local/share"))
            .join("pixelperch"),
    }
}
