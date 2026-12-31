# Building on Fedora KDE

The Linux executable currently provides the closed clock pill. On Plasma
Wayland it uses GTK4 Layer Shell when `gtk4-layer-shell` is installed; on X11
or a compositor without Layer Shell it starts as an undecorated GTK window.
The existing Windows panels are not enabled in the Linux build until their
native integrations are implemented.

Install the Fedora build and runtime libraries:

```sh
sudo dnf install gcc gtk4-devel gtk4-layer-shell gtk4-layer-shell-devel
```

Build and run:

```sh
cargo build --release
./target/release/pixelperch
```

The app reads `~/.config/pixelperch/config.toml` (or
`$XDG_CONFIG_HOME/pixelperch/config.toml`) and creates its data directory under
`~/.local/share/pixelperch` (or `$XDG_DATA_HOME/pixelperch`). The current clock
implementation honors the shared `[island]` options `idle`, `clock_date`,
`clock_size`, and `opacity`. For example:

```toml
[island]
idle = "clock"
clock_date = "day"
clock_size = 100
opacity = 50
```

`idle` accepts `clock`, `line`, `pill`, or `hidden`; `clock_date` accepts
`none`, `weekday`, `short`, `iso`, or `day`. GTK4 development files are needed
at link time. Layer Shell is loaded at runtime, so an X11 session does not
require its library.
