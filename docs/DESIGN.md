## Reading direction

Roozlet applies Persian RTL or English LTR to its GTK process. GTK mirrors the
desktop's configured window button layout, native menus, and dialog actions.
The calendar week begins at the leading edge with Saturday. The compact
card uses physical coordinates for its three calendar columns, and English
license text uses its own reading direction.

## Day leaf layout

The calendar window follows a tear-off calendar. This section supersedes older
layout, artwork and settings descriptions in this file and in UI_0.3.md.

- The selected day is a leaf beside the month grid: weekday, large day number and
  month over the season's landscape, then the Gregorian and Hijri dates, occasions
  and notes. The landscape fills the leaf, and the details cover its lower part. They
  scroll inside the leaf, so the grid stays put. The leaf moves below the grid before
  the two columns run out of room.
- Title bar, sidebar and page are one surface without lines between them. Only the leaf
  and lists of entries are raised. Under 660 logical pixels the sidebar keeps its icons only.
- The landscape appears in the leaf and the desktop card only. `theme::veil` darkens
  it as the artwork intensity grows, to keep white text readable.
- The selected day is the only solid accent fill in the month view. The current page has a
  tint and the current tab an underline. Today has an outline, and the leaf names it.
- Each season tints the background, surfaces and lines as well as the accent.
- Every month fills six rows, so cells keep their size while browsing. The days around it
  are dimmed and can be chosen. Marks have their own line below the numbers: a dot for an
  occasion, a ring for a note. A public holiday has a red number on a red tint. Marks are
  drawn shapes, not characters, and a legend explains them.
- Effects answer an action and show where things went: a new month slides in from its own
  side (240 ms), another day fades in (180 ms), and pages and Settings tabs change in about
  200 ms. `theme::effect` turns all of them off together with Motion effects.
- On Windows the system draws the title bar, so the window has the usual buttons, shadow,
  snap layouts and open, minimize and maximize effects. `windows::dress` gives the bar the
  color of the page. `theme::windows_rules` gives controls their Windows 11 shape: 40 × 20
  switches, ringed sliders, 4-pixel corners, and short accent bars for the current item.
- The desktop card keeps its 320 × 236 size and physical date order. Its dates have no
  boxes, and one seasonal mark sits beside the name.
- Settings use the same two columns. The live card replaces the day leaf and stays in
  view, with its size and opacity below it. A narrow window puts both above the settings.
- Settings open in a shorter window, and the calendar gets its height back afterwards. At
  the normal text size no section scrolls; the GUI test checks this in both languages.
- In Desktop, a picture of the screen shows the card at its real place and size, and
  people can drag it there.
- A setting shows its result instead of describing it: landscapes for seasons, swatches
  for colors, `۱۲۳` and `123` for digits, today's date for date styles and the next
  occasion for each filter. Options without effect are hidden.
- Settings rows sit on the page without boxes. Labels share one column, so controls start
  on one line. Text on a selected item keeps 4.5:1 with every accent (`theme::TINT`).
- Switches, checks, sliders, scrollbars, tooltips and menus set their own shape and
  color, because desktop themes such as Arc draw some of them with images.

> **0.4.0 update:** Native search and personal-entry flows are implemented as specified in [PERSONAL.md](PERSONAL.md), with separate personal markers and optional desktop notifications. The compact widget dimensions and existing seasonal styles are preserved.

# Version 0.3 interface

See [UI_0.3.md](UI_0.3.md) for the implemented bilingual layout, preferences and bounded motion contract. It replaces the older fixed weekday order and notebook settings. The content fades are native GTK; scene frames exist only during a 260 ms change. Existing date services and widget geometry are preserved.

# Roozlet 0.2.0 seasonal design

The desktop card is **320 × 236 logical pixels**. Its physical date order is
Gregorian / Shamsi / Iranian Hijri. Shamsi stays on the content centerline in both
languages and with either satellite hidden. Primary date panels, vector seasonal
marks and translucent scenery use shared tokens. Winter uses a snowflake.

Four original bundled scenes are drawn from `data/themes/seasons/`, with a bounded
8-entry scaled-image cache and a solid-color fallback. No runtime download,
wallpaper modification or live blur is required. An opaque non-composited fallback
keeps corners readable. Fonts and text are not made translucent.

Automatic seasons follow the configured civil day converted to Jalali, not the
Gregorian month. Manual overrides win. Dark/light appearance and custom accents
are independent. Optional follow-month mode applies a scoped season class only
to the calendar and its popover; widget and Settings keep today's season.

Fresh profiles default to Seasonal/Automatic. Legacy appearance records migrate
to Classic/Custom so their stored colors and other preferences survive. The owner
can enable Seasonal in Settings. Technical package, executable, application-ID,
WM-class and config-directory identities remain unchanged; visible names are
Roozlet / روزلت.

The expanded calendar defaults to 860 × 680 logical pixels, clamped to work area.
Its right Persian / left English sidebar collapses below 660 logical pixels; a
header menu exposes the same actions on narrow windows. Native date cells retain
physical Saturday-right / Friday-left order. The body can scroll at large text
or 200% DPI. Clicking the month title and Today right-click open the shared picker.
An actual monthly occasion list and About dialog back the sidebar actions.

All dates and event states remain computed from the existing calendar/data
services. The remainder below records retained interactions from earlier versions;
older default dimensions and date order are superseded by this section.

# Design and interaction

The default card is 320 × 208 logical pixels: 16-pixel inset, 17-pixel corner
radius, charcoal #14252E and mint #5FE3AF. At default text scale it remains within
the approved compact footprint. Larger text independently increases card height;
widget scaling increases both dimensions. On a small work area, effective card
scale is capped to keep the entire card visible. Text stays opaque while only the
background uses opacity. A non-composited session uses an opaque fallback.
No wallpaper blur or compositor/theme settings are changed.

Persian is physically centered and visually dominant in both languages.
Gregorian is leftmost and Hijri rightmost. Calendar-grid coordinates
are generated from real weekdays; Saturday is physically rightmost and Friday
leftmost regardless of language. Persian controls are RTL; English controls LTR.
Pango handles joining and bidi text. No text is manually reversed in the UI.
The offline PDF importer reverses isolated extracted visual words only when
recovering source table columns, which is separate from UI text rendering.

The month window defaults to 560 × 560 logical pixels, a small increase from the
brief's approximate 560 × 520 to preserve readable Gregorian cell numbers and
scrollable event details. Both full windows clamp their opening size to the work
area; the month body can scroll on small screens or at 200% DPI. Rows retain stable
cell sizing and use five or six rows according to the actual month.

Filled accent marks selection, outlined accent marks today, and both remain
visible when today is selected. Coral Fridays indicate the regular weekly day
off; a diamond and accessible public-holiday text identify statutory holidays.
Event dots mark ordinary occasions. Official holiday status survives filters.
Custom accents use a contrast-aware selected foreground and a separate readable
text/outline accent when the custom color is unsuitable for text.

Double-click card content opens one reusable month view. Gear is a separate GTK
button. Header drag starts after a 6-pixel threshold and saves after release.
Right-click offers the same calendar/settings/copy actions plus position lock,
layering, reset and Quit. Closing or Escape hides a full view without quitting
the card. Hidden windows stay hidden during day/settings refreshes.

Arrow keys on a focused date move chronologically: Left +1, Right -1, Up -7,
Down +7. Page Up/Down change month; Home/End select first/last day. Tab and native
button activation remain available. At range boundaries navigation is disabled;
tooltips state supported years. Today explicitly resets navigation.

The managed DESKTOP window requests keep-below, skip-taskbar/pager and sticky
workspace hints, following the inspected Mint Meter pattern. Optional always-on-top
switches to a managed normal window and keep-above. No strut or override-redirect
is used. Hints remain subject to the window manager; see TESTING.md.
