# Vantage experience-first roadmap
Baseline: Canary commit bead6b2. Implementation changes are maintained on the isolated feat/roadmap-phases-6-8 branch, without promotion to Canary. Treat the Git repository and latest CI run as authoritative for tested source state; interactive acceptance remains open.

## Product principle
Build the calm, minimal desktop people would choose to use every day. Do not mark a phase complete because its feature flag exists or because a unit test passed. Each phase closes only when its intended interaction is understandable, reversible where appropriate, visually coherent, performant at target resolutions, accessible to keyboard users, and backed by live evidence.

A complete feature has four independent proofs: code behaves correctly, UI communicates correctly, regression tests exist, and someone has exercised the real experience in a representative Vantage session. Missing any of these means the phase remains open. Never replace real screenshots with polished mockups in acceptance evidence.

## Canonical phase documents in Downloads
- Vantage-Phase-6/EXPERIENCE-PLAN.md — settings, themes, scale, undo, discovery, accessibility.
- Vantage-Phase-7/EXPERIENCE-PLAN.md — Notes, Task Manager, Console, Files, errors and keyboard flows.
- Vantage-Phase-8/EXPERIENCE-PLAN.md — lock/AOD/wake/authentication and privacy.
- Vantage-Phase-9/EXPERIENCE-PLAN.md — measurable interaction performance and actual hardware confidence.
- Vantage-Phase-10/EXPERIENCE-PLAN.md — installation review, signed updating, rollback and recoverability.

## Phase 5 validation debt
Phase 5 is implemented on Canary but must be retested on a current Debian build. At 1280 by 800 and 1920 by 1080, exercise corner/side/top snapping, min/max app constraints, keyboard placement, repeated restore, small/odd work areas, and touchpad swipes with interruption. Capture the preview and actual placement, not just the intended rectangle. Confirm gesture direction, focus, reduced motion, battery saver, and the test app's size bounds. Do not label Phase 5 verified from the old screenshot or the prior partially completed VM run.

## Working order
1. Make Phase 6 interaction structure and previews coherent and verify data persistence. Review dark/light and keyboard evidence before polishing another app.
2. Bring native apps up to the same control, focus and error standard. Complete a full user journey in each before starting cosmetic additions.
3. Verify secure lock/AOD input and authentication before animation refinements or claims about privacy on multiple outputs.
4. Instrument and measure real session performance and supported devices; do not tune based on unrepeatable impressions.
5. Finish installer and updater designs, implement isolated subsystems, and prove the rollback and recovery flow on disposable disks before discussing a release.

## Global acceptance matrix
- Screens: 1280 by 800, 1920 by 1080, plus actual laptop and at least one alternate aspect ratio if available.
- Appearance: dark/light, theme variation, plain/busy wallpaper, effects Full/Balanced/Reduced, reduced transparency, reduced motion.
- Text and input: normal and large text, keyboard only, touchpad, mouse, long labels, non-English text, clear focus, no hidden primary action.
- Reliability: cold start, reopen, restart, cancel, failure, storage unwritable, network absent, process restart, repeated use and rapid input.
- Performance: capture real frame and CPU metrics, identify exact renderer and hardware, never infer GPU behavior from a VM screenshot.
- Changes: before/after screenshots named with commit/renderer/scale; test logs and exit codes attached; state and selection persistence checked.

## Current status, not a release declaration
Phases 1–4 were marked complete in the original user-supplied roadmap but may still need regression checks under the new standard. Phase 5 awaits final current-build interaction proof. Phase 6 and 7 have implementation improvements in the local branch, but still need comprehensive visual and runtime testing. Phase 8 has a targeted Battery Saver fix plus test, not full lock/wake acceptance. Phase 9 lacks new repeatable measurement data. Phase 10 has only a design for updates and rollback, no claim of implementation.

## Commit and promotion discipline
Make one cohesive change per commit, preserve earlier user edits, format first-party Rust, and record the exact test environment. Do not promote unverified changes to Canary solely to make the roadmap appear finished. Keep the validated pipeline and no-force-push rule.


---

# Phase 1 — Desktop foundation experience review
Original phase marked completed. These are new quality gates, not an assertion that current behavior failed.

Review the archived Appearance.png, Desktop.png, Lock.png, and Notes.png images side by side. The standard is a calm, readable shell whose identity survives a different wallpaper, light/dark palette, scale and font setting.

## User flows to re-check
- Boot to a recognizably Vantage desktop. Start, taskbar, clock and system controls remain legible at 1280 by 800 and at the laptop's actual scale.
- Change theme and text size; no label clipping, displaced input hit boxes, or focus loss. Verify the persisted setting after logout and a cold restart.
- Create and delete a note, then recover it from Trash. Confirm no data is deleted permanently as an unadvertised fallback.
- Use virtual-terminal switching and return to desktop repeatedly without duplicate input, freeze or lost keyboard focus. Revisit the historical VT-switch race.
- Change display scale while a third-party app is open and record the actual scaling limitation rather than misrepresenting all clients as fully supported.

## Evidence to retain
Keep the original screenshots, then add dated, current-commit before/after captures under the same named states. Record the renderer and scale. No retrospective "pass" unless tested on the later build.


---

# Phase 2 — Controls and visual behavior experience review
Original phase marked completed. Re-check integration after later features instead of assuming the earlier screenshot guarantees a current pass.

## User flows
- Open dark and light Settings at normal and 150-percent text, and check hierarchy, label wrapping, selected state, toggle feedback, pending/error messages and keyboard navigation.
- Check empty Notes and Task Manager under the same theme. Controls should share a recognizable interaction language but preserve each app's purpose.
- Drag brightness and volume rapidly while changing panels, then reverse direction during the transition. Values and on-screen feedback should stay synchronized.
- Enable Reduce Motion and Battery Saver separately. Feedback must be static or simplified, without stopping the functional control from responding.
- Enable Reduce Transparency and compare control contrast over the original Contours and a brighter wallpaper.
- Close/reopen Settings after a setting change and restart the session to verify persistence.

## Evidence
Existing p2-* captures establish the earlier look. Add real new-build images for keyboard focus, pending/failure state, narrow layout, dark/light and transparent/solid variants, with exact test revision.


---

# Phase 3 — Taskbar and Start user experience review
Original phase marked completed. Keep the archived Desktop, Start, Preview, WindowMenu, TaskbarSettings, ControlCenter and AutoHideStart screenshots.

## User flows
- Open Start, search an app and a Settings page, use arrows/Enter/Escape and launch with keyboard only. Correct icon, name, focus and running state must be preserved.
- Open two windows of the same app; taskbar grouping and previews must match the windows and update after closing, minimizing or switching workspaces.
- Toggle auto-hide and verify taskbar retrieval at the screen edge without covering essential app controls. Repeat with a modal window and full-screen app.
- Change taskbar alignment and size, then restore the previous settings. Layout must remain consistent at 1280 by 800, 1920 by 1080, dark/light and large text.
- Test touchpad and pointer interactions while an animation is unfinished, and check the workspace indicator.
- Verify app/window menu placement and keyboard dismiss behavior when a display scale changes.

## Evidence
Retain actual screenshots and include interaction recordings for launch, auto-hide, a live window preview, and a keyboard-only Start journey. Changes in later phases must not regress this foundation.


---

# Phase 4 — Quick settings and notification experience review
Original phase marked completed. Verify its behavior with later UI, not only its archived screenshots.

## User flows
- Move volume and brightness using keys and sliders. Level indications should match the actual system control, distinguish muted from zero-volume, and indicate a failed hardware operation.
- Show keyboard and microphone feedback only when the supported signal is real. Avoid a false assertion that an unsupported key or device was changed.
- Open Quick settings over a busy and plain wallpaper; readability remains adequate in Full/Balanced/Reduced glass and with reduced transparency.
- Generate multiple test notifications, dismiss one, dismiss a group, open history, and toggle Do Not Disturb. Unread state and history should be consistent after panel switching and session restart as designed.
- Switch between Quick settings and notifications before the previous transition settles, then reverse. No stale frame, stuck panel, hidden focus, or repeated expensive redraw after settling.
- Check motion reduction, battery-saver path and CPU idle after closing the panel.

- Specific archived screenshot finding: QuickSettings.png shows the Volume feedback overlay touching the left edge of the open Quick settings panel while the same volume is already visible inside the panel. Before signing off, test whether redundant slider feedback should be suppressed or placed clear of the panel without hiding keyboard-backlight and microphone feedback.

## Evidence
Keep Brightness, BrightnessUp, DoNotDisturb, Keyboard, Microphone, NotificationBanner, Notifications, QuickSettings and Volume captures. Add recordings of rapid reversals and failure messages from a current build.


---

# Phase 5 — Window management and touchpad gesture acceptance
Status: implemented in Canary bead6b2; final current-build runtime verification pending. The existing TopLeft.png is not sufficient to prove complete snapping behavior.

## Real usage journeys
1. Drag a normal window to left/right edge, top, and all four corners. The preview must match where it lands. Restore floating size without an unexpected jump. Repeat while the taskbar is visible, auto-hidden and at an alternate scale.
2. Snap a window that advertises a minimum size larger than a quarter. Preview the corresponding half when allowed; if even the half cannot fit, do not offer an invalid placement. Check odd-sized work areas and pointer coordinates near corners.
3. From a side-tiled window, use Super+Shift+Up/Down to reach the correct top/bottom quarter. Repeat to return to a half, then side shortcut to restore. Confirm shortcuts work without accidentally selecting overview actions.
4. Use a physical three-finger swipe horizontally, vertically up/down, and pinch/spread. Test overview open, a focused window, a popup, a panel, workspace edge and rapid gesture reversal. Only an intended complete gesture changes state.
5. Turn Reduce Motion and Battery Saver on, then repeat preview and snap. The result should remain immediate and legible without decorative fade. Verify that no animation continues requesting frames after it disappears.

## Visual polish
- Snap outlines use a restrained accent, correct opacity and a clean edge. They never suggest that a target is valid when the window cannot fit.
- Window placement avoids the taskbar; cursor movement never feels like a hit-target mismatch.
- Transition interruption starts from the current visible position without jumping. No flash of hidden desktop content while switching overview/workspace.
- Test 1280 by 800 and 1920 by 1080 with dark/light, normal/large text and a real pointer and touchpad.

## Verification
Run the targeted Rust tests, strict build checks on GLES and Vulkan configurations, then actual keyboard and drag interactions in a current Debian VM. Record screenshot/clip, commit, resolution, scaling, renderer and return values. The prior partial VM run is not a complete pass. Re-test on supported laptop touchpad before hardware claims.


---

# Phase 6 — Personalization and Settings
Status: in progress. This is an experience contract, not a completion certificate.

## Intended experience
A person who opens Settings should understand what can be changed, see the consequences before committing consequential changes, and recover without remembering technical terms. The visual design stays quiet: restrained accent, clear headings, readable content, and no ornamental animation. "Apply" must mean a committed change, "Preview" must mean no persistent change, and "Undo" must be accurate. Direct toggles can save immediately, but they need immediate status and truthful rollback on failure.

## Navigation and information architecture
- Present three mental groups: Personalize (Appearance, Display, Desktop Controls, Lock Screen, Accessibility), Devices (Sound, Network, Bluetooth), and System (Power, Date & Time, About). Groups are headings, not selectable pages. Deep links continue using stable page IDs.
- Search must find user vocabulary, not just internal names: "wallpaper", "theme", "dark", "scale", "resolution", "taskbar", "swipe", "pinch", "battery", "clock", "wifi", "bluetooth". Return understandable category titles and never silently trigger a setting change.
- On compact screens use one predictable category-menu affordance. Keyboard navigation must reach it, search, page controls, and confirmation dialogs without a mouse. Escape returns from a transient overlay rather than discarding saved settings.
- Preserve the selected page and keyboard focus when switching between wide and compact layouts. Avoid scrollbars extending outside the window or control labels colliding with values.

## Preview versus applying
- Six provided themes should show real examples of desktop, lock, and ambient views, with names that match their palettes. The visual selection is distinct from the theme actually applied.
- Theme preview must show the four independent change categories: color palette, desktop wallpaper, lock wallpaper, lock clock. Unchecking a part must visually preserve the current version of that part in the preview.
- Apply changes only the selected parts, preserving text size, pointer speed, transparency preference, Reduce Motion, scale, desktop controls and unrelated settings. Undo restores only the previous applied theme parts and refuses to overwrite any later manual changes.
- The "My theme" preset must be explicitly saved, with a plain success/failure message and persistence across a restart. Test an imported wallpaper that goes missing or becomes unreadable.
- Wallpaper choices show a real crop preview before import; crop and alignment must not silently change after Apply. Unsupported files and write failures must leave the previous wallpaper intact.

## Display, accessibility, and recovery
- "Desktop scale" changes the size of the desktop UI, not the display's pixel resolution. The suggested scale must be tied to the detected display and clearly described as a recommendation, not a fact about every monitor. Third-party clients may scale differently.
- Risky scale/mode changes show current versus proposed values, a legible rollback prompt with a countdown, keyboard-accessible Keep/Revert, and automatic revert if the dialog closes, times out or loses focus. Changing a display while disconnected must not strand the user.
- Explain "Reduce transparency" as using solid backgrounds instead of glass, and "Reduce motion" as turning off decorative transitions and pausing wallpaper motion. Both should take effect across shell and built-in apps, not only Settings.
- Desktop Controls Restore clearly says it affects taskbar, gestures and tile order. Undo stays available until another user modification makes restoring that snapshot ambiguous. Do not silently overwrite edits made after a reset.

## Visual and interaction proof
Capture real screenshots, not mockups, for Appearance and Display at 1280 by 800 and 1920 by 1080, dark and light, 100 and 150 percent scale, plus reduced transparency. At narrow width, show menu open, search results, no-results state, and a modal confirmation without clipped controls. Include keyboard focus screenshots.

## Acceptance journeys
1. Starting from desktop, find theme, preview a named theme, apply two chosen parts, undo, reopen Settings, and prove that the resulting values match persisted settings.
2. Search for taskbar, change alignment, restore defaults, undo, and verify the original alignment survives restarting the desktop. After Restore, modify one setting and verify stale Undo can no longer override it.
3. Change to a difficult scale, let the Keep dialog time out, and prove the prior mode and input focus return without manual intervention.
4. Import a wallpaper, cancel the picker, and confirm no changes; then import a valid image and verify the preview and saved crop.
5. Run every workflow by keyboard only at larger text size and reduced motion.

Do not mark complete until clean Debian builds, actual UI checks, persistence, accessibility, and screenshot comparisons pass. Static code review is not an interaction test.

## Current implementation checkpoint
Settings grouped navigation was added in the isolated feature branch; theme and display explanations and undoable Desktop Controls reset are already locally committed. Still pending are runtime validation, keyboard/accessibility proofs, live screenshots of the updated build, and follow-up polish based on those screenshots.


---

# Phase 7 — Native Application Consistency
Status: in progress. A shared stylesheet is insufficient for acceptance.

## Intended experience
A Vantage app should feel native from the first click, yet preserve a workflow appropriate to its purpose. Consistency means predictable focus, typography, button meaning, empty/error states, keyboard access and saved preferences, not forcing Console into the same layout as Settings. Common controls should come from shared UI tokens and existing GTK patterns. Never replace an app's useful density with giant empty surfaces merely to look modern.

## Core app journeys
### Notes
- Create a note with a visible editor focus. Enter long, multi-line Unicode text, switch notes quickly, close and reopen, and prove no text is missing.
- Saving is automatic and truthful: distinguish "saving", "saved", and a write failure; pending save must finish or be surfaced when switching/closing. File-system errors cannot be presented as success.
- Search matches a note title intuitively; Ctrl+F focuses the search entry, clearing a search restores the list, and "no notes" is distinguishable from "no matches".
- Deletion requires an understandable confirmation, moves to Trash rather than permanently erasing content, and offers recovery instructions. Deleting the active note must leave a stable selection and focus. Missing Trash service must not turn into permanent deletion.
- Try 40-character names, large notes, Unicode and RTL text, and small 1280-by-800 screens.

### Task Manager
- Display CPU, memory, PID, and process name with stable column alignment and readable numeric text. Sampling must not unexpectedly jump selection or scroll position.
- Search by PID or name. Ctrl+F focuses search, and no results show an explicit empty state instead of a silent blank list.
- End Task must name the selected process and make irreversible consequences clear. A privileged or already-exited process gives an accurate error; never show success merely because a button was pressed.
- Expose what sampling represents (CPU percentage period, memory units, update interval) without hiding the useful overview under explanations.
- On restart or missing process data, present a visible but non-disruptive retry/diagnostic state.

### Console
- Opening Console focuses the terminal; arrow keys and control sequences reach the terminal instead of unintended shell shortcuts.
- Clipboard shortcuts, selection, wheel scrolling, monospace rendering, keyboard layout and Unicode are checked in both themes.
- Theme changes must not reset the terminal process or lose scrollback. Failed subprocesses and terminal exit should be visible rather than blank windows.

### Files integration and dialogs
- Launch through Start, taskbar or a file action, and verify one correct app identity/icon, window matching, focus and close/minimize behavior. Do not create duplicate entries for the same app.
- Confirm open/save picker cancellation, permission denied, missing paths, USB removal and long filenames; user data and navigation context stay intact.
- Confirm dialogs for destructive operations use precise verbs, readable details, consistent default/cancel behavior, and safe initial keyboard focus.

## Cross-app design contract
- Use a coherent body hierarchy, symbolic icons, tab order, focus outline, message semantics and control states (idle, pending, success, error, disabled). Use one source of theme tokens rather than per-app color guesses.
- Mouse, keyboard and assistive labels describe the same action. Do not rely solely on accent color to signal success or current selection.
- A narrow app window scrolls or reflows; it never cuts off the primary action or pushes vital text off screen. Longer translations and 150-percent text do not overlap.
- Prefer reduced motion immediately, preserve previous user settings, and do not introduce background refresh when an app is closed.

## Evidence and acceptance
Record five native-app views in dark and light, a keyboard-focus capture for each, an empty or no-match state, and a failure state with private values redacted. Re-test from a clean session rather than relying on persistent process state.
- Create, search, edit, delete and restore a note.
- Track an active process, search for a nonexistent PID, attempt an unauthorized End Task, and prove accurate feedback.
- Open a terminal, copy/paste, change theme and close/reopen.
- Open a file picker and cancel, then open a known file; verify taskbar identity and focus.

## Current implementation checkpoint
Notes and Task Manager gained Ctrl+F focus shortcuts on the isolated feature branch. A centered no-match state has been added to Task Manager for ongoing review. Functional consistency across all apps and live screenshot evidence remain outstanding. No phase is complete until usability acceptance and Debian runtime tests pass.


---

# Phase 8 — Lock Screen and Always-On Display
Status: in progress. Authentication correctness is a hard prerequisite for appearance polish.

## Intended experience
Locking must feel quiet and deliberate. AOD communicates minimal information while keeping the session private; waking clearly transitions to the actual sign-in screen; authenticating returns to exactly the desktop the user left. Animations are short and interruptible. A wallpaper, a bright accent, a different screen shape or a delayed authentication helper must not make the interface confusing or reveal private content.

## States and transitions
1. **Desktop to lock:** prevent further app input and remove interactive overlays before exposing the lock frame. No taskbar previews, notifications, sensitive window thumbnails or clipboard content may be rendered above the privacy boundary.
2. **Lock idle:** position clock, optional date and battery in a readable layout at the supported scale. Show the account and authentication instructions only where necessary. Auto-dim transitions should be smooth without relying on continuous redraw while idle.
3. **AOD:** represent Classic, Wallpaper and Off accurately. Pixel shifting may distribute wear but must never be described as guaranteed burn-in prevention. AOD must not imply unsupported always-on hardware behavior or turn a paused screen into a battery-heavy animation.
4. **Wake:** pointer movement, click, keyboard input and lid resume follow explicit rules. The first key used only to wake the AOD must not be inserted into the password field. Double-click detection should tolerate normal movement yet not open the sign-in UI on unrelated pointer events.
5. **Authentication:** focus the password control, keep error messages readable without disclosing sensitive detail, update Caps Lock state, allow correction, and prevent repeated uncontrolled authentication jobs. Failed, unavailable or stalled authentication needs a recoverable path.
6. **Unlock:** reveal the desktop only after successful authentication; return the previous workspace and appropriate focus. Rapid lock and wake toggles must not flash desktop frames or leave stuck visual states.

## Visual principles
- Keep a recognizable composition between ambient and lock without making the input field compete with the clock.
- Test very wide, 16:9, 16:10 and 4:3 surfaces at 100, 125 and 150 percent scaling; avoid clipped clock/date and battery overlap.
- Test dark and light wallpaper, bright user images, empty battery info, reduced transparency, and both clock styles.
- Reduce Motion and Battery Saver replace decorative transitions with stable state changes. No spurious frame production after transitions settle.
- AOD setting controls must show a live preview distinct from changing actual lock state; background preview interactions never replace real authentication.

## Security and reliability acceptance
- Verify manual lock, startup lock, idle lock, wake from AOD, wrong password, correct password, auth helper failure, fast repeated keystrokes and lid/resume.
- Exercise keyboard-only use, inaccessible mouse, wrong input layout and Caps Lock. The first wake key must not become a password character.
- During every locked state confirm no app/notification image reaches the visible surface. Include a stress test with a video or browser app updating behind the lock.
- A failed authentication service and a compositor crash must leave a workable greeter, secure recovery or documented TTY path, not an exposed session.
- If available, test external-display attach/detach while locked, including the primary output being disconnected. If unsupported, record that limitation rather than claiming multi-screen security.

## Evidence
Capture actual idle-lock, AOD, password entry, error state and return-to-desktop images from the same tested build; pair with test logs for password and lock behavior without exposing credentials. Inspect animations at a low frame rate and confirm the reduced-motion static path.

## Current implementation checkpoint
The local feature branch adjusts lock wake/dim animations to obey Battery Saver as well as Reduce Motion, with a focused policy unit test. Authentication, resume, aspect ratio, actual power usage and privacy boundary acceptance still require interactive guest and hardware verification.


---

# Phase 9 — Performance, Battery and Hardware Confidence
Status: not completed. No fresh performance result is claimed in this plan.

## Intended experience
The desktop should feel consistently responsive rather than occasionally fast. A user should not notice a delay between input and feedback, should not encounter frozen UI after opening a panel, and should not hear the fan speed up during an idle desktop for unnecessary work. Good performance must survive changing wallpaper, resizing, connecting peripherals and running normal applications, not just an empty boot.

## Establish an honest baseline
For each measurement record build SHA, Debian version, kernel, machine or VM identifier, CPU, RAM, graphics driver, renderer (Vulkan, GLES or fallback), monitor count, resolution, refresh, scale, power state, theme, effects level and relevant apps. If the hardware cannot support a path, mark it Unavailable, not Passed.

Collect a cold-start and a warm-start baseline, including:
- Time from logging in to usable taskbar and ready app launch.
- Idle CPU usage, process resident memory, compositor frame submissions, present interval and GPU usage when available, after animations stop.
- Peak and 95th/99th percentile frame time during an action, not just average FPS.
- Input-to-visible-response latency for opening Start, sliding Quick settings, switching workspace, moving/snapping a window, and invoking notifications.
- Peak memory after a cycle of 50 panel opens, 50 overview toggles, 20 wallpaper changes, and repeated app launches.
- Wake-to-interactive and lock-to-AOD timing. Include traces of any missed frame deadline or delayed authentication response.
- Battery impact measured on a capable battery-equipped system, separated from an AC-powered laptop and a VM. Synthetic Battery Saver state is a functional test, not proof of battery-life gains.

## Interaction-level goals
The first visible response to a user input should occur on the next practical render opportunity. Animations should use reversible progress from current state rather than jumping when interrupted. Idle state should not request continuous compositor frames when no content or animation needs to update. Relative benchmark targets must be chosen only after observing real baseline measurements; do not invent a "50 percent faster" claim.

Test representative sequences:
1. Open and close Quick settings twenty times, alternating direction before transitions settle. Confirm no stale panel, scroll or focus state.
2. Drag a window to a corner, cancel, resize it, switch workspaces, then maximize and restore. Confirm the hit targets match the preview at 100/125/150 percent scale.
3. Run a browser window behind glass, then change Full/Balanced/Reduced effects and Reduce Transparency. Check correctness and costs in both a plain and busy wallpaper.
4. Flood the notification area with synthetic, non-private test cards and dismiss while updating another panel. No card should reappear, and taskbar badges must match actual unread state.
5. Let the desktop idle with no activity, then sample CPU, frames and memory long enough to detect a redraw loop or memory growth.
6. Suspend/wake repeatedly where hardware is available. Verify keys, active focus, audio output, Wi-Fi, Bluetooth, and lock state.
7. Reproduce the historical VM virtual-terminal switching race with explicit test logs. Do not describe it as resolved without evidence.

## Test environment matrix
- VirtualBox GLES with 3D acceleration enabled: required.
- VirtualBox software/fallback renderer with 3D disabled: required.
- Vulkan path under the supported VM/GPU: only when functional; record driver and availability.
- Native Intel and another distinct GPU path: required for broad hardware claims; unavailable tests remain open.
- At least 1280-by-800 and 1920-by-1080, dark and light, Full/Balanced/Reduced effects, Reduce Motion and Battery Saver.
- Real touchpad, external pointer, keyboard multimedia keys, microphone mute, brightness keys, external display attach/detach, network and audio. Note physical hardware limitations.

## Evidence and release gate
Save machine-readable CSV/JSON samples, unedited screenshots/recordings, command + exit code, tested commit and a short reproduction description. Compare before and after on identical machines and conditions. A phase passes only if ordinary interactions remain usable without stutter, idle repaint behavior is explained and controlled, and device-specific failures are either fixed or explicitly unsupported. A missing data point is not a success.

## Current implementation checkpoint
Previous commits provide compositor motion and Battery Saver behavior, but this session did not establish performance baselines, target-device statistics or a verified supported-renderer matrix. Hardware validation must remain open until the specified devices are available.


---

# Phase 10 — Installer, Updates and Recovery
Status: not completed. The signed-update and A/B rollback plan is a proposal, not implemented software.

## Intended experience
Installation and updating are moments when the user entrusts Vantage with their files and the ability to boot their computer. The product must be more comprehensible and more conservative here than anywhere else. The person should always know what device is targeted, what will change, what will be kept, what happens next, and what to do if something fails. "Simple" cannot mean hiding disk operations or pretending rollback works.

## Installer journey
1. **Welcome and Live mode:** explain "Try without installing" versus "Install", show hardware/renderer readiness and any known limitation plainly. A Live boot is not a completed installation.
2. **Language, country, keyboard, time:** start with a sensible selection but allow full choice. Show a live typing test for the chosen keyboard and a readable time preview. Automatic time synchronization depends on network and must report whether it actually succeeded.
3. **Disk discovery:** display capacity, model, disk identity, mounted operating systems, partition type, EFI/BIOS mode, encryption and free space. Avoid ambiguous names like "disk 0" as the only identifying information.
4. **Storage intent:** separate "Use an empty disk", "Install alongside", and "Advanced manual partitioning" based on real supported installer features. Do not present a dual-boot safety guarantee without explicit tested partition and bootloader behavior.
5. **Final review:** explain precisely which partitions will be created, resized, formatted or preserved; identify the EFI target, bootloader change and user-data consequences. Highlight irreversible steps in text and require a separate confirmation before committing.
6. **Progress:** stage labels must correspond to actual installer steps and include visible actionable failures. A frozen progress bar with no diagnostics or cancel semantics is unacceptable.
7. **First boot:** remove ISO, boot the installed disk, log in using the created account, verify keyboard/time zone, present the desktop, and offer a concise recovery guide and update channel explanation. Record when network synchronization is still pending.

Vantage currently delegates installation to Debian Installer. Preserve Debian Installer's true behavior and clearly indicate that it is not a custom Vantage partitioner. A coherent branded wrapper is useful only if it accurately describes the underlying operations.

## Update journey and trust boundary
- Distinguish signed Debian APT package updates from any future boot-rollback system. APT signature checking protects repository integrity; it does not make an arbitrary Linux root filesystem automatically reversible.
- Updates UI should state channel, source, current/new version, affected packages, disk space, data usage, reboot requirement and rollback capability or absence thereof. Do not mislead the user with a single "Safe update" label.
- Download verification must enforce trusted signatures and hashes. Interrupted downloads must be safely retryable; staged changes must not be mistaken for installed changes.
- For genuine automatic failed-boot rollback, a separately designed A/B installation layout, boot state records, trial-boot health checks and retained previous root are necessary. Do not enable this on an existing single-root installation by assumption.
- First-party update services must require appropriate authorization, avoid leaking credentials into logs, and never bypass system package verification.

## Recovery is part of the user interface
- Before an update or disk operation, tell users how to reach the previous session, recovery entry, emergency TTY or external rescue image where supported.
- Define error messages for low disk, unavailable repository, rejected signatures, damaged payload, stale firmware/architecture, failed boot, unbootable candidate slot, missing network, partition conflict, and interrupted installer. Messages identify the next safe action rather than a cryptic internal error.
- Test cancellation and repeated retries. The same button should never silently run a second destructive operation.
- Treat personal data and settings migration separately from system package rollback. Avoid claiming all application settings are backward compatible.
- Maintain BIOS and UEFI test cases, encrypted and non-encrypted disposable disks, online/offline installation, and an existing-system test disk for dual-boot simulation. Never use a daily-use personal disk for first validation.

## Concrete acceptance stories
1. On a clean disposable VM, boot Live, inspect disks, complete installation, detach ISO, boot the installed disk, authenticate and verify system time, network and desktop. Document each selected disk/partition operation.
2. Cancel before disk writes and prove no partition, bootloader or EFI entry changes. Retry and complete successfully.
3. Simulate wrong-disk selection at review and confirm the warning allows a safe return to disk selection.
4. Reject corrupt or incorrectly signed update metadata, retry a real interrupted download and verify package integrity before installation.
5. On a dedicated A/B test layout only, fail the new slot's boot and prove actual automatic and manual fallback to the former slot with user data preserved.
6. Simulate low space, power interruption, incomplete migration, no network and invalid boot entry; recover using documented steps without deleting data.

## Evidence and release gate
Keep separate evidence for install, ordinary APT update, transactional update, and recovery. Each requires real artifacts, checked hashes, versioned logs, successful reboot paths, command exits and screenshot proof of the review screen. Pass only the capabilities actually implemented and tested.

## Current checkpoint
A detailed proposal exists in the repository at docs/update-and-recovery-design.md. Implemented signed-update distribution, A/B boot rollback, new partition UI, failed-boot health journal, and full install/recovery validation are outstanding. This phase remains an engineering project, not an item to close on the strength of its document.
