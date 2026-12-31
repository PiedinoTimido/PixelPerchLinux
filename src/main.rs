#![cfg_attr(target_os = "windows", windows_subsystem = "windows")]
#![cfg_attr(target_os = "windows", allow(dead_code))]

#[cfg(target_os = "windows")]
include!("windows_main.rs");

#[cfg(target_os = "linux")]
mod platform;

#[cfg(target_os = "linux")]
fn main() {
    if let Err(error) = platform::linux::run() {
        eprintln!("PixelPerch: {error}");
        std::process::exit(1);
    }
}
