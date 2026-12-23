//! The menu bar and its menus, and the handlers of what they and the shortcuts ask for.

use std::path::Path;

use gpui_kit::{
    Action, AnyElement, App, Context, DismissEvent, Div, Entity, Focusable as _, IntoElement,
    KeyDownEvent, MouseButton, Pixels, Point, Role, SharedString, Stateful, Subscription,
    TestSupportExt as _, Window, anchored,
    component::{
        Icon as KitIcon, Sizable as _,
        menu::{PopupMenu, PopupMenuItem},
    },
    deferred, div,
    prelude::*,
    px,
};
use librand_core::constants::GRID_PRESETS;

use super::{MainWindow, View, rolls::Step};
use crate::{
    actions::{
        AddFolder, BarMenu, ClearHistory, Escape, FocusSearch, NextPage, NextRoll, OpenDataFolder,
        OpenLogFolder, OpenSettings, PreviousPage, PreviousRoll, Quit, Rescan, ResetKarma, Roll,
        RollDetails, ShowAbout, ShowBarMenu, ShowShortcuts,
    },
    dialogs::{about, settings::Page, shortcuts},
    icons::{Icon, layout_icon},
    theme::{ThemeChoice, palette},
    ui,
};

/// Height of the menu bar with its border.
const BAR_HEIGHT: f32 = 29.0;

impl BarMenu {
    const ALL: [Self; 5] = [
        Self::File,
        Self::Library,
        Self::Roll,
        Self::View,
        Self::Help,
    ];

    fn label(self) -> &'static str {
        match self {
            Self::File => "File",
            Self::Library => "Library",
            Self::Roll => "Roll",
            Self::View => "View",
            Self::Help => "Help",
        }
    }

    /// The menu beside this one, around the ends.
    fn beside(self, step: Step) -> Self {
        let all = Self::ALL;
        let at = all.iter().position(|menu| *menu == self).unwrap_or(0);
        let by = match step {
            Step::Back => all.len() - 1,
            Step::On => 1,
        };
        all[(at + by) % all.len()]
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) enum Place {
    Bar(BarMenu),
    /// Under the layout button.
    Layout,
    Pointer(Point<Pixels>),
}

/// The menu that is open; there is one at most.
pub(super) struct OpenMenu {
    pub(super) menu: Entity<PopupMenu>,
    pub(super) place: Place,
    _dismissed: Subscription,
}

/// A command; the menu adds its shortcut.
fn command(label: &'static str, action: impl Action) -> PopupMenuItem {
    PopupMenuItem::new(label).action(Box::new(action))
}

/// An entry that calls the main window.
pub(super) fn entry(
    label: impl Into<SharedString>,
    this: &Entity<MainWindow>,
    act: impl Fn(&mut MainWindow, &mut Window, &mut Context<MainWindow>) + 'static,
) -> PopupMenuItem {
    let this = this.clone();
    PopupMenuItem::new(label).on_click(move |_, window, cx| {
        this.update(cx, |this, cx| act(this, window, cx));
    })
}

impl MainWindow {
    pub(super) fn show_menu(
        &mut self,
        menu: Entity<PopupMenu>,
        place: Place,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let dismissed =
            cx.subscribe_in(&menu, window, |this, menu, _: &DismissEvent, window, cx| {
                // Another menu may have taken its place already.
                let open = this.open_menu.as_ref();
                if open.is_some_and(|open| open.menu == *menu) {
                    this.close_menu(window, cx);
                }
            });
        let focus = menu.focus_handle(cx);
        self.open_menu = Some(OpenMenu {
            menu,
            place,
            _dismissed: dismissed,
        });
        window.focus(&focus, cx);
        cx.notify();
    }

    fn close_menu(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(open) = self.open_menu.take()
            && open.menu.focus_handle(cx).contains_focused(window, cx)
        {
            self.focus_view(window, cx);
        }
        cx.notify();
    }

    pub(super) fn toggle_menu(
        &mut self,
        place: Place,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self
            .open_menu
            .as_ref()
            .is_some_and(|open| open.place == place)
        {
            self.close_menu(window, cx);
        } else {
            self.open_menu_at(place, window, cx);
        }
    }

    fn open_menu_at(&mut self, place: Place, window: &mut Window, cx: &mut Context<Self>) {
        let focus = self.view_focus(cx);
        let this = cx.entity();
        let menu = PopupMenu::build(window, cx, |menu, window, cx| {
            let menu = menu.action_context(focus).min_w(px(200.0));
            match place {
                Place::Bar(BarMenu::File) => file_menu(menu, cx),
                Place::Bar(BarMenu::Library) => self.library_menu(menu, cx),
                Place::Bar(BarMenu::Roll) => self.roll_menu(menu, cx),
                Place::Bar(BarMenu::View) => self.view_menu(menu, this, window, cx),
                Place::Bar(BarMenu::Help) => help_menu(menu, cx),
                Place::Layout => layout_menu(menu, self.layout_in_menu(), &this, cx),
                Place::Pointer(_) => menu,
            }
        });
        self.show_menu(menu, place, window, cx);
    }

    /// The menu that is open at `place`, for the element of the button it belongs to.
    pub(super) fn popup(&self, place: Place) -> Option<AnyElement> {
        let open = self.open_menu.as_ref().filter(|open| open.place == place)?;
        let below = anchored()
            .snap_to_window_with_margin(px(8.0))
            .child(div().pt(px(2.0)).child(open.menu.clone()));
        Some(deferred(below).with_priority(1).into_any_element())
    }

    pub(super) fn menu_bar(&self, cx: &Context<Self>) -> impl IntoElement + use<> {
        let p = palette(cx);
        let open = match self.open_menu.as_ref().map(|open| open.place) {
            Some(Place::Bar(menu)) => Some(menu),
            _ => None,
        };
        let items = BarMenu::ALL.map(|menu| {
            let place = Place::Bar(menu);
            let popup = self.popup(place);
            let shown = popup.is_some();
            div()
                .id(menu.label())
                .test_support()
                .role(Role::MenuItem)
                .aria_label(menu.label())
                .aria_expanded(shown)
                .relative()
                .px(px(10.0))
                .h(px(24.0))
                .flex()
                .items_center()
                .rounded(px(6.0))
                .map(|item| {
                    if shown {
                        item.bg(p.accent_soft)
                    } else {
                        item.hover(|item| item.bg(p.hover))
                    }
                })
                .child(div().underline().child(&menu.label()[..1]))
                .child(&menu.label()[1..])
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |this, _, window, cx| {
                        window.prevent_default();
                        cx.stop_propagation();
                        this.toggle_menu(place, window, cx);
                    }),
                )
                .on_hover(cx.listener(move |this, hovered: &bool, window, cx| {
                    if *hovered && open.is_some() && open != Some(menu) {
                        this.open_menu_at(place, window, cx);
                    }
                }))
                .children(popup.map(|popup| div().absolute().left_0().top_full().child(popup)))
        });
        div()
            .id("menu-bar")
            .role(Role::MenuBar)
            .flex_shrink_0()
            .h(px(BAR_HEIGHT))
            .px(px(12.0))
            .gap(px(4.0))
            .flex()
            .items_center()
            .bg(p.bar)
            .border_b_1()
            .border_color(p.border)
            // The open menu uses these keys for its submenus and passes on what is left.
            .on_key_down(cx.listener(move |this, event: &KeyDownEvent, window, cx| {
                let Some(menu) = open else { return };
                let step = match event.keystroke.key.as_str() {
                    "left" => Step::Back,
                    "right" => Step::On,
                    _ => return,
                };
                cx.stop_propagation();
                this.open_menu_at(Place::Bar(menu.beside(step)), window, cx);
            }))
            .children(items)
    }

    pub(super) fn on_actions(&self, root: Stateful<Div>, cx: &Context<Self>) -> Stateful<Div> {
        root.on_action(cx.listener(|this, _: &AddFolder, window, cx| this.add_folder(window, cx)))
            .on_action(cx.listener(|this, _: &OpenSettings, window, cx| {
                this.open_settings(Page::Library, window, cx);
            }))
            .on_action(cx.listener(|this, _: &OpenDataFolder, _, cx| {
                this.open_folder(&this.backend.paths.data, cx);
            }))
            .on_action(cx.listener(|this, _: &OpenLogFolder, _, cx| {
                this.open_folder(&this.backend.paths.logs(), cx);
            }))
            .on_action(cx.listener(|this, _: &Quit, window, cx| {
                this.shut_down(window, cx);
                window.remove_window();
            }))
            .on_action(cx.listener(|this, _: &Rescan, _, cx| this.rescan(cx)))
            .on_action(cx.listener(|this, _: &ResetKarma, window, cx| {
                this.ask_to_reset_karma(window, cx);
            }))
            .on_action(cx.listener(|this, _: &Roll, window, cx| this.roll(window, cx)))
            .on_action(cx.listener(|this, _: &PreviousRoll, _, cx| this.step_roll(Step::Back, cx)))
            .on_action(cx.listener(|this, _: &NextRoll, _, cx| this.step_roll(Step::On, cx)))
            .on_action(cx.listener(|this, _: &PreviousPage, _, cx| this.step_page(Step::Back, cx)))
            .on_action(cx.listener(|this, _: &NextPage, _, cx| this.step_page(Step::On, cx)))
            .on_action(cx.listener(|this, _: &RollDetails, window, cx| {
                this.show_roll_details(window, cx);
            }))
            .on_action(cx.listener(|this, _: &ClearHistory, window, cx| {
                this.ask_to_clear_history(window, cx);
            }))
            .on_action(cx.listener(|this, _: &FocusSearch, window, cx| {
                this.focus_search(window, cx);
            }))
            .on_action(cx.listener(|_, _: &ShowShortcuts, window, cx| shortcuts::open(window, cx)))
            .on_action(cx.listener(|this, _: &ShowAbout, window, cx| {
                this.show_about(window, cx);
            }))
            .on_action(cx.listener(|this, _: &Escape, window, cx| this.escape(window, cx)))
            .on_action(cx.listener(|this, ShowBarMenu(menu), window, cx| {
                this.toggle_menu(Place::Bar(*menu), window, cx);
            }))
    }

    fn rescan(&mut self, cx: &mut Context<Self>) {
        if !self.prefs.texts("paths").is_empty() {
            self.start_scan(cx);
        }
    }

    fn show_about(&self, window: &mut Window, cx: &mut Context<Self>) {
        let this = cx.weak_entity();
        let open_folder = move |folder: &Path, cx: &mut App| {
            // Fails only when the window is gone.
            let _ = this.update(cx, |this, cx| this.open_folder(folder, cx));
        };
        about::open(&self.backend.paths, open_folder, window, cx);
    }

    // ---- what is in the menus

    fn library_menu(&self, menu: PopupMenu, cx: &App) -> PopupMenu {
        let scanning = self.scan.is_some();
        let label = if scanning {
            "Rescanning…"
        } else {
            "Rescan library"
        };
        let usable = !scanning && !self.prefs.texts("paths").is_empty();
        let rescan = command(label, Rescan).icon(icon(Icon::Refresh, cx));
        menu.item(rescan.disabled(!usable))
            .separator()
            .item(command("Reset karmic dice…", ResetKarma))
    }

    fn roll_menu(&self, menu: PopupMenu, cx: &App) -> PopupMenu {
        let grid = self.view == View::Grid;
        let roll = if grid { "Randomize" } else { "Shuffle feed" };
        let roll = command(roll, Roll).icon(icon(Icon::Dice, cx));
        let (batch, batches) = (self.batch, self.batches.len());
        let (page, pages) = (self.page, self.pages());
        let details = command("Roll details…", RollDetails).icon(icon(Icon::Info, cx));
        menu.item(roll.disabled(!self.can_roll()))
            .separator()
            .item(command("Previous roll", PreviousRoll).disabled(!grid || batch == 0))
            .item(command("Next roll", NextRoll).disabled(!grid || batch + 1 >= batches))
            .item(command("Previous page", PreviousPage).disabled(!grid || page == 0))
            .item(command("Next page", NextPage).disabled(!grid || page + 1 >= pages))
            .separator()
            .item(details.disabled(!grid || batches == 0))
            .separator()
            .item(command("Clear roll history…", ClearHistory).disabled(batches == 0))
    }

    /// The layout with the check mark; `None` for the feed.
    fn layout_in_menu(&self) -> Option<(u32, u32)> {
        (self.view == View::Grid).then(|| self.shown_preset())
    }

    fn view_menu(
        &self,
        menu: PopupMenu,
        this: Entity<Self>,
        window: &mut Window,
        cx: &mut Context<PopupMenu>,
    ) -> PopupMenu {
        let (layout, theme) = (self.layout_in_menu(), self.theme_choice());
        let for_layouts = this.clone();
        menu.submenu("Layout", window, cx, move |menu, _, cx| {
            layout_menu(menu, layout, &for_layouts, cx)
        })
        .submenu("Theme", window, cx, move |menu, _, cx| {
            ThemeChoice::ALL.into_iter().fold(menu, |menu, choice| {
                let item = entry(choice.label(), &this, move |this, _, cx| {
                    this.choose_theme(choice, cx);
                });
                let dot = ui::kit_icon(Icon::Dot, 16.0, palette(cx).accent);
                menu.item(if choice == theme {
                    item.checked(true).icon(dot)
                } else {
                    item
                })
            })
        })
        .separator()
        .item(command("Focus search", FocusSearch))
    }
}

fn icon(icon: Icon, cx: &App) -> KitIcon {
    ui::kit_icon(icon, 16.0, palette(cx).text)
}

fn file_menu(menu: PopupMenu, cx: &App) -> PopupMenu {
    menu.item(command("Add folder…", AddFolder).icon(icon(Icon::FolderPlus, cx)))
        .item(command("Settings…", OpenSettings).icon(icon(Icon::Settings, cx)))
        .separator()
        .item(command("Open data folder", OpenDataFolder))
        .item(command("Open log folder", OpenLogFolder))
        .separator()
        .item(command("Quit", Quit))
}

fn help_menu(menu: PopupMenu, cx: &App) -> PopupMenu {
    menu.item(command("Keyboard shortcuts", ShowShortcuts).icon(icon(Icon::Keyboard, cx)))
        .item(command("About lib·rand", ShowAbout))
}

/// The layouts and the feed; `shown` is the layout with the check mark, `None` the feed.
fn layout_menu(
    menu: PopupMenu,
    shown: Option<(u32, u32)>,
    this: &Entity<MainWindow>,
    cx: &App,
) -> PopupMenu {
    let muted = palette(cx).muted;
    // `label` is what a screen reader says.
    let layout = |icon: KitIcon, name: String, remark: &'static str, label: String| {
        PopupMenuItem::element(move |_, _| {
            div()
                .flex()
                .pl(px(8.0))
                .child(div().w(px(52.0)).child(name.clone()))
                .child(div().text_color(muted).child(remark))
        })
        .accessibility_label(label)
        .icon(icon)
    };
    let mut menu = menu.min_w(px(176.0)).max_h(px(400.0));
    for preset in GRID_PRESETS {
        let (rows, cols) = preset;
        let icon = KitIcon::empty()
            .with_size(px(16.0))
            .path(layout_icon(rows, cols))
            .text_color(muted);
        let count = rows * cols;
        let label = format!("{count} {}", if count == 1 { "item" } else { "items" });
        let this = this.clone();
        menu = menu.item(
            layout(icon, count.to_string(), "", label)
                .checked(shown == Some(preset))
                .on_click(move |_, window, cx| {
                    this.update(cx, |this, cx| this.pick_preset(preset, window, cx));
                }),
        );
    }
    let this = this.clone();
    let icon = ui::kit_icon(Icon::Feed, 16.0, muted);
    menu.separator().item(
        layout(icon, "Feed".into(), "endless", "Feed, endless".into())
            .checked(shown.is_none())
            .on_click(move |_, window, cx| {
                this.update(cx, |this, cx| this.set_view(View::Feed, window, cx));
            }),
    )
}
