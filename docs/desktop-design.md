# Vantage desktop design

Keep Contours and the Vantage wordmark as the default. Use the wordmark at boot and a quieter treatment at sign-in. The desktop keeps the existing top bar, workspaces, and dock. Use the same panel silhouette, type, and focus states when a user changes the wallpaper or accent.

| Surface | Layout and interaction |
| --- | --- |
| Control Center | Anchor a rounded frosted panel below the right end of the top bar. Put brightness and volume first, followed by network, Bluetooth, output, and Do Not Disturb. Keep secondary controls grouped below the essentials. Use the shared accent to mark the active part of a slider. |
| Alerts | Use the same panel frame and position as Control Center. Keep a separate, discoverable top-bar entry and show an unread marker. Group cards by app and keep actions, dismissal, and preview controls on the card. |
| Search | Open the launcher with the search field focused. Keep apps and Settings results in one ranked list, with a Settings label on page links. Arrow keys change the selected result, Enter opens it, and Escape closes the launcher. |
| Sound Settings | Use a quieter background and one main column for output, mute, and volume. Make the current output readable in text. Show pending and failed changes beside the affected controls. Keep categories visible at wide sizes and give narrow windows a way back to the category list. |
| Lock | Keep the clock and Contours crop recognizable between the ambient and locked states. Reserve the strongest text contrast for sign-in. Check the same composition with a personal wallpaper and a different clock or accent. |

Use 14–15 logical pixels for row labels and 19 for shell panel headings. Use a 22-pixel panel radius, 10-pixel control radius, 12-pixel insets, and 40-pixel control rows at a 43-pixel pitch. Keep the shell icons at the top bar’s 1.7-pixel stroke and use Adwaita symbolic icons for Settings categories. Categories move into the header below 820 logical pixels, and Settings pages stay within an 840-pixel content column. Selected, focused, disabled, and pending states need a text, shape, or outline cue in addition to color.

Keep a shared glass frame in place as Control Center and Alerts switch. A three-finger swipe over the panel moves left into Alerts and right into Control Center. The view follows the swipe and settles according to release speed. A cancelled swipe returns to the current view. Clicks and keyboard shortcuts use a 180 ms transition, and keyboard switching moves selection into the destination immediately. Reduce Motion skips the transition while preserving the focus cue. [ColorOS 17 Living Flow Design](https://www.oppo.com/en/newsroom/stories/oppo-color-os-17-smooth/)

The compositor owns the workspace slide, overview, dock, window movement, and fullscreen chrome. GTK owns Settings page changes and control feedback. Navigation, fullscreen chrome, minimize and restore, and window placement use 180 ms. Maximize, snap, and fullscreen interpolate from the visible window bounds after the app commits its new size. Battery Saver and Reduce Motion apply the new bounds immediately. Overview uses 215 ms, a full workspace switch uses 300 ms, and dock controls use 150 ms when rearranged. Lock and unlock keep their own timing for the ambient and password states. Reverse an active shell transition from its current position, then stop drawing animation frames when it settles.

Compare both panels over busy Contours and a plain wallpaper, then with Reduce Transparency on. Review light, dark, and high contrast at larger text sizes. Repeat the same screens with a brighter original preset. The desktop review flow starts with a volume drag, switches to Alerts before motion ends, and opens Sound from `Super+Space`.
