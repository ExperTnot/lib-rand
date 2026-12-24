---
name: lib-rand
description: Random media roulette for a personal library, on the web and the desktop
colors:
  bg: "#111216"
  bar: "#17181d"
  surface: "#1c1e24"
  hover: "#2a2d36"
  line: "#2a2d35"
  edge: "#727988"
  text: "#e8e9ec"
  muted: "#a2a7b3"
  accent: "#7ba8ff"
  fill: "#2f66d6"
  fill-hover: "#336bdc"
  on-fill: "#ffffff"
  danger: "#ff8a8a"
  warning: "#f0b44c"
  bg-light: "#f3f4f7"
  bar-light: "#ffffff"
  surface-light: "#ffffff"
  hover-light: "#eceef3"
  line-light: "#e0e3e9"
  edge-light: "#828998"
  text-light: "#1d2129"
  muted-light: "#555c6b"
  accent-light: "#2459d8"
  fill-light: "#2459d8"
  fill-hover-light: "#2f66e6"
  danger-light: "#b93232"
  warning-light: "#8a5c06"
typography:
  headline:
    fontFamily: "-apple-system, BlinkMacSystemFont, 'Segoe UI Variable Text', 'Segoe UI', system-ui, sans-serif"
    fontSize: "17px"
    fontWeight: 700
    lineHeight: 1.4
  title:
    fontFamily: "-apple-system, BlinkMacSystemFont, 'Segoe UI Variable Text', 'Segoe UI', system-ui, sans-serif"
    fontSize: "13px"
    fontWeight: 600
    lineHeight: 1.25
  body:
    fontFamily: "-apple-system, BlinkMacSystemFont, 'Segoe UI Variable Text', 'Segoe UI', system-ui, sans-serif"
    fontSize: "13px"
    fontWeight: 400
    lineHeight: 1.4
  body-touch:
    fontFamily: "-apple-system, BlinkMacSystemFont, 'Segoe UI Variable Text', 'Segoe UI', system-ui, sans-serif"
    fontSize: "15px"
    fontWeight: 400
    lineHeight: 1.4
  label:
    fontFamily: "-apple-system, BlinkMacSystemFont, 'Segoe UI Variable Text', 'Segoe UI', system-ui, sans-serif"
    fontSize: "12px"
    fontWeight: 400
    lineHeight: 1.4
rounded:
  badge: "4px"
  item: "6px"
  control: "7px"
  card: "8px"
  sheet: "12px"
spacing:
  gap: "6px"
  pad: "8px"
  bar: "10px"
  control: "32px"
  control-touch: "44px"
components:
  button-primary:
    backgroundColor: "{colors.fill}"
    textColor: "{colors.on-fill}"
    rounded: "{rounded.control}"
    padding: "0 16px"
    height: "{spacing.control}"
  button-primary-hover:
    backgroundColor: "{colors.fill-hover}"
  button:
    backgroundColor: "{colors.surface}"
    textColor: "{colors.text}"
    rounded: "{rounded.control}"
    padding: "0 12px"
    height: "{spacing.control}"
  button-hover:
    backgroundColor: "{colors.hover}"
  button-quiet:
    textColor: "{colors.text}"
    rounded: "{rounded.control}"
    padding: "0 12px"
    height: "{spacing.control}"
  button-quiet-hover:
    backgroundColor: "{colors.hover}"
  field:
    backgroundColor: "{colors.bg}"
    textColor: "{colors.text}"
    rounded: "{rounded.control}"
    padding: "0 8px"
    height: "{spacing.control}"
  card:
    backgroundColor: "{colors.hover}"
    textColor: "{colors.text}"
    typography: "{typography.title}"
    rounded: "{rounded.card}"
  menu-item:
    textColor: "{colors.text}"
    rounded: "{rounded.item}"
    padding: "4px 10px"
    height: "36px"
  menu-item-hover:
    backgroundColor: "{colors.hover}"
  choice:
    textColor: "{colors.muted}"
    rounded: "{rounded.badge}"
    padding: "0 10px"
  choice-current:
    textColor: "{colors.accent}"
  settings-panel:
    backgroundColor: "{colors.surface}"
    textColor: "{colors.text}"
    rounded: "{rounded.card}"
  sheet:
    backgroundColor: "{colors.surface}"
    textColor: "{colors.text}"
    rounded: "{rounded.sheet}"
---

# Design System: lib-rand

## Overview

**Creative North Star: "The Projection Room"**

A dark room with bright pictures in it. The thumbnails are the only thing with colour and light; everything
else is a control in the dark that can be found when it is needed. The dark theme is the true one. The light
theme is a faithful translation for bright surroundings, not a second design.

The screen belongs to the thumbnails and to the little that has to be known about them: title, folder, length.
That is judged first in the **feed**, the mode used most, and then in the roll. A change that costs card area
needs a reason that is worth more than the pictures it hides.

It is one design drawn twice, in CSS for the web app and with GPUI for the desktop app. Both use the values
above. The few places where the desktop app differs on purpose are listed under Components.

**Key Characteristics:**
- Cool, nearly black neutrals in close steps; one blue.
- Cards edge to edge, 6px apart, 8px from the edge of the window.
- One bar of controls. Words sit on the pictures, not beside them.
- The font of the system, at 13px. No display type.
- Flat. Shadow only under what floats.
- Works tall, square and wide.

## Colors

Cool neutrals that step up from nearly black, so that every picture is brighter than what surrounds it.

### Primary
- **Beam Blue** (`accent`, dark #7ba8ff, light #2459d8): marks. Focus, the selected card, a switched-on toggle,
  the line of a running scan. Never a large area. As a tint for what is current it is `rgba(106, 157, 255, .16)`
  in dark and `rgba(36, 89, 216, .11)` in light.
- **Button Blue** (`fill`, dark #2f66d6, light #2459d8; hover #336bdc and #2f66e6): the ground under white text. The
  Roll button, the one next step of an empty view, ticked boxes.

### Neutral
- **House Black** (`bg`, #111216; light #f3f4f7): behind the cards, and inside fields.
- **Console** (`bar`, #17181d; light #ffffff): the bar at the top and the dock at the bottom.
- **Panel** (`surface`, #1c1e24; light #ffffff): sheets, menus, buttons.
- **Raised** (`hover`, #2a2d36; light #eceef3): what the pointer is on, and a card without a picture.
- **Seam** (`line`, #2a2d35; light #e0e3e9): divides areas. Never the outline of a control.
- **Edge** (`edge`, #727988; light #828998): the outline of everything that can be pressed or changed.
- **Text** (`text`, #e8e9ec; light #1d2129) and **Quiet Text** (`muted`, #a2a7b3; light #555c6b): there is no third,
  fainter step.

### State
- **Danger** (`danger`, #ff8a8a; light #b93232): errors, and the buttons and menu items that remove something.
- **Warning** (`warning`, #f0b44c; light #8a5c06): something works less well than it could, such as without ffmpeg.

### Named Rules
**The One Blue Rule.** There is one hue for action and state. On a screen at most one thing is filled with it,
apart from ticked boxes, and in the main view that thing is Roll, or Shuffle in the feed.

**The Two Blues Rule.** Beam Blue is drawn on dark ground; Button Blue has white text on it. They are never swapped:
white on Beam Blue cannot be read.

**The Edge Rule.** A control has an outline in Edge or no outline at all. Seam is too faint to say that something
can be pressed.

## Typography

**Body Font:** the font of the system: San Francisco on Apple devices, Segoe UI Variable Text on Windows, the
interface font on Linux. One family in all sizes; weight and Quiet Text make the order.

### Hierarchy
- **Headline** (700, 17px, 1.4): the title of an empty view. Headings of the settings page are 16px; the name on the
  login page is 24px and is the largest text there is.
- **Title** (600, 13px, 1.25): the title on a card, two lines at most.
- **Body** (400, 13px, 1.4): everything else. The Roll button has it at 600.
- **Body, touch** (400, 15px, 1.4): body on touch screens. Fields have 16px there, or iOS zooms in on them.
- **Label** (400, 12px): folder, length, type and size on a card, notes under a setting, keys. The smallest text
  there is. Length has weight 500.

### Named Rules
**The Still Digits Rule.** Lengths, counts and times that change or stand in a column have digits of equal width.

## Layout

The bar is one row, 49px high, and stays at the top. Everything below it is cards, with 8px (`pad`) around them and
6px (`gap`) between them. The rules for sizes live in `librand-core/src/layout.rs`; `app.js` repeats them.

**Feed.** Columns of cards that keep the shape of their thumbnail, so nothing is cropped. A column is at least 300px
wide and there are 1 to 6 of them. No card is taller than 85% of the visible height. Each card goes to the
shortest column. Without a picture, a video counts as 16:9 and music as square.

**Roll.** The rows and columns that make the cards biggest while the whole roll fits the window. A card may be
anything from 4:3 to 2:1 and its picture is cropped to fill it. A last row that is not full has to make the cards 25%
bigger to be chosen. Only when the smallest cards do not fit does the roll scroll.

### Three shapes
Windows are resized and devices turned, so every screen is designed and checked in all three, in both apps:

| Shape | Check at | What holds |
|---|---|---|
| Tall | 390 × 844 web, 560 × 900 desktop | Feed of one column. The web app has only search and Settings at the top; Past rolls, Roll and Filters are in the dock within reach of the thumb, 48px high. |
| Square | 800 × 800 | Feed of two columns. Same controls as tall: dock on the web, icons in place of words on the desktop. |
| Wide | 1180 × 760 | Feed of three columns or more. All controls are in the one bar, with words. |

The web app changes from dock to bar at 860px. The desktop app has no dock; below 900px wide it shows icons for Video,
Audio and Past rolls. Its smallest window is 560 × 380, where a bar of more than one row would leave no room for a
card. Sheets rise from the bottom below 860px, and stand beside their button above it.

### Named Rules
**The Whole Roll Rule.** A roll is seen at once, without scrolling, whenever its cards can be big enough. Whatever
covers part of the window, such as the dock, counts as not there when the cards are sized.

**The Nothing Moves Rule.** What comes and goes, such as the progress of a scan, a message or a badge, lies over the
layout. It never pushes the cards.

**The Finger Rule.** With a coarse pointer controls are 44px high instead of 32px. That depends on the pointer, not on
the width of the window.

## Elevation & Depth

Flat. Depth in the page comes from the steps House Black, Console, Panel and Raised, and from Seam between areas.
Cards have no shadow: they are pictures, not objects.

### Shadow Vocabulary
- **Float** (`box-shadow: 0 10px 36px rgba(0, 0, 0, .5)`; light `rgba(20, 24, 33, .18)`): sheets, menus and messages.
- **Scrim** (`rgba(5, 6, 9, .62)`; light `rgba(20, 24, 33, .36)`): behind a sheet that has to be answered or closed first.
- **Shade** (`linear-gradient(to top, rgba(0, 0, 0, .85), rgba(0, 0, 0, .55) 55%, transparent)`): under the words on a
  picture, only as high as they need. Not used on a card without a picture.

### Named Rules
**The Only Floating Things Rule.** If it does not lie over something else, it has no shadow.

## Shapes

Corners are rounded a little, more on larger things: badges and keys 4px, menu items and the ⋯ button 6px, controls
7px, cards 8px, sheets 12px. A sheet that rises from the bottom is rounded only at the top, and a full page not at
all. Outlines are 1px. There are no pills and no circles.

Icons are drawn as lines of 1.6 on a field of 16, with round ends, in the colour of the text beside them.

## Components

### Cards
The picture is the card.
- **Picture:** fills the card in a roll; whole and uncropped on black in the feed.
- **Words:** at the bottom, white on Shade: the title, below it the folder and at the right the length.
- **Badge:** top left, type and size, white on `rgba(10, 11, 14, .75)`. Shown on hover, always or never, as set.
- **⋯ button:** top right, on the same dark ground. On hover or focus with a mouse, always on touch.
- **Without a picture:** Raised, with the icon of its kind in the middle at half strength and the words in Text.
- **Hover:** a ring of 2px in Edge. **Focus or selection:** a ring of 2px in Beam Blue.
- **Narrow:** below 200px one line of title and no folder or size; below 130px no badge and no length.
- **Removed:** a quiet sentence and Undo in the same place, so that no other card moves.

### Buttons
Plain and exact. Text or icon, never both.
- **Primary:** Button Blue, white at 600, 16px at the sides. One in a view.
- **Ordinary:** Panel with an outline in Edge, 12px at the sides.
- **Quiet:** no ground and no outline until the pointer is on it. All of the bar except Roll, and
  what belongs to one row of the settings, such as Remove.
- **Danger:** outline and text in Danger.
- **States:** hover is Raised; pressed shrinks to 97% in .1s; disabled has 45% strength; focus is an outline of 2px in
  Beam Blue, 2px away.

### Fields
House Black inside, outline in Edge, 7px corners. With focus the outline is Beam Blue; with a wrong value it is Danger
and the reason stands below in the same colour. The search holds the number of matches, the cross and match case
inside its outline. A switched-on toggle has Beam Blue on its own tint.

### Choices
Two to four short answers stand side by side in one outline in Edge, 7px corners, with the current one in Beam Blue on
its own tint. So all answers are seen without a click. More answers, or long ones, are a drop-down list. On or off is
a tick box.

### Settings
Panels on House Black, so that each subject is one block and not a page of loose text.
- **Section:** a heading of 16px at 700, beside it the state in Label, such as "8 videos, 3 audio files", and at the
  right the actions for the whole section.
- **Panel:** Panel with an outline in Seam and 8px corners. Its rows are at least 48px high with Seam between them: the
  name at the left with a note or an error in Label below it, the control at the right.
- **List of sections:** at the left from 880px of width, 172px wide. The current one has the tint of Beam Blue. Narrower
  windows have no list.
- **Strip of chances:** at the top of Avoid repeats, 40 small cards from the one rolled last to the oldest. The fainter a
  card, the smaller its chance. It is drawn from the real formula and changes with the settings below it.
- **Questions:** removing something is asked in its own row, in place of the button.
- **Tall:** choices go below their name at full width, and the actions of a section below its heading.

### Navigation
The bar at the top, and on narrow web windows the dock at the bottom: three equal places with Roll in the middle, a
little wider. Both are Console with a line of Seam towards the cards. The desktop app has the menu bar of the
system's habit above it.

### Menus and sheets
Panel, outline in Seam, Float. The title stands in a head of its own with a cross at the right, or an arrow at the left
when it is a full page. Items are 36px high, 44px on touch. The current one has the tint of Beam Blue.

### Messages
One short sentence at the bottom in the middle, in the colours of the theme turned round: House Black on Text. With at
most one button, such as Undo.

### Empty views
A headline, one sentence that says what is the case, and at most one button with the next step.

### Player (web app)
Black from edge to edge, for playing at once in the page. White controls on `rgba(255, 255, 255, .12)`. Music shows its
cover, 320px at most, above the controls. What the browser cannot play says so and offers a player or the download.

### Motion
Only to explain. A sheet rises in .2s, a pressed button gives in .1s, the line of a scan runs in 1.6s. Cards and their
pictures appear at once. With reduced motion nothing is animated.

### Where the desktop app differs
It has the same colours, sizes, icons and words. These differences are meant:
- Settings are a sheet over the cards instead of a full page, with House Black as its ground like the page.
- Menus follow the density of desktop menus: lower items and 7px corners.
- Focus is drawn by the component library: a soft ring close to the control instead of an outline 2px away.
- The ⋯ button is 28px, and 24px on the smallest cards. It is only there for the mouse.
- A pressed button changes its ground and does not shrink.
- The scroll bar is the app's own: Edge at 60%, 6px wide, so that it stays quieter than the pictures.
- A roll that leaves space stands in the middle of the window. On the web it stands at the top.

## Do's and Don'ts

### Do:
- **Do** design the feed first, then the roll, then everything else.
- **Do** check tall (390 × 844, desktop 560 × 900), square (800 × 800) and wide (1180 × 760) before a change is done.
- **Do** put a change into both apps: `app.css` and `theme.rs` hold the same colours.
- **Do** judge in the dark theme first, then make sure that the light one says the same.
- **Do** keep 6px between cards and 8px around them.
- **Do** outline controls in Edge (#727988, light #828998).

### Don't:
- **Don't** add a second bar, a sidebar or a heading above the cards.
- **Don't** crop pictures in the feed, or put words beside or below a card.
- **Don't** give cards shadows, outlines or grounds that compete with the picture.
- **Don't** use blue for decoration, or fill a second button in the main view with it.
- **Don't** put white text on Beam Blue (#7ba8ff).
- **Don't** move cards to make room for a message, a badge or progress.
- **Don't** use text smaller than 12px.
