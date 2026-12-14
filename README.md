# Vantage

Vantage is a desktop environment for Debian 13 on x86-64. Its Wayland
compositor is built in Rust with Smithay. The shell uses the Contours
wallpaper and a single bottom taskbar. Click the mountain icon or tap **Super**
to open Start. Search apps and settings with **Super+S** or **Super+Space**.
Start groups pinned apps, recent launches from Start in this login session,
and the remaining apps in alphabetical order. The power button opens the
native session's power menu.

Use **Super+D** or the strip at the far right to show the desktop. Repeat to
restore the windows hidden on this workspace. In **Settings → Desktop Controls**,
choose app alignment, taskbar size, a compact tray or auto-hide. Move to the bottom edge
to reveal a hidden taskbar. On wider screens, click a workspace number or
scroll over it to switch. The accent line follows the current workspace.
A dot marks other workspaces with open windows. **Console** and **Files**
open from the taskbar.
Files uses Thunar with sortable details, breadcrumbs, and a frosted theme.

Click the overview icon beside the workspace buttons or press **Super+Tab**
to zoom out. Click a preview to switch windows. You can also use the arrow
keys or **Tab**, then **Enter**. **Esc** goes back to the desktop. Hold **Alt**
and tap **Tab** to move through the previews, then release **Alt** to switch.
Add **Shift** to cycle in reverse.

Drag a window edge or corner to resize. Drag the title bar to the left or
right edge for half the desktop, a corner for a quarter, or the top to maximize.
The outline shows where the window will land. If a quarter is too small for the
app, Vantage offers the corresponding half when it fits.

**Super+Left** and **Super+Right** tile the focused window. From a tiled window,
press **Super+Shift+Up** or **Super+Shift+Down** to select the upper or lower
corner. Repeat the corner shortcut to return to the half. Repeat the side
shortcut from a half to restore the floating window. **Super+Up** toggles maximization.
**Super+Down** minimizes. Restore a minimized window from the overview, or
click its taskbar icon for Console or Files.

## Build on Debian 13

Install a stable Rust toolchain and the build and runtime packages.

```sh
sudo apt install build-essential pkg-config libwayland-dev libxkbcommon-dev \
    libdrm-dev libgbm-dev libudev-dev libinput-dev libseat-dev \
    libegl-mesa0 libgl1-mesa-dri libxkbcommon-x11-0 libgtk-4-dev \
    libvte-2.91-gtk4-dev fonts-jetbrains-mono fonts-inter-variable thunar dbus-daemon
cargo build --release --locked --bins
```

## Install the login session

On Debian 13, install the desktop utilities alongside the build dependencies above.

```sh
sudo apt install network-manager blueman pavucontrol pulseaudio-utils \
    pipewire-pulse wireplumber lxpolkit power-profiles-daemon
sudo install -Dm755 target/release/vantage /usr/local/bin/vantage
sudo install -Dm755 target/release/vantage-console /usr/local/bin/vantage-console
sudo install -Dm644 session/org.vantage.Notes.desktop /usr/local/share/applications/org.vantage.Notes.desktop
sudo install -Dm644 session/org.vantage.TaskManager.desktop /usr/local/share/applications/org.vantage.TaskManager.desktop
sudo install -Dm644 assets/icons/org.vantage.TaskManager.svg /usr/local/share/icons/hicolor/scalable/apps/org.vantage.TaskManager.svg
sudo install -Dm644 session/vantage.desktop /usr/share/wayland-sessions/vantage.desktop
sudo install -Dm644 session/pam/vantage-lock /etc/pam.d/vantage-lock
```

Select **Vantage** at a display manager that supports Wayland sessions, such as
Debian's LightDM. A normal LightDM sign-in opens the Vantage desktop directly.
On the first sign-in to a new profile, Vantage offers a skippable setup for
light or dark appearance, built-in app text size, and Reduce Motion. Change
those choices later in **Settings → Appearance** and **Settings → Accessibility**.
Use Vantage's lock command to secure an active desktop. Remove the old
Vantage preview entry from your previous desktop's autostart if you used it.

The Vantage installer selects the Vantage greeter in LightDM. To recover the
graphical sign-in if the greeter fails, press **Ctrl+Alt+F2** to open a text
console and sign in as an administrator. Add this override in
`/etc/lightdm/lightdm.conf.d/90-greeter-recovery.conf` and reboot.

```ini
[Seat:*]
greeter-session=lightdm-gtk-greeter
```

Open **Quick settings** from the bottom-right controls or press **Super+A** or **Super+C**.
Click the speaker to mute or unmute. Drag the sliders for volume and brightness.
Use the tiles to open network,
Bluetooth, or sound details and to turn Do Not Disturb or Battery saver on and
off. The buttons at the bottom open more audio and media controls,
Settings, and Power. Use **Tab** or the arrow keys to move between controls,
**Left** and **Right** to adjust a focused slider, and **Enter** to choose. Use **Super+Space** to
search installed apps and jump to Settings categories such as Sound or Display.
Use arrow keys to select a result, **Enter** to open it, and **Esc** to close search.
Open **Task Manager** from app search or with **Ctrl+Shift+Esc** to see live CPU
and memory use, search or sort processes, and end processes owned by your account.
Settings opens as a single window; opening it again from search, the taskbar, or
Quick settings brings that window forward on the requested page. Settings save
as soon as you change them.
**Appearance** starts with six themes. Pick a card to preview the desktop,
lock screen and always-on display. Choose **Apply** to use it or **Undo** to
restore the previous look. **My theme** saves your current colors, wallpapers
and clock. Customize the palette, wallpaper and glass below the gallery.
**Advanced** includes automatic color mode and theme import and export.

**Display → Desktop scale** defaults to 125% for the taskbar, panels and
Vantage app text. Choose 100–200% and confirm within 15 seconds to keep a
change. Settings suggests a scale when the display reports its physical size.
**Accessibility** adjusts text size separately and offers
reduced transparency and motion. Reopen Files to refresh its size and palette.
**Desktop Controls → Pointer speed** adjusts relative mouse and touchpad motion.
Choose 100% for the original libinput speed.
**Date & Time → Battery pill** places charge information to the left or right
of the clock or hides it. **Lock Screen** has a separate battery switch for
the lock screen and always-on display.
**Sound** adjusts volume, mute, and the default output
device directly, with **Advanced mixer** for input devices and per-app volume.
**Display** adjusts the screen backlight where Linux exposes one, or dims the
picture in software otherwise, and previews other screen modes in a native session.
**Network** turns Wi-Fi on and off and joins open and password-protected
networks, with saved networks you can connect, disconnect, or forget.
**Bluetooth** pairs devices that need no PIN, connects, disconnects, and forgets
them; Bluetooth Manager handles devices that ask for a code.
**Power** shows battery charge, switches Battery Saver, and sets automatic lock.
**About** lists the Vantage, Debian, and hardware details.
The top panel reports battery and USB storage status when available.

In a native Vantage session, laptop media keys control speaker volume and mute,
microphone mute, display brightness, keyboard backlight, and playback when Linux
exposes the corresponding keys and devices. Use the laptop's Fn or Fn Lock mode
to select the printed shortcut functions.
Hold a volume or brightness key to adjust the level continuously. A small panel
above the taskbar shows the level or mute state and fades after you stop.
Without a hardware backlight, the brightness keys adjust desktop dimming.
The native session uses the keyboard layout chosen during installation, from
`/etc/default/keyboard`. Touchpads use tap-to-click, natural scrolling, and
disable-while-typing when the device supports them.

Open **Quick settings → Power** to lock, log out, or shut down. **F9** and **Super+L**
also lock the session. Native startup requires a local password and the installed Vantage PAM configuration, and starts at the authenticated lock screen. After 30 seconds on startup (three seconds after a normal lock or ambient wake), the wallpaper dims. While the always-on display is active, press a key or
left double-click to wake it to the lock screen. The wake key is
consumed. Enter the password after the field appears. Vantage verifies the password with Debian PAM. Set a Debian
password before locking an account configured for automatic login. In
**Settings → Lock Screen**, choose full-screen wallpaper, clock only, or off.
**Shut down** prompts for confirmation.
**Alt+F4** closes the focused app. With three fingers, swipe sideways
to switch workspaces, up to open overview, or down to close it. Outside
overview, swiping down hides or restores the current workspace's windows.
Spread or pinch three fingers to open or close overview. Adjust these gestures
in **Settings → Desktop Controls**. Physical touchpad gesture support depends on the input backend.

## Install the boot splash

Run this from the source tree to install Vantage's Plymouth theme on Debian
with GRUB. It adds a GRUB configuration snippet and updates the initramfs.

```sh
sudo apt install plymouth plymouth-themes
sudo sh session/plymouth/install.sh --enable-grub-splash
```

The graphical splash shows the Vantage wordmark and the local time once the
system disk is mounted. Use **Esc** during the splash to view boot messages.
If your bootloader already passes `splash` and suppresses routine console
output, omit `--enable-grub-splash`.
The splash wordmark is rendered with Debian's Inter face in bold. To regenerate
it after updating the artwork, run
`target/release/vantage --render-boot-wordmark session/plymouth/vantage/wordmark.png`.

## Run from a local terminal

Log in as a regular user at a local Linux virtual terminal and run:

```sh
./target/release/vantage --tty
```

The session uses libseat to access graphics and input devices on the
active seat. It checks the primary GPU first, then other GPUs on the seat,
and selects one connected output. Vantage tries the output's preferred mode
first, then other modes by resolution and refresh rate, and falls back if the
driver cannot activate a mode. To prefer a particular startup resolution,
set `VANTAGE_DISPLAY_SIZE=1920x1080` in the session environment. Vantage
reports when it cannot use the requested size and tries the remaining modes.
Changes to this setting take effect at the next session start.

The taskbar and system controls follow the selected desktop scale. On startup Vantage
reports the DRM device, output, renderer, logical CPUs available to the
process, and Wayland socket. The Debian package selects EGL/GLES for a
primary display using the `vmwgfx` driver, including VirtualBox VMSVGA. With VMSVGA 3D
acceleration enabled, the renderer should report `GLES: SVGA3D` and use the
host GPU for the desktop and glass shaders. Set `VANTAGE_RENDERER=vulkan`
or `VANTAGE_RENDERER=gles` to select either packaged renderer explicitly.

A renderer line containing `llvmpipe` indicates software rendering. When
the Vulkan renderer cannot use the display's GPU, it picks another Vulkan
device and copies frames to the display. For a standalone GLES source build,
run `cargo build --release --locked --no-default-features --bins`.

Native mode selects solid shell material on known software renderers by
default. Accelerated SVGA3D retains compositor GLES frost. On systems with
`vmwgfx`, Vantage-launched GTK4 clients use Cairo by default to avoid virtual
GPU rendering defects; an explicit `GSK_RENDERER` overrides this choice.
Set `VANTAGE_GRAPHICS=full` to compare with the configured effects, or
`VANTAGE_GRAPHICS=safe` to force solid material in either backend.

Set `VANTAGE_FRAME_METRICS=1` to report median, P95 and P99 CPU times for
buffer binding, scene drawing, and submission. Native mode also reports DRM
submit-to-callback latency and how many frames took more CPU time than one mode
interval. Native DRM sequence gaps and kernel monotonic page-flip intervals are reported
for continuous animations, excluding idle periods and cancelled submissions.
Unavailable or invalid flip timestamps are reported separately from callback timing. The blur diagnostics count
cache hits, recomputations and Gaussian/downsample passes. Reports group 300
samples, with a final partial group on normal shutdown. Use the same mode and
interaction sequence when comparing profiles. These include kernel page-flip timestamps when available, not direct GPU
execution timings or physical display scanout measurements in a VM.

Full effects use detailed frost and reflections; Balanced reduces blur
resolution and simplifies reflections and grain; Reduced uses solid surfaces.
The blur cache conservatively reuses a complete unchanged single-panel
backdrop and invalidates on client commits, visual changes and lock transitions.

The taskbar raises or restores matching windows across workspaces and shows which
apps are running. Click the focused app to minimize its single window. Repeated clicks cycle multiple matching windows. Hover over a running app to preview its last window on this workspace. Right-click an app
to select a window by title and workspace, cycle windows, or request a new
window (application-dependent). The menu lists up to eight matching windows
when space permits. Use **Start** to pin and unpin apps. Minimize and
restore use a reversible shrink/fade transition unless reduced motion,
fullscreen, or another incompatible transition requires an immediate change.
In the native session, click the bell or press **Super+N** to review
notifications grouped by app label. A dot beside the bell marks unread messages.
Click a banner to open Notifications or its **×** to dismiss the message.
Use **Tab** to move through panel controls. On touchpads that provide
three-finger swipes, hover over the panel and swipe horizontally to change views.
Use **Mute** to suppress banners and **Hide text** to hide notification text
for that app during this session. Do Not Disturb hides banners, and notification history
stays private while locked. App labels are supplied by notification clients.

Open **Notes** from search to create, find, and export offline notes. Notes
autosaves text to the current user's data directory. **Export text** saves a
copy you can open in a text editor. Choose **Delete → Move to Trash** to remove
a note. Restore it in Files and reopen Notes to see it again.

Use **Ctrl+Alt+Esc** to open the logout confirmation, or **Ctrl+Alt+F1–F12**
to switch virtual terminals. Console starts in your home directory and supports
scrollback and **Ctrl+Shift+C** / **Ctrl+Shift+V**. Type `exit` to close
the Console window.

## Run the nested preview

Launch from an existing graphical session:

```sh
./target/release/vantage --nested
```

Starting without an option also opens the nested preview. After rebuilding,
restart the running compositor to load the updated shell. A Wayland
client can use the socket printed by either backend. For example, if
Vantage prints `WAYLAND_DISPLAY=wayland-1`:

```sh
WAYLAND_DISPLAY=wayland-1 weston-terminal
```

Use the VirtualBox guest **Vantage (x86-64)** to test the installed session.
Use the nested preview for shell iteration and the standalone session for
login, input, display and device behavior. The compositor currently drives one
connected monitor.

## Run legacy X11 applications

The native session starts Xwayland when [xwayland-satellite](https://github.com/Supreeeme/xwayland-satellite)
is on its path. Install Debian's `xwayland` and `libxcb-cursor0` packages and
install xwayland-satellite 0.8.3 or a compatible newer version. Log out and
back in after installation. Start X11 apps from Vantage's launcher or Console.

## License

GPL-3.0-only. The Contours wallpaper and wordmark come from Vantage-OS.

## Experimental installation image

See [installer/README.md](installer/README.md) for the Debian Live and package build pipeline. This is experimental and has not passed the installation test gates.

### Native Vulkan compositor (Canary)

Vantage's native DRM/KMS and nested WSI modes use the Vulkan 1.3 renderer.
All six existing Vantage material shaders are compiled to SPIR-V at build
time. The original glass, blur, dock, wallpaper grading and launch shaders
remain in use, including animated wallpapers and the existing user-selected
safe/reduced graphics settings.

Build dependencies include glslc; runtime requires the Vulkan loader
(libvulkan1) and a driver that supports the required device and buffer
extensions. Debian's mesa-vulkan-drivers supplies drivers for supported
Mesa GPUs. GTK and client applications may independently use OpenGL.
The vendored upstream renderer retains its license notices and has a narrow
API patch for Vantage's shader and WSI integration.

Canary migration is not a claim of verified physical-device or visual parity.
The native and nested paths require Linux build and GPU validation.
