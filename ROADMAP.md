# Vantage desktop roadmap

Vantage should feel finished from the moment the VANTAGE wordmark appears at boot to the moment the laptop goes to sleep. The first milestone is a design and motion release with two always-on display (AOD) modes, one continuous wake and unlock sequence, deeper frosted glass, and responsive animation throughout the shell. Everyday laptop and app integration follows in the order people encounter it. Start with the VirtualBox guest named **Vantage (x86-64)**. Use the laptop for the things a VM cannot establish, then widen the hardware matrix.

The product is a complete Debian 13 amd64 desktop experience. Debian supplies the kernel, drivers, package system, login infrastructure, and system services. Vantage supplies the compositor, desktop and lock experience, Settings, visual integration, and eventually an optional preconfigured Debian image. The wordmark, Contours wallpaper, workspace controls, and bottom pill carry forward the Pi 4 visual identity. ColorOS supplies ideas about gesture-driven, interruptible motion and continuity from AOD to lock. Apple's material work supplies ideas about selective refraction, highlights, and translucency on controls. Vantage keeps its own artwork, layout, and interaction design. [Debian 13 release information](https://www.debian.org/releases/trixie/) · [OPPO's ColorOS 16 preview](https://www.oppo.com/in/newsroom/press/oppo-coloros16-first-look-revealed/) · [OPPO on continuous animation](https://www.oppo.com/en/newsroom/stories/oppo-find-x9-series-coloros-16-smooth/) · [Apple's Liquid Glass design session](https://developer.apple.com/videos/play/wwdc2025/219/)

## Contents

- [Delivery order](#delivery-order) and [what exists today](#what-exists-today)
- [Visual identity, motion, lock and AOD](#milestone-1-visual-identity-and-motion)
- [Shell, Settings and apps](#milestone-2-complete-shell-and-appearance)
- [Laptop and hardware integration](#milestone-3-everyday-laptop-functionality)
- [Compatibility, packages and recovery](#milestone-4-app-compatibility-and-distribution)
- [Complete Debian edition](#milestone-5-a-complete-debian-edition)
- [Release tests](#release-test-matrix) and [dependencies](#work-dependencies-and-priorities)

## Delivery order

| Milestone | What someone can try | What makes it ready |
| --- | --- | --- |
| 1. Visual vertical slice | Boot, sign in, open Files and Console, move between windows and workspaces, lock, see either AOD, wake and unlock | The whole loop has coherent transitions, safe authentication, readable surfaces, responsive controls and VM recordings. |
| 2. Shell and appearance | Navigate the dock, launcher, overview, quick controls, notifications and Settings with the same motion and visual language | Real app identities and states, keyboard navigation, accessible fallback modes and usable composition on the laptop and VM. |
| 3. Daily laptop tools | Connect Wi-Fi and Bluetooth, control sound and brightness, use external displays, plug in a drive, close and reopen the lid | Physical hardware passes essential use and recovery tests. Apps behave correctly through sleep and display changes. |
| 4. App compatibility and distribution | Install or update with a Debian package, run common native, X11 and Flatpak apps, share a screen, and return to an earlier build | Clean installs and rollback work, key app scenarios pass, and multiple machines meet the support gates. |
| 5. Complete Debian edition | Boot from USB, explore the full desktop or install it with an installer, then manage the resulting system from the desktop | The image uses the same tested packages and includes a working update and recovery path. |

Packaging and test infrastructure can begin during milestone 1. Fullscreen, popup stacking, input delivery, and the lock boundary also move forward with the animations that depend on them. Work on larger items such as an installer, native app store, and remote desktop can proceed once their foundations are verified.

## What exists today

This is the current local working tree. The repository's published history and the installed VirtualBox build are separate baselines.

| Area | Present today | Work the roadmap builds on |
| --- | --- | --- |
| Login and boot | LightDM session entry, libseat-backed native mode, Winit preview, opt-in Plymouth theme | Repeatable install, greeter polish, session service lifecycle and recovery. See [session/vantage.desktop](session/vantage.desktop) and [src/native.rs](src/native.rs). |
| Shell | Pi 4 wordmark, three workspaces, time and status, app pinning and running indicators, notification banners and an in-memory center | Window cycling, title/workspace context menus and label-based session notification muting are now implemented. Remaining: identity edge cases, persistent notification policy, dock reorder and close actions, accessible overlays and gestural navigation. See [src/shell](src/shell). |
| Motion and effects | Shared transition primitives, app opening and workspace animation, reversible minimize/restore shrink and fade, live overview, Gaussian frost and refraction, safe graphics fallback and CPU frame timing | Finish the animation catalog and geometry-based input, extend single-panel backdrop reuse to regional and multi-panel damage tracking, and validate presentation measurements. See [src/shell/motion.rs](src/shell/motion.rs) and [src/shell/glass.rs](src/shell/glass.rs). |
| Windows | Focus, move, resize, tile, maximize, minimize and restore, Alt+Tab, overview and native xdg fullscreen | Fullscreen edge-case tests, menus and tooltips, transient and modal behavior, activation, sequences across outputs and dock window selection. See [src/wayland/windows.rs](src/wayland/windows.rs). |
| Settings | A single searchable Settings window with Appearance, Display, Sound, Network, Bluetooth, Desktop Controls, Lock Screen, Power, Accessibility, Date & Time, and About. Changes apply immediately and follow edits made elsewhere. Display drives the laptop backlight through logind, Network joins password-protected Wi-Fi, and time zone and automatic time use the Debian system service. | Hardware validation of Wi-Fi joining and Bluetooth pairing, persistent display modes, scaling, keyboard and touchpad input settings, users, default apps, and search inside individual pages. See [src/desktop/settings.rs](src/desktop/settings.rs). |
| Lock and power | Compositor-owned password entry and Debian PAM authentication helper, wallpaper or clock-only AOD | Idle and lid policy, display-off, resume, lock on external sleep and multiple displays. See [src/wayland/lock.rs](src/wayland/lock.rs). |
| Compatibility | xdg-shell, viewporter, file and text clipboard, DMA-BUF, optional Xwayland satellite | Activation, app decorations, popup grabs, primary selection, text input, gaming input, portals and capture. See [src/wayland.rs](src/wayland.rs) and [src/desktop/x11.rs](src/desktop/x11.rs). |
| Hardware | Startup selects one GPU and one connected output at 1× Wayland scale. The session can request a startup resolution. | Live output changes, displays and DPI, capability-aware input and GPU/display recovery. The VM's VMSVGA/software configuration is a useful low-end test. |

### Staging validation (2026-11-28)

Vantage Test, Debian 13 amd64, VirtualBox 7.2.8, VMSVGA 3D enabled:
native GLES reported SVGA3D at 1920x1080 and 60 Hz with Full effects and
the safe-effects fallback inactive. GTK4 clients launched by Vantage used
Cairo to avoid the virtual graphics text/control corruption; the compositor
retained accelerated GLES. The launcher, Console and Settings rendered
correctly. Firefox entered and exited fullscreen with its floating geometry
restored and appeared in the running-app dock. The native notification
service accepted a D-Bus notification and displayed its banner and history.
Offline Cargo build and 29 tests passed, with one unused-import warning.
This is smoke-test evidence, not a complete milestone gate. Animation reversal,
notification privacy/action edge cases, other applications, and the physical
hardware matrix remain open.

Follow-up rendering batch: a conservative single-panel backdrop cache checks
layer identity, geometry, opacity, source, transform, commit and wallpaper state.
Balanced effects reduce blur resolution and simplify reflections and grain.
Native DRM diagnostics count extra sequence intervals during continuous
animations and exclude idle gaps. The offline Debian build completed without
warnings; 30 tests passed. At 1920x1080 with SVGA3D, Files rendered correctly
and two logged batches of 300 blur samples recorded 299 and 300 cache hits
respectively (one recomputation, three Gaussian/downsample passes). This is a
static-backdrop interaction sample, not an FPS or GPU-time benchmark. The
observed sequence sample count was zero, so missed-refresh performance remains
unverified. Multi-panel and region-specific damage reuse remain open.

Follow-up shell batch: Debian offline build and all 32 tests passed without
warnings. The accelerated staging desktop opened a dock context menu, launched
a second Console, listed both windows and restored a minimized window. Three
D-Bus notifications from two app labels appeared grouped by label; toggling
Mute changed both matching entries without changing the other app. Minimize
and restore use reversible shrink/fade tracks; rapid reversal and lock
interaction still require dedicated runtime tests. Dock-to-icon snapshot
flight, close animation, keyboard menu navigation and persistent notification
preferences remain open.

### Staging validation (2026-11-29)

The lock/AOD batch compiled and passed 36 tests in Debian 13 amd64.
An interactive accelerated VM test confirmed that a printable wake key
revealed the lock screen without opening sign-in; the next printable key
opened sign-in with one character retained. No password was submitted.
The AOD clock keeps its layout during its four balanced raster phases:
a 0.75 texture-pixel translation per axis changes once per minute.
This is subtle wear mitigation, not verified physical OLED protection.
The Lock Screen settings include an opt-out OLED pixel shifting preference;
existing and new configurations default to enabled.
Actual per-phase pixel coverage, alternate keyboard layouts, and rapid
reversal remain test items.

The follow-up batch passed 37 tests, adding initial parent-aware transient
placement and work-area clamping. Display-mode confirmation now requires a
successful frame presentation, and the rollback target is retained until the
restore request succeeds. These additions have not yet been runtime-tested;
lost page-flip recovery, modal focus, activation, independent output scanout,
hotplug lock coverage, and fractional scaling remain open.

### Follow-up shell integration (2026-11-29)

The combined offline Debian build passed all 48 tests. One warning remains for
obsolete direct tray actions. Dock preview positions now use independent
150 ms tracks keyed by app ID, and unchanged icons retain their textures.
Minimize/restore uses the matching dock anchor where available. Brightness
and volume sliders preview while dragging and apply on release; hardware
controls use the session-authorized worker. Native DBusMenu parsing is bounded
and the panel supports nested entries, paging, toggle states and stale-request
rejection. Gaussian and frost lookups clamp to texel centers. Interactive tray
exporter tests, exact absolute hardware settings, regional versus full blur
pixel comparison, real touchpad tests and renderer-owned window-close snapshots
remain open. No physical OLED or backlight behavior is established by VM tests.

### 1080p desktop design and performance audit (2026-11-29)

Final source archive built on Debian amd64: 56 tests passed (12 library,
44 binary), one existing warning about unused direct tray actions. The
accelerated Vantage Test VM booted the exact final debug build at 1920x1080.
Settings maximized in dark mode and switched to light Opal and Mist; titlebar
buttons were visually separated, body text increased, and content width was
bounded. Unmaximizing placed Settings at the top-left. Compact navigation
remains unverified: the first attempted resize did not change window width.
Light wallpaper remains warm across light presets. AOD masking is locally
balanced and preserves antialiased alpha; physical display appearance and
burn-in benefit are unverified.

Performance observations, 60 Hz VM, unoptimized debug build, not a matched
A/B benchmark: earlier-session CPU scene draw P99 reached 18.183 ms. The new
session after visual tests and repeated workspace switching showed 300-frame
batches with scene draw P95/P99 of 20.310/27.779, 23.522/32.277, and
13.945/15.599 ms. Whole CPU frame budget overruns were 118, 64 and 10,
respectively. Two blur reports had 11 hits/289 recomputes and 59 hits/241
recomputes out of 300 requests. Continuous-animation DRM sequence samples
were zero; do not infer GPU timing or presentation FPS from these logs.
Prioritize an optimized release build comparison, region/dependency-aware
blur invalidation with reference-image checks, per-stage rendering metrics,
and reliable presentation cadence measurements before changing pacing or
removing the vmwgfx GTK Cairo compatibility path. Keep all prior features.

### Regional blur and motion audit (2026-11-29)

Five read-only GPT-6 Luna Medium reviews completed, covering DRM timing,
workspace/overview animation, blur dependencies, GTK polling and input/dock
motion. Independent regional blur now keys by relevant surface IDs, applied
commit epochs, damage counters, source, transform, geometry, alpha and opaque
regions; nested frosted layers retain conservative global invalidation.
Wallpaper-only backdrops cover the complete reduced texture; client-backed
regions use a 24-texel halo rounded to 32-texel tiles. Cache entries match by
key rather than stack slot. Corrected tile-boundary regression, shortened
near-target workspace reversals, avoided unchanged drag remaps, and added
animation DRM callback interval statistics independent of sequence metadata.
Debian debug build passed all 60 tests (12 library, 48 binary); one existing
unused tray-action warning remains. Regional/full reference-image comparison,
controlled cache-hit benchmarks, optimized release build measurements, true
presentation timestamp integration, overview target stability and GTK polling
refinement remain open. Do not claim improved measured FPS yet.

### Motion and damage rendering follow-up (2026-11-29)

Shared animation retargeting preserves instantaneous velocity using bounded
cubic interpolation, with immediate Reduced Motion behavior. Standalone
timeline tests passed (4/4). Overview retains thumbnail targets during
transitions and preserves the selected window identity when reflowing.
GTK appearance updates now monitor the configuration directory; fallback
polling is slower and inactive Power/Display pages skip periodic reads.
An experimental native cursor-only damage path (VANTAGE_PARTIAL_RENDER=1)
uses a retained cursor-free scene and GBM buffer age to restore the previous
cursor region and draw the new cursor. It discards the cache during animation,
locking and display changes; arbitrary client damage remains full-frame.
Linux build, screenshot comparison, runtime timing validation and release
deployment remain pending.

### Window closing transitions (2026-11-29)

Implemented an initial foreground-window closing transition on actual unmap or
toplevel destruction, not on the close request. A compositor-owned GPU texture
captures only the foremost eligible normal window, bounded to 16 MiB; relevant
surface revisions and geometry govern refreshes, with a 90 ms content refresh
throttle. The snapshot shrinks by 5.5 percent, moves down 12 logical pixels and
fades over 190 ms. Reduced Motion, lock/unlock, fullscreen, overview, workspace
transitions and mode/session changes suppress or discard snapshots. Glass is
approximated with a theme surface rather than retaining other applications in
its backdrop. Background windows and oversized snapshots close immediately.
A closing-pose regression test is written. Formatting and diff checks passed;
combined Linux compilation and visual/lock/rapid-close tests remain pending
because the test VM console stopped updating despite its running state.

### Cursor, launch palette and OLED follow-up (2026-11-29)

The optimized Debian release previously passed 64 tests and both executables
were installed and byte-compared in Vantage Test before a successful desktop
boot. Follow-up source changes enlarge the compositor arrow from 14x18 to
22x28 logical pixels, with a supersampled white fill and dark outline, and
apply active palette surface, raised and accent colors to launch placeholders.
An optional stronger AOD mask alternates complementary diagonal groups,
suppressing approximately half the lit raster pixels while retaining alpha
and fixed coordinates. Existing configurations keep the 25% default. All
four standalone mask tests passed; combined Linux build and visual checks
remain pending. Test VM was powered off and left off.

### AOD and quiet startup refinement (2026-11-29)

The temporary AOD strength shortcuts and indicator have been removed. Enabled
OLED protection now uses a 50% clock mask and the previous 25% date mask.
White glyph edge coverage receives bounded compensation (up to 1.5x, clamped
to full white) after masking. Dark pixels remain dark and panel brightness is
not overridden; matching the previous total luminance is not guaranteed.
Six standalone mask tests passed. Lock-screen inactivity starts the ambient
transition after three seconds; password input retains the longer timeout.
The Plymouth theme uses a flat neutral background and suppresses routine boot
messages. The opt-in GRUB installer backs up Debian's generator before
turning on its existing quiet normal-entry behavior; recovery entries remain
available. Release deployment and boot/AOD visual validation are pending.

### Cursor and notifications visual regression (2026-11-29)

Fixed legacy 14x18 cursor source cropping: the full 44x56 supersampled
white arrow now maps to its 22x28 logical destination, using the shared
clipped texture renderer. Notification center replaces its old glossy
material with a restrained palette surface, increases text size, and uses
2x raster resolution with explicit logical dimensions for both panels and
banners. Empty centers without muted apps use a compact 146-unit height;
notification hit-testing uses the same size policy. A regression test was
added for compact header hit geometry. Formatting and diff checks only;
Linux compilation and visual verification pending (test VM powered off).

### Cursor and boot handoff verification (2026-11-29)

Release build passed 68 tests; both executables were installed and compared
byte-for-byte in Vantage Test. After recovering a frozen VM by reset, the
16x24 compositor-owned white arrow rendered intact over the desktop and
Console. Client-specific visible cursor artwork is overridden; hidden cursor
requests still apply. The VM-specific 1920x1080 kernel video mode and GRUB
handoff settings produced a full-resolution Plymouth splash. GRUB syntax
validation passed and loading Linux/initramfs messages were absent from the
captured normal boot; the GRUB core still displayed its Booting Debian
GNU/Linux message before Plymouth. Complete silent startup remains open.
The resolution override is VM-local, not a fixed resolution for all hardware.

### Startup lock, consistent scale, wallpaper and gestures

Native startup enters the existing PAM locker before the desktop, requiring
configured local password authentication. Startup ambient delay is 30 seconds;
normal lock/wake remains three seconds. Top bar scale increases 15% (47 to
54 physical pixels at 1080p), including hit geometry; built-in GTK text is
12 pt and Settings has a wider navigation and content area. The native white
cursor is enlarged to 20x29 physical pixels, an original Windows-like arrow
rather than a claim of exact Windows artwork or viewer scaling parity.
Light palettes now grade the Opal artwork while preserving luminance.
Three-finger spread opens overview and inward pinch closes it, with a
threshold, cancellation and focus/grab checks. Physical gesture verification
requires a gesture-capable input device; two-finger app gestures are not
reserved by this recognizer. Early legacy BIOS GRUB messages originate before
the generated configuration and need a separate quiet bootloader build or
migration. Do not modify installed boot sectors merely to hide cosmetic text.
Combined release/runtime validation pending.

### Overview palette and visual QA follow-up

Removed fixed navy overview scrim in both direct and frosted rendering paths.
Scrim, selection borders, controls and title labels follow the active theme;
initial switcher layout uses the actual top-bar height. All 72 release tests
passed and the updated compositor was installed and byte-compared in Vantage
Test. Actual 1920x1080 screenshots confirmed light Mist and dark Purple Alt+Tab
appearance and return to the selected window. Six light palette Settings
captures confirmed distinct wallpaper grading in the exposed desktop strip.
Cursor movement-difference captures measured 20x29 pixels, 160 pure-white and
21 pure-black changed pixels on both dark sign-in and light Settings. One
freeze occurred on the preceding build after releasing Alt+Tab; recovery by
reset succeeded, and two switcher trials passed on the updated build. This is
not sufficient to establish that the intermittent freeze is resolved. Early
GRUB text and physical touchpad gesture verification remain open.

### GRUB hidden autoboot verification

The remaining Booting Debian GNU/Linux announcement was caused by menu
style with a zero timeout, not by the kernel. Opt-in splash installation now
selects hidden autoboot with a two-second interruptible timeout. Vantage Test
was backed up, regenerated and syntax-checked with recovery entries retained.
Two reboot sequences (44 and 54 captured frames) did not show the automatic
Booting announcement. A VM-local graphical terminal override also removed
serial-port errors caused by the disabled virtual UART. Both reboots reached
the authenticated lock screen. Earlier BIOS GRUB loading and Welcome to GRUB
messages remain visible; they precede the configured menu. No boot sectors
or bootloader binaries were modified.

## Milestone 1 Visual identity and motion

### Design direction

- **Midnight as the signature theme.** Start with deep navy and near-black ink surfaces, a restrained cool blue rim, clean white primary text, and meaningful amber or red for important system states. Give the top bar and dock enough contrast and surface depth to anchor the wallpaper. Preserve the original VANTAGE stroke geometry.
- **Glass in layers.** Give dock, quick controls, overview menus, launcher, notification popovers and window chrome a visible blurred backdrop. Use localized highlights, specular edges and very slight refraction near rims. Keep file rows, text fields, terminal text, modal prompts, and other dense working surfaces more opaque. Use scrims that adapt to bright, black, and noisy content behind them.
- **Separate light theme.** After Midnight is coherent, build a deliberate brighter palette with near-white panes, cool gray layering, readable dark text, and its own shadows and tint. Check the same surfaces in both themes. Later offer schedule or system appearance, accent and wallpaper selection.
- **One set of visual rules.** Define platform font sizes and spacing, icon sizes, focus rings, shadow/elevation, surface tint, radii, inset edges, title bar controls, and motion timings. Use them in renderer-owned shell surfaces and themed GTK apps. Give active, hover, pressed, focus, selected, disabled, loading and error states visual distinction. Reuse Vantage's existing icon assets and a packaged symbolic icon family where it fits.
- **Readable alternatives from the beginning.** Offer reduced transparency with solid surfaces, high contrast, larger UI text, and reduced motion. Use 4.5:1 text contrast for normal text and 3:1 for large text and indispensable control indicators as design targets on actual composed surfaces. Verify the panel over a white browser, dark terminal, Contours, a high-frequency photograph, and a split bright/dark background. [WCAG 2.2 contrast criteria](https://www.w3.org/TR/WCAG22/)

### Shared motion rules

Extend the existing timeline with time-based transitions that can be interrupted and retargeted from their current pose. Share a monotonic clock and keep independent window and shell animations live together. Track the transition's source and target, so a dock-opened app can return toward its icon, a quick panel can contract toward the status cluster, and an overview card can return to its window. Springy motion fits icon and card transforms. Text, menus, lock prompts, brightness, and other controls use restrained easing. Use 90–140 ms for press and hover feedback, 160–240 ms for overlays, 200–320 ms for app/window choreography, and 220–340 ms as a first range for lock and wake. Tune these ranges after recording the interactions.

Make dragging, swipes and slider motion follow the pointer or fingers immediately. Commit or reverse at release based on distance and velocity. Update hit regions and clipping from the same transform as the renderer. Retarget when a window disappears or a monitor changes. Show useful pending or failure feedback for launches or slow application configure/acknowledge cycles. Treat asynchronous application buffers as arrivals within the animation. Handle slow, late, missing and superseded buffers without stalling input. Keep a stable focus owner throughout. Reduced Motion uses immediate placement or very short opacity changes and disables parallax, expansion overshoot, wallpaper zoom and movement of window thumbnails.

### Animation catalog

| Surface | Motion to implement | Interaction to verify |
| --- | --- | --- |
| Plymouth and greeter | Wordmark and local time on an ordinary boot, with the greeter aligned to Plymouth | Boot and login recover on fallback graphics and have an accessible password prompt. Splash can be skipped for boot detail. |
| First desktop frame | Wallpaper, bar and pill settle into place without delaying keyboard or clicks | The user can open Console as soon as the scene is usable. Relogin uses the same animation and timing. |
| Desktop to lock | Close interactive overlays, switch the security boundary, then ease into the lock wallpaper and clock | First secure scanout and input isolation precede animation and privacy-sensitive state is absent everywhere. |
| Lock to AOD | Clock and date simplify into either wallpaper or clock-only mode. Highlights fade to their low-brightness values. | A rapid lock/wake or a scheduled display-off never leaves an intermediate state. |
| AOD to lock | Preserve clock position and blend the backdrop as keyboard/pointer wakes the lock UI | Wake input is handled by the lock experience, and events never reach the desktop. |
| Auth and unlock | Field focus, discreet wrong-password feedback, successful unlock restores prior workspace and focus | Password entry, cancel, failure, suspend and monitor changes keep input and content protected. |
| Dock hover and press | Small lift, lit rim and immediate press. Keep click targets stable during hover. | Moving quickly across icons, keyboard focus, long click and right click work at 1× and fractional scale. |
| App launch and restore | Expand from the matching dock or launcher icon into the first app buffer. Signal loading briefly when needed. | A fast app, slow app, duplicate activation and failed app produce the right feedback and never leave a stuck tile. |
| Minimize and close | Minimize returns a visual snapshot to the app icon. Close uses shorter fade or shrink with a bounded snapshot lifetime. | Restore mid-transition, app crash, close with unsaved-work dialog, and instant Reduced Motion all work. |
| Resize, tile and maximize | Live edge or corner resize, edge preview, guided tile and maximize, anchored restore | Pointer stays on the grabbed edge. Reversing or resizing a second window feels direct. Work areas and minimum sizes are preserved. |
| Fullscreen | Fade shell chrome as the client enters fullscreen. Restore it and the prior geometry when the client exits. | Browser video, presentations and games with cursor behavior. Toggling during animation repairs focus and layout. |
| Alt+Tab | Live previews enter quickly, selection follows keyboard repeat, release lands on target | Cancel restores original app. Minimized, closed and urgent windows resolve predictably. |
| Overview | Live windows morph into cards. Layout smoothly reflows on open, close and move. | Escape reverses, selecting during animation works, thumbnail click geometry follows the card, hidden content stays protected on lock. |
| Workspace switch | Separate wallpaper and window layers slightly. A touchpad swipe controls progress and reversal. | Fast switch, canceled swipe, keyboard switch, and switching with a window held all reach one coherent state. |
| Launcher and search | Grow from VANTAGE or keyboard anchor. Filtered rows reflow with selection retained. | Typing, backspacing, opening, and closing during entry never drop input. Empty and unavailable cases are legible. |
| Quick Settings | Expand from status area. Tiles react immediately, nested pages slide or crossfade. | Wi-Fi or audio changing while panel moves updates without replacing keyboard focus. |
| Popovers, menus and tooltips | Anchor reveals and short fades, with room at screen edges and no clipped hit targets | System and app menus take priority correctly. Dismiss on outside click or Escape returns focus to the right owner. |
| Notifications | Stack from near the clock, collapse by group, expand and dismiss, preserve a stable center | Rapid bursts are throttled and reflow correctly. Do Not Disturb and lock privacy take effect immediately. |
| Sound, media and brightness OSD | Show a short live bar, mic mute or track artwork. Replace an active OSD on repeated presses. | Key repeats update one overlay. Overlay times out and respects reduced motion, fullscreen and lock policy. |
| Files, Console and Settings | Animate section, tab and dialog transitions sparingly. Update sliders, focus and transfer progress promptly. | A File Manager view stays a row-based workspace. Sort, copy, keyboard focus and text scrolling remain responsive. |
| Sleep, wake and power menu | Ease down shell brightness when practical. Blend the visible lock scene up from display wake. | Timeout, unplug or OS sleep cancels cosmetic movement and enters the intended power state. |

### Always-on display and lock experience

**Classic AOD.** A black or near-black scene with time, date and optional battery/charging indication. Use a choice of two readable clocks at first. The clock updates on its display precision, typically once a minute with seconds disabled. Keep content away from output edges, with subtle periodic repositioning useful on OLED and optional on other outputs. When the panel is really off, draw nothing and let normal wake restore the lock view.

**Wallpaper AOD.** A darkened full-screen version of the current wallpaper, an adaptive scrim, and a restrained accent. At wake, preserve the common clock and wallpaper coordinates, reveal the details of the lock view and bring in the password field on request. Precompute or cache the static wallpaper treatment. Idle wallpaper AOD uses damage-based updates. A short wake transition can use animated depth after the screen is active. Place a digital clock and small date over dim Contours, add a charging accent, and hold the clock in place as the credential prompt takes focus. Play one short charging animation when AC is connected.

**Settings and power.** Provide Off, Classic, and Wallpaper, with an on-AC option, timeout, optional clock style and 12/24-hour format. Propose AOD Off until opted in, with **on AC only** preselected on laptops when enabled. Support manual preview on the running desktop using design samples. On battery, default to normal display-off after the idle lock interval and allow explicit overrides. Docking, unplugging, low battery, media inhibitors, external sleep, lid close and resume all go through the same decision model. A black image still draws panel power on a typical LCD, so record measured laptop cost before offering longer defaults. Honor display-off and actual sleep. HDMI/DisplayPort screens can default off while the internal display shows AOD.

**Security boundary.** Model desktop, lock requested, safe opaque frame, lock UI, AOD, display-off and suspended as related states with clear allowed transitions. Compositor-owned visuals can draw wallpaper and sanitized clock/battery data. The compositor takes password input while normal Wayland surfaces are unfocused. A separate helper verifies it with Debian PAM over a private pipe. Preload trusted lock/AOD assets. Use trusted wallpaper and graphics as the lock transition's only visual sources. The compositor must stop capture delivery before lock content appears and leave every screen covered while a locker starts, crashes, or an output attaches. Lock acknowledgement waits for the secure frame on every participating output or a safely disabled output. Ending lock requires authenticated unlock or deliberate recovery through an authorized greeter/logout path. Suppress private titles, wallpaper previews from arbitrary apps, notifications, camera thumbnails, media metadata and user files from AOD by default.

**Wake interaction.** Keep pointer motion quiet while dimmed, and consider a separate touchpad wake preference after physical testing. While AOD is active, the first key press or a left double-click wakes the lock screen and reveals an empty password field. A held wake key must not add repeats to the password. A single click and pointer movement leave AOD active. Cover first password keystroke, wrong password, retry, caps lock, keyboard layout, screen off, hotplug and lid transitions. Add a clear accessible indication for users who cannot see the current mode. Preview mode offers a way out when the test user has a locked Debian password, and actual lock uses valid PAM authentication and documented account setup.

**AOD acceptance.** Both styles run for 30 minutes in the VM with no continuous repaint when settled, wake from keyboard and mouse, load after reboot, and survive ten lock/unlock cycles. On the laptop, record measured idle, AOD and display-off power on AC and battery, including whether the display's actual mode or brightness changes. Test suspend triggered by the menu, by logind and by lid close. Record blur-on and blur-off motion separately. Add a test window with a conspicuous private pattern and assert it is absent from AOD, outputs attached after lock, and capture streams once lock begins. Wrong password, killed locker, missing locker, resume without cursor, and two displays each need a recovery test. [Debian 13 logind API](https://manpages.debian.org/trixie/systemd/org.freedesktop.login1.5.en.html)

### Rendering and responsiveness

- Measure frame build time, submit time and missed frames for the appearance slice first. Record median and P95/P99 timings and expose selected backend, modes, FPS and effect costs in diagnostics. Use monotonic time and DRM presentation where available.
- Scope damage for moving windows, popovers and cursor, including the areas a blur kernel depends on. Cache static wallpaper, mask, shadow and typography textures per scale. Reuse shared or region-based blur work when the backdrop and quality match. Keep GPU objects owned by the compositor/render path.
- Offer Full, Balanced and Reduced effect presets. Full uses richer multi-pass frost and highlights. Balanced uses downsampled blur and fewer high-cost regions. Reduced uses strong tints, static depth and simplified shadows with motion retained where affordable. Set a reasonable starting preset from measured behavior or renderer capability, keep manual selection, and avoid changing quality visibly mid-transition. Accessibility modes override visual effects.
- Run D-Bus calls, thumbnail decoding, image processing and package/app indexing off the compositor's critical path. Bound queues, coalesce repetitive events, and discard stale work when UI closes. Keep ordering for focus, surface commits, modesets and authentication. Evaluate a separate render thread only if profiling justifies it and tests cover context ownership, fencing and shutdown. Measure compositor parallelism using a profile of concurrent work and frame timings. LLVMpipe already uses CPU threading within its renderer. [Mesa LLVMpipe documentation](https://docs.mesa3d.org/drivers/llvmpipe.html)
- For initial tuning, frame budget is 16.7 ms at 60 Hz and 8.3 ms at 120 Hz, including backend work. Establish baselines on the actual VM and laptop. A proposed gate is P95 frame preparation within 70% of the refresh budget on the supported default preset during repeated window/overview transitions and <1% missed presentation intervals in the agreed sequence. Record P99, capture overhead and dropped frames even where softer targets are used. During settled AOD and idle desktop, check for event-driven updates and verify that 30-minute idle memory does not climb. Publish hardware-specific results.

### First implementation batches

1. Capture the current boot, wake, Console launch, Files, overview and quick panel. Use Vantage Test at 1920×1080 for local iteration and the named release VM for the milestone recording. Record the build, renderer and active mode alongside measurements with Full and Reduced effects. Measure the same interaction sequence in both presets so the results are comparable.
2. Add shared colors, typography, edges and timing. Land revised Midnight dock, top bar and Quick Settings together with a Reduced Effects control and screenshot pairs. Add visual regression fixtures with deterministic wallpaper and clock.
3. Add the shared animator and geometry-based hit testing. Port existing launch and overview effects first, then deliver minimize/restore, tile/maximize, launcher and panel reveal. Exercise rapid reversal and concurrent animations. Fix missing fullscreen and popup handling while touching these paths.
4. Build two static AOD previews and the clock/wallpaper unlock handoff in a sample or preview mode. Hook the real modes to the fail-closed lock compositor once state and power tests pass. Add shared Appearance, Lock Screen and Power controls.
5. Use the Vantage wordmark and local time on normal Plymouth boots. Check how the splash hands off to the greeter and the first desktop frame, and match asset placement across those stages. Keep safe greeter fallback, boot messages and any OS/disk-password flow functional. Publish a complete boot-to-unlock recording and separate Classic and Wallpaper AOD recordings.
6. Deploy the visual slice to the known test VM, capture comparisons on bright and dark backdrops and software rendering, then arrange native testing of the laptop with the package and recovery session. Gate the following milestone on safe lock, controllable performance and usable keyboard input.


## Milestone 2 Complete shell and appearance

### Windows, workspaces and touchpad

1. **Window protocol correctness.** Handle xdg fullscreen and unfullscreen, window menu, popup grabs and input serial validation, nested popup placement with work-area constraints, transient stacking, dialog focus, parent-window teardown, resize cancellation and compositor- versus client-side decoration negotiation. Start tests in Firefox, Thunar and GTK Settings, then add a Qt app and an X11 app. Fullscreen restores the previous maximized, tiled or floating state and hides shell surfaces on the correct output. A menu can close on click-away or Escape without swallowing the next click.
2. **Activation and app identity.** Resolve Wayland app IDs, X11 WM_CLASS and installed desktop IDs, with a controlled fallback for missing metadata. Support xdg-activation and appropriate startup feedback. Keyboard focus follows explicit action, such as a valid launch or switching window. Background requests may mark an app as needing attention. Test launched versus already running apps, child dialogs, text input while an app starts, open-file links and an app whose first window appears on another workspace.
3. **Dock behavior.** Support active and inactive indicators, attention, minimized and running states, multiple windows per app, pin/unpin, drag reorder, context menus, open new, close, and placement on primary or all displays. Persist pinned desktop IDs and order. Show removable device or Downloads shortcuts only if enabled. Keep direct keyboard action for every gesture. Context menus and badges share the same glass and input behavior as other panels.
4. **Workspaces and overview.** Keep the familiar three workspaces as the default, add names and optional count, and give each a last-focused window. Add Super plus number to switch, Super+Shift plus number to move, and a move menu and overview drag. Use stable labels and meaningful empty states. Overview provides view-all and per-workspace navigation, robust timing on thumbnail close, keyboard shortcuts and move across displays. Live snapshots have a bounded memory/lifetime policy.
5. **Touchpad and touchscreen.** Add configurable three-finger workspace swipes, an overview gesture chosen after conflict testing, and hold/drag interactions. Libinput supplies calibrated device events. Decide which app input stays available during shell gestures, and keep standard scrolling, pinch-to-zoom and tap-to-click usable. Test slow, fast, reversed and diagonal gestures, adding a finger mid-swipe, hotplug and target removal. Touchscreen taps should work on lock, shell and apps where supported. [libinput documentation](https://wayland.freedesktop.org/libinput/doc/latest/)
6. **Window rules and layout.** After base behavior is stable, introduce per-app placement and workspace rules, split ratios, quarter snapping and move to display. Preserve visible work on output removal. Treat session reopen as opt-in and limited to apps that can reopen safely. Support staged placement for eligible apps.

### Launcher, status, notifications and calendar

- **Launcher and running apps.** Use desktop files and actions with categories, keyword matching, icon and label lookup, history controls, proper URI launch, and keyboard selection. Add optional search providers later for Settings, open windows and local files. Separate recent usage from indexed personal file search and allow both to be turned off. Support Latin and non-Latin locale text through the same Unicode/full-size layout path before committing a translation set. [XDG Desktop Entry Specification](https://specifications.freedesktop.org/desktop-entry/latest/)
- **Quick Settings.** Build fast tiles for network, Bluetooth and audio, brightness and volume sliders, battery state, Do Not Disturb, a small media row, and a precise power submenu. Distinguish connected, connecting, off, unavailable, permission required, and error. Pinning or rearranging quick controls can follow. The clock leads to calendar and alerts. Match the icon tooltips and labels to larger Settings pages so a user can go straight to the relevant control.
- **Notifications.** Implement the D-Bus notification interface with action, replace, close and expiration behavior. Stack banners, group by app, limit bursts, add history, DND, per-app controls and separate safe lock behavior. Keep a capped in-memory history initially, with persistence opt-in and a clear history action. Marshal labels and images safely, avoid leaking payloads in logs, and offer private default behavior across sessions and shared screens. Test browser, terminal and network service notices before wiring notifications for every adapter. [Desktop Notifications Specification](https://specifications.freedesktop.org/notification/latest/)
- **Status tray and calendar.** Implement a supported StatusNotifier host, overflow menu, app menu handling, icon changes and vanished app cleanup. Include calendar grid, date formatting, week-start option and navigation by keyboard. Calendar account and sync integration can arrive through an optional supported provider while keeping a local month view available. Add media controls based on MPRIS for active players with correct behavior when the player vanishes. [StatusNotifier Item Specification](https://specifications.freedesktop.org/status-notifier-item/latest/)
- **Desktop comfort.** Revisit icon tooltips, preferred output for notifications, optional auto-hide, focus mode and quiet hours, wallpaper crops and fit, battery warnings, and onboarding after every control has a maintained source of truth. Add distinct hovers and actionable states instead of decorative status text.

### Settings and accessibility

Build one searchable Settings application with keyboard navigation, a stable sidebar and remembered subpage. Keep advanced detail out of quick controls. Version settings and migrate the current brightness key into an atomic persistence model usable by compositor, settings app and session helpers. Expose changes using asynchronous notifications and a consistent pending, applied, failed or reverted state. Preserve custom keymaps and user config across upgrades. Keep factory reset scoped to the selected page and preview complex changes.

| Page | First controls | Follow-up |
| --- | --- | --- |
| Appearance | Theme, wallpaper, effects preset, transparency and motion | Accent, dynamic wallpaper scheduling, per-monitor wallpaper, distinct light theme, night color. |
| Lock Screen and AOD | Off, Classic, Wallpaper, clock choice, AC policy and preview | Per-display rules and better battery estimates on tested laptops. |
| Network | Wi-Fi enable, security-aware connect, saved profiles, Ethernet state | VPN, hotspot, captive portal, enterprise networks through appropriate system UI. |
| Bluetooth | Adapter enable, device list, connect, pair, forget | Confirm passkey, speaker profiles, per-device reconnection and clear pairing prompts. |
| Sound and Media | Master volume, mute, input/output, mic test and OSD | Per-app mixer, device profiles, notification sounds, hotplug recovery. |
| Displays | Arrangement, primary, mode, refresh, scale, rotation, apply and confirm | Mirror, saved dock layouts, night color, supported color-profile controls. |
| Power | Lid/idle/AOD/sleep policy, battery, display timeout and real brightness | Power profiles, critical actions, hibernate only where configured and validated. |
| Input | Layout, repeat, speed, natural scroll, touchpad taps, media and brightness keys | Remappable shortcuts, gesture preferences, tablets and accessibility keys. |
| Apps and Defaults | Browser, Files and other default handlers, startup entries | App permissions, settings links, background activity and sandbox controls. |
| Notifications and Privacy | DND, banners, history, lock privacy, capture/share state | Per-app policies, quiet hours and onboarding defaults. |
| Accessibility | Reduced motion, reduce transparency, high contrast, scale, larger cursor | Magnifier, sticky/slow/bounce keys, screen reader, on-screen keyboard and speech behavior. |
| About and Recovery | Build, Debian version, runtime renderer, help and safe mode | User-reviewed diagnostics export and update details. |

Cairo-painted regions in the dock, clock and quick panel need proper keyboard focus, labels, actions and AT-SPI semantics. Evaluate trusted toolkit-owned controls for interactive menus and Settings, with compositor-owned animations under the same focus model. Provide a visible focus ring, semantic roles and accessible handling of sliders, app titles and status notices. Verify all core loops with keyboard only, then with Orca and enlarged display/text settings. Include long translated strings, RTL layout, compose/dead keys, non-Latin search, and login/lock input states. [GTK 4 accessibility documentation](https://docs.gtk.org/gtk4/section-accessibility.html)

### Files, Console and bundled applications

- Keep Thunar's details layout with modern Desktop/Trash icons, path and breadcrumbs, sortable rows, selection, tabs, search and bookmarks. Use themeable chrome, readable file rows, and a shared Vantage palette. Add a registered Files desktop entry and work with the session's app IDs and MIME/default handlers.
- Verify native Vantage Files with the ordinary session bus and stable user settings, including existing GTK bookmarks and Thunar settings. The current private bus and temporary profile are useful for the nested preview. Native should support standard GVfs mounts and show-in-folder behavior. Test opening Downloads from a browser, file URIs, UTF-8 names, custom XDG user directories, copy/move, replace dialog, transfer cancellation, Trash restore, sorting, and permissions.
- Coordinate UDisks/GVfs volume notifications, removable media and eject feedback with Files. Test files currently in use, unplug during mount, unsupported filesystems, unlock encrypted removable media via supported dialogs, failed mounts and drive recovery. Follow with network locations and archives through existing helpers. [UDisks2 API](https://storaged.org/doc/udisks2-api/latest/) · [MIME Applications Specification](https://specifications.freedesktop.org/mime-apps/latest/)
- Keep VTE Console, functional keyboard, PTY and copy/paste. Add tabs, search, zoom, profile defaults, clickable links and open terminal from a folder. Test interactive shell, pressing keys during launch, interactive password prompts, long output, resizing, tabs and accidental close with jobs still running. Scope shell integration and remote sessions to established terminal behavior.
- Pick a coherent use-tested set of browser, editor, image and PDF viewer, archive utility and media player. Start with standard Debian packages and user-selectable defaults. Add printing, scanning, backup and accessibility tooling as people need them. Theme Vantage and its bundled applications. Let third-party apps respect their toolkit and selected preferences.

**Milestone 2 gate.** Complete a 20-minute session using the GUI for routine interaction. Navigate Settings by keyboard, change theme and motion, launch and pin an app, open its second window, switch and move windows, sort or Trash files, find notifications, lock and unlock. Record Midnight and reduced transparency at VM 1280×800 and 1920×1080, and record the native laptop at its actual scale. Document support for tested GTK, Qt and X11 cases.

## Milestone 3 Everyday laptop functionality

### System integration

| Service | First user-visible outcome | Failure and verification |
| --- | --- | --- |
| NetworkManager | Popover shows Ethernet/Wi-Fi and active profile. GUI can join, reconnect and forget a network, and requests secrets through supported agents/keyring. | Wrong password, no radio, link loss, daemon restart, captive network, manual IP through advanced UI and safe permissions. [NetworkManager D-Bus API](https://networkmanager.dev/docs/api/latest/spec.html) |
| BlueZ | Adapter state, scan, pair/confirm, connect/disconnect and remove. Headset appears as a sound route. | Unavailable adapter, rfkill, canceled pairing, stale scan, profile swap and reconnect after resume. [BlueZ interfaces](https://bluez.readthedocs.io/en/latest/) |
| PipeWire/WirePlumber | Shared quick controls and Settings, input/output, mute and device changes. Hardware media and mic keys update the same model. | Actual sound in and out on laptop, headset profile, volume changes by another app, device removal and service restart. [WirePlumber](https://pipewire.pages.freedesktop.org/wireplumber/) |
| UPower and logind | Battery, charging, estimated time, lid and idle policies, supported power profiles, real laptop brightness. | AC/battery transition, no batteries, critical state, suspend from outside Vantage, audio/brightness buttons and docked lid behavior. [UPower reference](https://upower.freedesktop.org/docs/) · [Debian logind API](https://manpages.debian.org/trixie/systemd/org.freedesktop.login1.5.en.html) |
| UDisks2/GVfs | Mount, unlock, show in Files and eject with feedback. | Disk busy, failed unlock, canceled authentication, read-only USB media and unplug during transfers. [UDisks2 API](https://storaged.org/doc/udisks2-api/latest/) |

Debounce rapid control writes and use service events as the source of truth for both quick controls and settings. Give user-invoked commands deadlines, cancellation, clear error states, and supported advanced dialogs. Start with existing helpers where they work and replace a helper when the native path reaches parity. Remove raw status polling for each domain after its replacement behaves through a daemon restart. Use a working polkit agent whose prompt can be tested on Wayland. Support permission denial and cancellation for Wi-Fi, devices and system settings. Use existing authority boundaries for passwords, secrets and privileged actions.

### Power and login life cycle

- Subscribe to the local logind session's lock and sleep events. Set the session's locked hint after the secure scanout barrier. Arm the delay inhibitor early and release it on a secure frame or policy-defined safe timeout. Reestablish it after resume. Check seat changes, crash behavior and the wake key path. Login greeter and authenticated lock are distinct surfaces with their own recovery. [Debian logind API](https://manpages.debian.org/trixie/systemd/org.freedesktop.login1.5.en.html)
- Inspect idle inhibition for fullscreen video and presentation, plus lock-on-idle, lock-before-sleep and display-off timing. The explicit lock action always works when an app inhibits idle. Provide a media/presentation indication and a controlled way to override idle power behavior.
- Use one policy for suspend, lid close, power button, docked operation and external suspend. Respect logind inhibitors and polkit for restart and shutdown. Add confirm dialogs with the effect of each action, including open apps and pending updates when those signals are available. Offer hibernate after actual configuration and recovery tests.
- Integrate backlight via a supported privileged interface, such as logind SetBrightness when applicable. Detect the relevant internal panel and map controls appropriately, preserving the last safe brightness. Software dim can remain an explicitly labeled display effect for VMs and external outputs. DDC/CI is optional once device diversity and permissions are understood.
- Put Vantage session-lifetime helpers under a scoped user service target after the Wayland socket is ready. Use clear dependencies, ownership, timeouts, cleanup, log scopes and bounded restart. Handle logout from a busy app, cookie cleanup, systemd/D-Bus display environment, other desktop sessions under the same user, expired prompts and user switching. Fatal compositor errors land at a usable greeter or documented recovery path. [Debian systemd user-session targets](https://manpages.debian.org/trixie/systemd/systemd.special.7.en.html) · [XDG Autostart](https://specifications.freedesktop.org/autostart/latest/)

### Displays, graphics and input

1. **Model outputs independently.** Track connector, mode, position, scale, transform, enabled state, work area, scene damage and pending frame. Use stable hardware identities with graceful ambiguity for duplicate displays. Separate KMS discovery and configuration from shell geometry and from wl_output publication. Make seat pause/resume, loss of GPU access and failed submission recoverable when possible.
2. **Hotplug and mode changes.** Subscribe to udev/DRM changes and reconcile configured outputs. Start with hotplug on one GPU and managed device restarts. Introduce per-CRTC scheduling, safe atomic test and commit where available, and a last known good rollback. Confirm risky changes with a countdown, recover on timeout or unplug, and resolve output removal before setting new focus or enabling apps.
3. **Multiple outputs and DPI.** Ship extended and mirrored arrangements, drag to place, primary selection, 1×/2× then fractional scale, high refresh, rotation and saved dock layouts. Validate cursor and popups crossing unlike scale, maximization on each display, apps moving after unplug, fullscreen on the correct output and lock surfaces during hotplug. For fractional scale, use coordinated buffer scaling, viewport and surface geometry and verify all three of GTK, Qt and XWayland.
4. **Input completeness.** XKB layout switching, repeat, compose, multimedia and power keys, focus without mouse, pointer acceleration settings, touchpad tapping and natural scroll, high-resolution wheel data, touch and later tablet tools. Keep layout choices available on the lock screen. Test actual laptop keyboard, external keyboard, touchpad and mouse, device unplug mid-drag, wrong gesture reversal, and lid wake into a secure focus state. Add configurable per-device actions before supporting many exotic devices.
5. **GPU support matrix.** Laptop and VirtualBox first. Expand to Intel and AMD configurations supported by Debian's kernel and Mesa, then NVIDIA and hybrid cases through measured DRM/KMS, DMA-BUF and synchronization compatibility. V3D is Broadcom's renderer on hardware such as Pi 4. For amd64, measure the installed GPU driver and renderer and report VirtualBox with acceleration on and off separately if both can be tested. Start with one render device plus multiple connectors. Only then tackle cross-GPU buffer import, laptop dGPU-only ports and hot-unplug recovery. [Linux DRM/KMS documentation](https://docs.kernel.org/gpu/drm-kms.html) · [Smithay 0.7 native DRM example](https://github.com/Smithay/smithay/blob/v0.7.0/anvil/src/udev.rs) · [Mesa V3D documentation](https://docs.mesa3d.org/drivers/v3d.html)

**Milestone 3 gate.** On physical Debian 13 hardware, run repeated lock, lid and suspend cycles using real credentials. Connect a display at two modes, roll back one mode on timeout, unplug while a window is fullscreen, then repeat while locked. Join Wi-Fi from Settings, confirm a Bluetooth device and real audio where adapters are available, plug in USB while copying, eject, and sign out and back in. A login helper failing or a service restarting should leave the desktop and recovery available.


## Milestone 4 App compatibility and distribution

### Standard desktop behavior

| Order | Capability | First proof |
| --- | --- | --- |
| 1 | xdg-shell fullscreen, popup/transient focus, resize/cancel, activation and decorations | Firefox video, GTK menu, Qt menu, open file in existing app, and return to the previous tile after fullscreen. |
| 2 | Clipboard and drag/drop between sandboxed, native and X11 apps, plus primary selection | Copy text and files in both directions. Test clipboard ownership through close and logout. Explicit clipboard-history feature can be considered later with private-by-default behavior. |
| 3 | Output/logical geometry, viewport, fractional scale and presentation feedback | GTK, Qt and X11 scale behavior and sharpness, timing at 60/120 Hz, dynamic output add/removal. |
| 4 | IME text input and supported input method integration | Compose/dead keys and an IME in Firefox, Console, launcher and app dialogs. Confirm keyboard layout on lock and document the authentication input path. |
| 5 | Relative pointer and pointer constraints, idle inhibitor, shortcut inhibition and tablet/touch as warranted | Native Wayland and X11 games ungrab reliably, fullscreen media doesn't idle unexpectedly, and normal shell shortcuts and lock continue to work. |
| 6 | DMA-BUF feedback, import fallback and tested synchronization paths | Exercise Mesa application rendering, video decode and hardware configurations, explicit sync only where the protocol/driver path is supported. Verify failures degrade safely through software or alternate supported import. |
| 7 | Layer surfaces and foreign toplevel protocol choices as needed by specific integrations | Enable only for tested uses and validate stacking, privilege-sensitive operations, focus and behavior when clients disappear. Select versions jointly with the helper or backend that consumes them. |

Use the Wayland and Smithay protocol definitions for exact capabilities and lifecycle. Add targeted small protocol clients for race-prone features. Check Vantage's reports against registry, X11 and client behavior across each app's lifecycle. [Smithay 0.7 API](https://docs.rs/smithay/0.7.0/smithay/)

### XWayland and third-party applications

- Treat satellite as optional session-scoped infrastructure. Package or document a tested dependency, bind locally, supervise the process with bounded recovery, preserve its per-session authority and verify display/cookie cleanup. Validate relaunch after a helper crash and visible error in the launcher. Record both metadata matching and focus/clipboard with native windows. [Upstream xwayland-satellite release](https://github.com/Supreeeme/xwayland-satellite/releases/tag/v0.8.3)
- Start with Debian Firefox ESR, Thunar, GTK Settings and VTE Console. Add a Qt editor/viewer and LibreOffice, an X11 utility plus an Electron app, Chromium and at least one Flatpak-native app. Include a game and web meeting in extended testing. Review results by versions, native or X11 backend, hardware, and the use case that passed.
- Test opening documents and URLs with MIME defaults, files received via drag/drop, zoom, text selection, multiple windows, menu and print dialogs, app icon/dock state, activation, display relocation and video playback after suspend.
- Defer advanced gaming modes, HDR/VRR, tablets and Remote Desktop until their specific compatibility and privacy prerequisites can be verified. Document individual features as they pass.

### Portals, screenshots and screen sharing

1. **Basic portals.** Package desktop-specific backend selection using supported implementations for FileChooser and other basic portals. Use the expected XDG desktop environment and correct activation environment. Verify FileChooser and OpenURI separately, including Flatpak open/save and permissions, cancellation, default preferences, settings/theme, and recovery after portal restart. Reuse the Debian GTK backend for interfaces it actually exposes. [Portal selection configuration](https://flatpak.github.io/xdg-desktop-portal/docs/portals.conf.html) · [Debian GTK portal package](https://packages.debian.org/trixie/xdg-desktop-portal-gtk)
2. **Screenshot and recorder.** Offer an interactive Print key overlay for region, window and output capture, copy/save, and an optional delay. Provide minimal permission UI for apps invoking capture. Use an opaque indicator in fullscreen as needed. Pause capture selection on compositor lock and confirm that private scene buffers are excluded independently of UI appearance.
3. **ScreenCast.** Choose capture protocol and backend after checking Debian package compatibility, or implement Vantage's portal backend and PipeWire producer. Pick monitor, then window and region as supported. Add approval, cancel, unambiguous active-sharing indication and stop command. Test Firefox and Chromium WebRTC share, Flatpak, multi-output selection, cursor settings, lock, disconnect, unplug, requester exit, paused/missing output, and user stop. Handle capture buffers and timestamps with bounded flow and no blocking of interactive rendering. [XDG Desktop Portal backend guide](https://flatpak.github.io/xdg-desktop-portal/docs/writing-a-new-backend.html) · [ScreenCast API](https://flatpak.github.io/xdg-desktop-portal/docs/doc-org.freedesktop.portal.ScreenCast.html)
4. **Permissions and follow-up.** Centralize local UI for recording and permission indicators. Request only permissions required per operation. Bind consent to request, app identity and selected source. Revocation independently stops access, including when tray or overlay restarts. Add screencast preferences, permission listing and GlobalShortcuts only after their ownership semantics are defined. Remote Desktop is a later isolated feature with its own consent, input control and lock tests.

### Packaging and maintenance

- **Initial package.** Build an amd64 Debian package on a clean Debian 13 base, with Vantage compositor, Console, desktop entries, artwork, configuration and docs. Derive runtime dependencies and separate optional recommendations for tools, XWayland, portal and integrations. Use package-managed system paths and versioned artifacts. Include debug symbols for support, license and asset attribution, and a build manifest. Install package and select Vantage at login with existing session choices visible. [Debian Policy on files](https://www.debian.org/doc/debian-policy/ch-files.html)
- **Migration and upgrades.** Detect the old local test deployment and document a clean transition. In particular, account for '/usr/local/bin' precedence and the old session descriptor. Preserve user settings, allow restore of the previous package and state, and ensure normal remove/purge and reinstall. Keep versioned preferences, last known display config, and safe defaults. Use idempotent scripts with appropriate failure behavior. [Debian maintainer script policy](https://www.debian.org/doc/debian-policy/ch-maintainerscripts.html)
- **Boot assets.** Package Plymouth separately or as an optional integration with explicit activation and a restore path. Keep the user's prior loader and display manager choices. Test plain boot, verbose boot, recovery entries, restart, firmware/boot mode variations and a working disk-encryption prompt on an owned test image. Splash-to-greeter can align palette and asset placement even when an early mode change briefly blanks the screen.
- **First deployment.** Refresh the named VM with the package and scope system integration changes to that test environment. Verify the install on a separate clean VM and on a machine already using another Debian desktop. Use a verified artifact transfer and a known-good snapshot or package. Record what was installed and which logs, screenshots, package versions, and kernel apply.
- **Updates.** Start with signed or checksum-verified artifacts through an authorized release channel. Later, maintain a signed APT repository with key rotation and a rollback window. Use APT and Debian's update mechanisms for system dependencies. Consider a desktop update panel hooked into established privileged package services after CLI installation is reliable. Preserve choice over installing, timing and reboot. [Debian APT signature verification](https://manpages.debian.org/trixie/apt/apt-secure.8.en.html)
- **Recovery.** Add a Safe Graphics session entry with reduced effects, a safe mode and a separate known-good settings path. Document greeter and TTY recovery. Show a direct way to retry a display change or restore the previous session after a known bad configuration. Keep app and personal data through uninstall, downgrade and change of session.
- **Diagnostics and support.** Log version, modes, renderer, seat, pageflip and session lifecycle with useful reasons. Make a user-reviewed diagnostics bundle and standard bug report template. Keep file paths containing usernames, hardware IDs, networks, credential material and notification or capture data out of routine reports. Ask for targeted fresh measurements when needed.
- **Build and release gates.** Debian job runs Rust formatting, strict Clippy, tests, release builds, shell checks, desktop-file validation and package linting. Package and install from clean images, including offline dependency/failure handling where supported. Add bounded nested-session CI smoke tests and native/manual configuration matrix. Keep prior green artifacts available for rollback. Release packages only after review and authorization under the repository rules.

**Milestone 4 gate.** Install under a clean Debian 13 VM without a Rust toolchain. Exercise login, logout, upgrade, reinstall, remove and rollback while another desktop remains selectable. In that build run the browser meeting and one screen share, cancel a Flatpak file chooser, test one GTK, Qt, Electron and X11 app, and verify sent and received text/file drag operations. Repeat must-pass desktop workflows on the laptop and one alternate graphics stack before claiming broad x86-64 support. Publish a tested support matrix for optional features.

## Milestone 5 A complete Debian edition

1. **Install or try live.** Once package management survives upgrades and rollback, produce an optional Debian Live build using those same signed packages and an established Debian installer path. Use clear language about storage and private data. Test USB live sessions, EFI boot on VM and available hardware, install alongside and full disk only in dedicated test disks, disk encryption, offline/network install, language, time zone and user setup. Offer a fallback session and reachable recovery. [Debian Live project](https://www.debian.org/devel/debian-live/)
2. **Welcome and first-run experience.** Display physical/hardware readiness, language and keyboard, themes/effects, animation preference, desktop tour, power and AOD, user-level updates and favorite apps. Respect migrated settings. Allow skip and resume pages. Follow install with everyday task prompts from the launcher or Settings where people can find them again.
3. **System and software center.** Use Debian package operations with normal authorization, plus optional Flatpak catalog if wanted. Start with available updates, changelog, installation, removal, progress, cancellation when possible, and understandable recovery after failure. Offer reboot later. Build software search, screenshots and optional sources after handling accurate identity, provenance, permissions, licensing and offline behavior.
4. **Complete workflows.** Provide tested browser/document/PDF, archive, audio/video, camera, file sync choices, printer/scanner, password/keyring, backup/restore and default app management without preselecting account or online service providers. Print, scan, backup and restore through existing tools initially. Integrate appearance, status and navigation around tested tools.
5. **Maintenance over time.** Document the Debian 13 lifecycle boundary and the independent Vantage update cadence. Offer release notes, supported device matrix and recovery image guidance. Test repeated upgrades from supported prior packages. Verify that critical fixes can be shipped without changing the full image. Consider additional language packs and community documentation after core workflows pass.

**Milestone 5 gate.** Someone can boot the live image, install on an empty test disk, create their account, choose a language, update, set a theme and AOD, install/open common apps, handle USB and networking, lock, sleep and resume, and recover from a failed update or mode change using the documented path. Evidence includes an encrypted install, a physical laptop, a second hardware configuration and clean rollback testing.

## Release test matrix

| Scenario | Where | Required evidence |
| --- | --- | --- |
| AOD and boot demo | Named VM on standard Debian kernel | Recording of Plymouth, greeter, desktop, both AOD styles, normal wake and password prompt, and secure unlock. Verify on clean test user and locked/no-password preview account. |
| Rapid motion | VM software rendering and laptop | Open/close/restore and change workspaces repeatedly while scrubbing a touchpad gesture or clicking. No skipped input, displaced click targets, stale overlay or focus loss. Record frame percentiles and missed intervals. |
| Glass and accessibility | 1280×800, 1920×1080 and native scaled laptop | Midnight/light backed by white/dark/noisy scenes, reduced transparency, reduced motion, high contrast, keyboard focus, font scaling and screen reader checks. |
| App behavior | Native Wayland GTK/Qt, browser, X11, Electron and Flatpak | Popup/menu grabs, pointer and keys, correct app identity, click-to-launch, responsive maximize/resize, fullscreen, clipboard/URI, file picker and new window. |
| Private display states | Laptop with an attached screen and VM where feasible | Wrong password, crashed locker, delay in lock startup, hotplug while locked, sleep/resume, app windows behind lock, denied/terminated screen share and valid PAM recovery. |
| Session resilience | VM and laptop | Switch VT, toggle greeter/session, terminate user helper, restart portal and device service, recover from compositor exit, sign into alternate desktop, re-enter Vantage. |
| Hardware display | Laptop/dock and additional Intel/AMD or other configurations | Modes, refresh, 1×/2×/fractional DPI, HDMI/DP hotplug, display rollback, video playback, crash recovery, hardware versus software rendering evidence. |
| Laptop peripherals | Laptop | Touchpad gestures, keyboard layout, audio playback and mic input, power keys, internal backlight, Wi-Fi, Bluetooth, lid, AC/battery and USB. Run representative cycles under battery as well as AC. |
| Install and package | Clean disposable VM and existing desktop test install | Clean install, conflict/migration, failed transaction, update/reinstall, downgrade, remove/purge, boot theme rollback and recovery. |
| Long session | Laptop with typical browser, Files, Console and media workload | 2–4 hours with sleep/wake, 20 cycles of lock, low-activity/AOD and display changes. No input leaks, unusable displays, growing resources or loss of user settings. Log failures and measured results. |

Automate timing, transition geometry, workspace selection, layout fallback, preferences, lock state, sampled contrast and app protocol client fixtures where practical. Always record rendering and physical power data on hardware appropriate to the claim. Label results as passed, failed, skipped or unavailable for each test environment. A usable snapshot, video, benchmark or repeatable test is paired with the code change for features it can verify.

## Work dependencies and priorities

| Build first | Unlocks |
| --- | --- |
| Shared motion, coordinate transforms and frame metrics | Concurrent window/overlay transitions, gesture reversibility, meaningful performance tuning. |
| Appearance tokens and minimum readable glass | Midnight shell, coherent apps, Daylight palette, user themes, reduced transparency. |
| Secure lock state and output coverage | Real AOD, lock-before-sleep, lid wake and later safe screen sharing. |
| Output model and recoverable atomic configuration | Dual displays, sets of modes, mixed DPI, dock hotplug, per-output display-off and AOD. |
| Popup handling, app identity and activation | Reliable desktop navigation, generalized dock actions, focus-correct app launching and polished window animations. |
| Session helpers and event-driven Settings model | Device status, media/brightness keys, live quick controls, notifications and reliable logout. |
| File entries, native session bus and desktop-specific portal config | Default apps, file chooser, drag/drop, GVfs files and Flatpak compatibility. |
| Clean package upgrade and safe graphics fallback | Native tests, recoverable daily builds, signed updates and optional installable edition. |
| Permission flow, secure capture policy and output events | Browser screen share, recorder, capture indication and later remote input. |

The immediate implementation order is **measure and capture the baseline → finish Midnight glass and animator primitives → land reversible window and shell transitions → preview Classic and Wallpaper AOD → make the real lock, AOD and greeter handoff safe → install and record the complete visual slice on the named VM**. Milestones 2–5 define what it takes to turn that first polished build into the desktop someone can use every day.
