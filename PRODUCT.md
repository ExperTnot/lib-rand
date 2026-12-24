# Product

<!-- impeccable:product-schema 1 -->

## Platform

web

The schema has no value for desktop. lib-rand is also a native desktop app for Windows and Linux, drawn
with GPUI and not with a web view: web tools and CSS do not reach it.

## Users

One person: the author, who also builds it, runs the server and owns the library. Nothing has to be
explained to strangers, sold, or made ready for other accounts.

It is used on all of these, and design work counts only when it holds on each one it touches:

- the desktop app on Windows, with mouse and keyboard
- the desktop app on Linux
- the web app on an iPhone or iPad, by touch
- the web app in a browser on a computer

Windows are resized and devices turned, so both apps have to work in three shapes: tall like a phone, about
square, and wide like a desktop.

## Product Purpose

Random media roulette for a personal library of videos and music: point it at folders, press **Roll**, get a
screen of random items.

The feed is the mode used most. Rolls and the feed serve four purposes, all confirmed, none ranked:

- **Decide what to play:** end the choosing quickly.
- **Rediscover forgotten files:** show what a search would never have found.
- **Browse for its own sake:** rolling and scrolling the feed is the activity; playing is optional.
- **Pick material for other work:** find a clip and drag, open or copy it somewhere else.

## Positioning

It picks from files the user already has, on their own disk, and leans towards what they have not seen lately.
There is no account, no catalogue and no recommendation engine: only chance, a search and a memory of past
rolls.

## Operating Context

- The web app runs on a NAS or home server in Docker, on a home network, behind one optional password.
- The desktop app reads local folders. Each app keeps its own library, settings and past rolls.
- Items leave the app for others: the default or a chosen player, VLC and Infuse on iOS, any window a card is
  dropped on.

## Capabilities and Constraints

- **Roll:** 1 to 48 cards, which always fill the window with the biggest cards that fit. No item twice in one
  roll; recently rolled items are less likely.
- **Feed:** an endless shuffle of everything that matches. The mode used most. Keeps its place for two hours. Does not count as
  rolling.
- **Search:** every word must match, `|` means or. Match case, Video and Audio narrow it down.
- **Past rolls:** the last 500, with their search and filters.
- **Thumbnails and length:** made in the background with ffmpeg, so a card can be shown before it has them, and
  some never get a picture.
- Media files are never changed. "Remove from library" only forgets the entry until the next rescan.
- **Player of the web app:** plays videos and music right in the page. It has to stay: on some devices playing at
  once in the browser is what is wanted. VLC, Infuse and downloads are for what the browser cannot play.
- Only on the desktop: dragging cards out, *Open with*, *Show in folder*. Only on the web: the player in the
  page, login, downloads, the bar at the bottom of a phone.
- The desktop window can be as small as 560 × 380.
- Everything is Rust: no Python, no scripts, two efficient native programs. The web page is plain HTML, CSS and
  JavaScript built into the server, with no build step.
- The web app has to take over the `/config` folder of the older Python version as it is, and its data files
  still open.
- Terms, the same in both apps: roll, card, feed, past rolls, library, folder, rescan, match case.

## Brand Commitments

- The name is written `lib-rand`, with a hyphen and never with a middle dot. The programs are `librand` and `librand-web`.
- The existing icon is a die: `crates/librand/assets/icon.svg`, `crates/librand-server/static/icon.svg`.
- The text of the interface is short, plain English: it says what happened and what to do next.
- There is a dark and a light theme, and by default the device decides. The dark one is the true one.

## Evidence on Hand

- `README.md` describes the features and settings.
- `cargo run -p librand --example screens -- --media FOLDER --out FOLDER [--theme light]` takes a picture of every
  screen of the desktop app.
- `cargo web --media FOLDER --config FOLDER` runs the web app.
- There are no screenshots, demo media, users to quote or usage numbers in the repository. Do not make any up.

## Product Principles

1. **One product, two apps.** Same look, terms and behaviour; they differ only where the device requires it. A
   design change goes into both.
2. **The media is the point.** The screen is for thumbnails and a little information on them, in the feed above
   all.
3. **One press to something new.** Rolling again is never slowed down by setup, questions or waiting.
4. **Chance, not curation.** The app narrows and avoids repeats, but does not rank or judge taste.
5. **Built for one expert.** Speed and density over guidance; no onboarding, promotion or explanation for
   strangers.

## Accessibility & Inclusion

Not a fixed requirement: the only user has decided that each change judges for itself. The present code does
have touch targets of 44px, visible focus, keyboard control, labels for screen readers and reduced motion.
