//! The menu bar and its menus, and the handlers of what they and the shortcuts ask for.

use gpui_kit::{
    Action, AnyElement, Context, DismissEvent, Div, Entity, Focusable as _, IntoElement,
    KeyDownEvent, MouseButton, Pixels, Point, Role, Stateful, Subscription, TestSupportExt as _,
    Window, anchored,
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
        AddFolder, ClearHistory, Escape, FileMenu, FocusSearch, HelpMenu, LibraryMenu, NextPage,
        NextRoll, OpenDataFolder, OpenLogFolder, OpenSettings, PreviousPage, PreviousRoll, Quit,
        Rescan, ResetKarma, Roll, RollDetails, RollMenu, ShowAbout, ShowShortcuts, ViewMenu,
    },
    dialogs::{about, settings::Page, shortcuts},
    icons::{Icon, layout_icon},
    theme::{ThemeChoice, palette},
    ui,
};

/// Height of the menu bar with its border.
const BAR_HEIGHT: f32 = 29.0;

/// A menu of the menu bar.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum BarMenu {
    File,
    Library,
    Roll,
    View,
    Help,
}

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
enum Place {
    Bar(BarMenu),
    /// Under the layout button.
    Layout,
    Pointer(Point<Pixels>),
}

/// The menu that is open; there is one at most.
pub(super) struct OpenMenu {
    menu: Entity<PopupMenu>,
    place: Place,
    dismissed: Option<Subscription>,
}

impl OpenMenu {
    fn new(menu: Entity<PopupMenu>, place: Place) -> Self {
        Self {
            menu,
            place,
            dismissed: None,
        }
    }

    pub(super) fn card(menu: Entity<PopupMenu>, at: Point<Pixels>) -> Self {
        Self::new(menu, Place::Pointer(at))
    }

    pub(super) fn at_pointer(&self) -> Option<(&Entity<PopupMenu>, Point<Pixels>)> {
        match self.place {
            Place::Pointer(at) => Some((&self.menu, at)),
            Place::Bar(_) | Place::Layout => None,
        }
    }
}

/// Puts an open menu below the button it belongs to.
fn below(menu: &Entity<PopupMenu>) -> AnyElement {
    deferred(
        anchored()
            .snap_to_window_with_margin(px(8.0))
            .child(div().pt(px(2.0)).child(menu.clone())),
    )
    .with_priority(1)
    .into_any_element()
}

/// A command with an optional icon; the shortcut is added by the menu.
fn command(
    label: &'static str,
    icon: Option<KitIcon>,
    action: impl Action,
    usable: impl Into<ui::Usable>,
) -> PopupMenuItem {
    let item = PopupMenuItem::new(label)
        .action(Box::new(action))
        .disabled(!usable.into().yes());
    match icon {
        Some(icon) => item.icon(icon),
        None => item,
    }
}

impl MainWindow {
    pub(super) fn show_menu(
        &mut self,
        mut open: OpenMenu,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let subscription = cx.subscribe_in(
            &open.menu,
            window,
            |this, menu, _: &DismissEvent, window, cx| {
                // Another menu may have taken its place already.
                if this
                    .open_menu
                    .as_ref()
                    .is_some_and(|open| open.menu == *menu)
                {
                    this.close_menu(window, cx);
                }
            },
        );
        open.dismissed = Some(subscription);
        let focus = open.menu.focus_handle(cx);
        self.open_menu = Some(open);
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

    fn is_open(&self, place: Place) -> bool {
        self.open_menu
            .as_ref()
            .is_some_and(|open| open.place == place)
    }

    fn toggle_menu(&mut self, place: Place, window: &mut Window, cx: &mut Context<Self>) {
        if self.is_open(place) {
            self.close_menu(window, cx);
        } else {
            self.open_menu_at(place, window, cx);
        }
    }

    fn open_menu_at(&mut self, place: Place, window: &mut Window, cx: &mut Context<Self>) {
        let focus = self.view_focus(cx);
        let this = cx.entity();
        // The menus only look at the window while they are built.
        let facts = Facts::new(self, cx);
        let menu = PopupMenu::build(window, cx, move |menu, window, cx| {
            let menu = menu.action_context(focus).min_w(px(200.0));
            match place {
                Place::Bar(BarMenu::File) => file_menu(menu, &facts),
                Place::Bar(BarMenu::Library) => library_menu(menu, &facts),
                Place::Bar(BarMenu::Roll) => roll_menu(menu, &facts),
                Place::Bar(BarMenu::View) => view_menu(menu, &facts, &this, window, cx),
                Place::Bar(BarMenu::Help) => help_menu(menu, &facts),
                Place::Layout => layout_menu(menu, &facts, &this),
                Place::Pointer(_) => menu,
            }
        });
        self.show_menu(OpenMenu::new(menu, place), window, cx);
    }

    pub(super) fn menu_bar(&self, cx: &Context<Self>) -> impl IntoElement + use<> {
        let p = palette(cx);
        let open = match self.open_menu.as_ref().map(|open| open.place) {
            Some(Place::Bar(menu)) => Some(menu),
            _ => None,
        };
        let items = BarMenu::ALL.map(|menu| {
            let place = Place::Bar(menu);
            let shown = self.open_menu.as_ref().filter(|open| open.place == place);
            div()
                .id(menu.label())
                .test_support()
                .role(Role::MenuItem)
                .aria_label(menu.label())
                .aria_expanded(shown.is_some())
                .relative()
                .px(px(10.0))
                .h(px(24.0))
                .flex()
                .items_center()
                .rounded(px(6.0))
                .map(|item| {
                    if shown.is_some() {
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
                .children(shown.map(|open| {
                    div()
                        .absolute()
                        .left_0()
                        .top_full()
                        .child(below(&open.menu))
                }))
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

    pub(super) fn toggle_layout_menu(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.toggle_menu(Place::Layout, window, cx);
    }

    /// The open layout menu, for the element around its button.
    pub(super) fn layout_popup(&self) -> Option<AnyElement> {
        let open = self
            .open_menu
            .as_ref()
            .filter(|open| open.place == Place::Layout)?;
        Some(below(&open.menu))
    }

    pub(super) fn on_actions(&self, root: Stateful<Div>, cx: &Context<Self>) -> Stateful<Div> {
        let menu = |menu| {
            move |this: &mut Self, window: &mut Window, cx: &mut Context<Self>| {
                this.toggle_menu(Place::Bar(menu), window, cx);
            }
        };
        let (file, library, roll) = (
            menu(BarMenu::File),
            menu(BarMenu::Library),
            menu(BarMenu::Roll),
        );
        let (view, help) = (menu(BarMenu::View), menu(BarMenu::Help));
        root.on_action(cx.listener(|this, _: &AddFolder, window, cx| this.add_folder(window, cx)))
            .on_action(cx.listener(|this, _: &OpenSettings, window, cx| {
                this.open_settings(Page::Library, window, cx);
            }))
            .on_action(cx.listener(|this, _: &OpenDataFolder, _, cx| {
                this.open_folder(this.paths.data.clone(), cx);
            }))
            .on_action(cx.listener(|this, _: &OpenLogFolder, _, cx| {
                this.open_folder(this.paths.logs(), cx);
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
                about::open(&this.paths, window, cx);
            }))
            .on_action(cx.listener(|this, _: &Escape, window, cx| this.escape(window, cx)))
            .on_action(cx.listener(move |this, _: &FileMenu, window, cx| file(this, window, cx)))
            .on_action(
                cx.listener(move |this, _: &LibraryMenu, window, cx| library(this, window, cx)),
            )
            .on_action(cx.listener(move |this, _: &RollMenu, window, cx| roll(this, window, cx)))
            .on_action(cx.listener(move |this, _: &ViewMenu, window, cx| view(this, window, cx)))
            .on_action(cx.listener(move |this, _: &HelpMenu, window, cx| help(this, window, cx)))
    }

    fn rescan(&mut self, cx: &mut Context<Self>) {
        if !self.prefs.texts("paths").is_empty() {
            self.start_scan(cx);
        }
    }
}

/// What the menus need to know to show themselves.
struct Facts {
    view: View,
    preset: (u32, u32),
    theme: ThemeChoice,
    has_folders: bool,
    scanning: bool,
    can_roll: bool,
    rolls: usize,
    roll: usize,
    pages: usize,
    page: usize,
    text: gpui_kit::Hsla,
    muted: gpui_kit::Hsla,
}

impl Facts {
    fn new(this: &MainWindow, cx: &Context<MainWindow>) -> Self {
        let p = palette(cx);
        Self {
            view: this.view,
            preset: this.shown_preset(cx),
            theme: this.theme_choice(),
            has_folders: !this.prefs.texts("paths").is_empty(),
            scanning: this.scan.is_some(),
            can_roll: this.can_roll(),
            rolls: this.batches.len(),
            roll: this.batch,
            pages: this.pages(cx),
            page: this.page,
            text: p.text,
            muted: p.muted,
        }
    }

    fn icon(&self, icon: Icon) -> Option<KitIcon> {
        Some(ui::kit_icon(icon, 16.0, self.text))
    }
}

fn file_menu(menu: PopupMenu, facts: &Facts) -> PopupMenu {
    let add = facts.icon(Icon::FolderPlus);
    menu.item(command("Add folder…", add, AddFolder, true))
        .item(command(
            "Settings…",
            facts.icon(Icon::Settings),
            OpenSettings,
            true,
        ))
        .separator()
        .item(command("Open data folder", None, OpenDataFolder, true))
        .item(command("Open log folder", None, OpenLogFolder, true))
        .separator()
        .item(command("Quit", None, Quit, true))
}

fn library_menu(menu: PopupMenu, facts: &Facts) -> PopupMenu {
    let label = if facts.scanning {
        "Rescanning…"
    } else {
        "Rescan library"
    };
    let usable = facts.has_folders && !facts.scanning;
    menu.item(command(label, facts.icon(Icon::Refresh), Rescan, usable))
        .separator()
        .item(command("Reset karmic dice…", None, ResetKarma, true))
}

fn roll_menu(menu: PopupMenu, facts: &Facts) -> PopupMenu {
    let grid = facts.view == View::Grid;
    let roll = match facts.view {
        View::Grid => "Randomize",
        View::Feed => "Shuffle feed",
    };
    let can = |usable: bool| ui::Usable::from(grid && usable);
    let dice = facts.icon(Icon::Dice);
    menu.item(command(roll, dice, Roll, facts.can_roll))
        .separator()
        .item(command(
            "Previous roll",
            None,
            PreviousRoll,
            can(facts.roll > 0),
        ))
        .item(command(
            "Next roll",
            None,
            NextRoll,
            can(facts.roll + 1 < facts.rolls),
        ))
        .item(command(
            "Previous page",
            None,
            PreviousPage,
            can(facts.page > 0),
        ))
        .item(command(
            "Next page",
            None,
            NextPage,
            can(facts.page + 1 < facts.pages),
        ))
        .separator()
        .item(command(
            "Roll details…",
            facts.icon(Icon::Info),
            RollDetails,
            can(facts.rolls > 0),
        ))
        .separator()
        .item(command(
            "Clear roll history…",
            None,
            ClearHistory,
            facts.rolls > 0,
        ))
}

/// A layout with its name and, beside it, a remark. `label` is what a screen reader says.
fn layout_item(
    icon: KitIcon,
    name: String,
    remark: &'static str,
    label: String,
    muted: gpui_kit::Hsla,
) -> PopupMenuItem {
    PopupMenuItem::element(move |_, _| {
        div()
            .flex()
            .pl(px(8.0))
            .child(div().w(px(52.0)).child(name.clone()))
            .child(div().text_color(muted).child(remark))
    })
    .accessibility_label(label)
    .icon(icon)
}

fn layout_menu(mut menu: PopupMenu, facts: &Facts, this: &Entity<MainWindow>) -> PopupMenu {
    let shown = |preset| facts.view == View::Grid && facts.preset == preset;
    menu = menu.min_w(px(176.0)).max_h(px(400.0));
    for preset in GRID_PRESETS {
        let (rows, cols) = preset;
        let icon = KitIcon::empty()
            .with_size(px(16.0))
            .path(layout_icon(rows, cols))
            .text_color(facts.muted);
        let count = rows * cols;
        let label = format!("{count} {}", if count == 1 { "item" } else { "items" });
        let this = this.clone();
        menu = menu.item(
            layout_item(icon, count.to_string(), "", label, facts.muted)
                .checked(shown(preset))
                .on_click(move |_, window, cx| {
                    this.update(cx, |this, cx| this.pick_preset(preset, window, cx));
                }),
        );
    }
    let this = this.clone();
    let icon = ui::kit_icon(Icon::Feed, 16.0, facts.muted);
    menu.separator().item(
        layout_item(
            icon,
            "Feed".into(),
            "endless",
            "Feed, endless".into(),
            facts.muted,
        )
        .checked(facts.view == View::Feed)
        .on_click(move |_, window, cx| {
            this.update(cx, |this, cx| this.set_view(View::Feed, window, cx));
        }),
    )
}

fn view_menu(
    menu: PopupMenu,
    facts: &Facts,
    this: &Entity<MainWindow>,
    window: &mut Window,
    cx: &mut Context<PopupMenu>,
) -> PopupMenu {
    let layouts = Facts { ..*facts };
    let (for_layouts, for_themes) = (this.clone(), this.clone());
    let chosen = facts.theme;
    let accent = palette(cx).accent;
    menu.submenu("Layout", window, cx, move |menu, _, _| {
        layout_menu(menu, &layouts, &for_layouts)
    })
    .submenu("Theme", window, cx, move |mut menu, _, _| {
        for choice in ThemeChoice::ALL {
            let this = for_themes.clone();
            let mut item = PopupMenuItem::new(choice.label())
                .checked(choice == chosen)
                .on_click(move |_, _, cx| {
                    this.update(cx, |this, cx| this.choose_theme(choice, cx));
                });
            if choice == chosen {
                item = item.icon(ui::kit_icon(Icon::Dot, 16.0, accent));
            }
            menu = menu.item(item);
        }
        menu
    })
    .separator()
    .item(command("Focus search", None, FocusSearch, true))
}

fn help_menu(menu: PopupMenu, facts: &Facts) -> PopupMenu {
    let keyboard = facts.icon(Icon::Keyboard);
    menu.item(command("Keyboard shortcuts", keyboard, ShowShortcuts, true))
        .item(command("About lib·rand", None, ShowAbout, true))
}
