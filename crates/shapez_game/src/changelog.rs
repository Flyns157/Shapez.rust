//! Écran de l'historique des versions (port de `states/changelog.js` et
//! `css/states/changelog.scss`), état `AppState::Changelog`, ouvert depuis le menu
//! principal : panneau blanc défilant, une entrée par version avec sa date et ses
//! changements. Les données sont celles de `js/changelog.js` (en anglais dans
//! l'original, non traduites) ; les liens sont rendus en texte bleu.

use bevy::{
    input::mouse::{MouseScrollUnit, MouseWheel},
    prelude::*,
};

use crate::{
    AppState,
    about::{back_on_escape, spawn_rich_text, spawn_screen_root},
    hud_scale::ScaledNode,
    i18n::t,
    ui_kit::{self, UiPalette, font},
};

/// Défilement d'un cran de molette, en pixels.
const LINE_PIXELS: f32 = 40.0;
/// Couleur des dates (`#aaabaf`).
const DATE_COLOR: Color = Color::srgb_u8(0xaa, 0xab, 0xaf);

#[derive(Debug, Default)]
pub struct ChangelogPlugin;

impl Plugin for ChangelogPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(OnEnter(AppState::Changelog), spawn_screen)
            .add_systems(
                Update,
                (back_on_escape, scroll).run_if(in_state(AppState::Changelog)),
            );
    }
}

/// Une version de `CHANGELOG`.
#[derive(Debug, Clone, Copy)]
pub struct Release {
    pub version: &'static str,
    pub date: &'static str,
    /// Changements, en petit HTML (`<a>`, `<strong>`).
    pub entries: &'static [&'static str],
}

/// Contenu défilant du panneau.
#[derive(Component, Debug)]
struct List;

fn spawn_screen(mut commands: Commands, ui: UiPalette) {
    let palette = ui.get();
    let root = spawn_screen_root(
        &mut commands,
        palette,
        AppState::Changelog,
        &t("changelog.title"),
    );
    commands.entity(root).with_children(|root| {
        // `.container` : le panneau, centré, 800 px au plus.
        root.spawn(Node {
            flex_grow: 1.0,
            min_height: px(0),
            justify_content: JustifyContent::Center,
            ..default()
        })
        .with_children(|container| {
            container
                .spawn((
                    List,
                    Node {
                        width: percent(100),
                        flex_direction: FlexDirection::Column,
                        overflow: Overflow::scroll_y(),
                        ..default()
                    },
                    ScrollPosition::default(),
                    ScaledNode::new(|n, s| {
                        n.max_width = s.px(800.0);
                        n.padding = UiRect::all(s.px(10.0));
                        n.border_radius = BorderRadius::all(s.px(ui_kit::RADIUS));
                    }),
                    BackgroundColor(palette.panel_bg),
                ))
                .with_children(|list| {
                    for release in CHANGELOG {
                        spawn_release(list, release, palette);
                    }
                });
        });
    });
}

/// `.entry` : « 1.5.7 | 28.04.2026 », puis la liste à puces.
fn spawn_release(list: &mut ChildSpawnerCommands, release: &Release, palette: &ui_kit::Palette) {
    list.spawn((Node {
        flex_direction: FlexDirection::Column,
        flex_shrink: 0.0,
        // `padding: 20px` du CSS, réduit en hauteur : sans les marges des `<ul>` du
        // navigateur, l'écart entre deux versions reste proche de la capture.
        padding: UiRect::axes(px(20), px(8)),
        ..default()
    },))
        .with_children(|entry| {
            entry
                .spawn(Node {
                    align_items: AlignItems::Baseline,
                    ..default()
                })
                .with_children(|head| {
                    head.spawn(ui_kit::text(
                        release.version,
                        font::HEADING,
                        palette.heading,
                    ));
                    head.spawn(ui_kit::text(
                        format!(" | {}", release.date),
                        font::PLAIN,
                        DATE_COLOR,
                    ));
                });
            for change in release.entries {
                entry
                    .spawn((
                        Node::default(),
                        ScaledNode::new(|n, s| {
                            n.padding = UiRect::left(s.px(20.0));
                            n.margin = UiRect::top(s.px(1.0));
                        }),
                    ))
                    .with_children(|item| {
                        item.spawn((
                            ui_kit::text("•", font::PLAIN, palette.text),
                            ScaledNode::new(|n, s| n.width = s.px(12.0)),
                        ));
                        spawn_rich_text(
                            item,
                            change,
                            font::PLAIN,
                            palette.text,
                            Node {
                                flex_shrink: 1.0,
                                ..default()
                            },
                        );
                    });
            }
        });
}

fn scroll(mut wheel: MessageReader<MouseWheel>, mut list: Single<&mut ScrollPosition, With<List>>) {
    for event in wheel.read() {
        let dy = match event.unit {
            MouseScrollUnit::Line => event.y * LINE_PIXELS,
            MouseScrollUnit::Pixel => event.y,
        };
        // La mise en page ramène la position dans les bornes du panneau.
        list.y = (list.y - dy).max(0.0);
    }
}

/// `CHANGELOG` de `js/changelog.js` (shapez 1.5.7, version hors Chine).
pub const CHANGELOG: &[Release] = &[
    Release {
        version: "1.5.7",
        date: "28.04.2026",
        entries: &[
            "🎉 shapez 2 is now out! <a href='https://tobspr.io/shapez-2?utm_medium=s1_steam' target='_blank'>Click here</a> to check it out. 🎉",
        ],
    },
    Release {
        version: "1.5.6",
        date: "09.12.2022",
        entries: &[
            "⚠️ We are currently prototyping Shapez 2! <a href='https://tobspr.io/shapez-2?utm_medium=s1_steam' target='_blank'>Click here</a> to find out more. ⚠️",
            "Minor fixes & improvements",
            "Updated translations",
        ],
    },
    Release {
        version: "1.5.5",
        date: "20.06.2022",
        entries: &[
            "You can now play the full version in your browser! <a href='https://store.steampowered.com/news/app/1318690/view/5974602444932155405' target='_blank'>Click here</a> to read all details.",
            "Reworked the tutorial to be simpler and more interactive",
            "General polishing",
            "Fix being unable to delete savegame when the savegame file was deleted externally",
            "New sfx when unlocking upgrades",
            "Updated translations",
        ],
    },
    Release {
        version: "1.5.3",
        date: "05.06.2022",
        entries: &[
            "Fixed buildings not being lockable in the Puzzle DLC Editor",
            "Fixed issues launching the game with proton",
            "Updated translations",
        ],
    },
    Release {
        version: "1.5.2",
        date: "02.06.2022",
        entries: &[
            "Attempted to fix the 'vram glitch', where the map background would not redraw anymore, especially in fullscreen. If the issue still persists, please let me know in the discord server!",
            "The game has been renamed from 'shapez.io' to 'shapez', since it is not really an .io game",
            "Various performance improvements",
            "Upgrades should now show the full precision",
            "UI Polishing & Cleanup",
            "Updated translations",
            "PS: We are already working on shapez 2, more information will follow in the <a href='https://discord.com/invite/HN7EVzV' target='_blank'>discord</a> soon!",
        ],
    },
    Release {
        version: "1.5.1",
        date: "25.02.2022",
        entries: &[
            "This version adds an official modloader! You can now load mods by extracting them and placing the .js file in the mods/ folder of the game.",
            "Mods can be found <a href='https://shapez.mod.io'>here</a>",
            "When holding shift while placing a belt, the indicator now becomes red when crossing buildings",
            "Lots of performance improvements, leading to up to 50% more FPS",
        ],
    },
    Release {
        version: "1.4.4",
        date: "29.08.2021",
        entries: &[
            "Hotfix: Fixed the balancer not distributing items evenly, caused by the 1.4.3 update. Sorry for any inconveniences!",
        ],
    },
    Release {
        version: "1.4.3",
        date: "28.08.2021",
        entries: &[
            "You can now hold 'ALT' while hovering a building to see its output! (Thanks to Sense101) (PS: There is now a setting to have it always on!)",
            "The map overview should now be much more performant! As a consequence, you can now zoom out farther! (Thanks to PFedak)",
            "Puzzle DLC: There is now a 'next puzzle' button!",
            "Puzzle DLC: There is now a search function!",
            "Edit signal dialog now has the previous signal filled (Thanks to EmeraldBlock)",
            "Further performance improvements (Thanks to PFedak)",
            "Improved puzzle validation (Thanks to Sense101)",
            "Input fields in dialogs should now automatically focus",
            "Fix selected building being deselected at level up (Thanks to EmeraldBlock)",
            "Updated translations",
        ],
    },
    Release {
        version: "1.4.2",
        date: "24.06.2021",
        entries: &[
            "Puzzle DLC: Goal acceptors now reset after getting no items for a while (This should prevent being able to 'cheat' puzzles) (by Sense101)",
            "Puzzle DLC: Added button to clear all buildings / reset the puzzle (by Sense101)",
            "Puzzle DLC: Allow copy-paste in puzzle mode (by Sense101)",
            "Fixed level achievements being given on the wrong level (by DJ1TJOO)",
            "Fixed blueprint not properly clearing on right click",
            "Updated translations",
        ],
    },
    Release {
        version: "1.4.1",
        date: "22.06.2021",
        entries: &[
            "The <a href='https://store.steampowered.com/app/1625400/shapezio__Puzzle_DLC/?utm_medium=changelog' target='_blank'>Puzzle DLC</a> is now available on Steam!",
            "The <a href='https://store.steampowered.com/app/1573840/shapezio_Soundtrack/?utm_medium=changelog' target='_blank'>Soundtrack</a> is now also available to wishlist and will be released within the next days, including the new music from the Puzzle DLC!",
        ],
    },
    Release {
        version: "1.4.0",
        date: "04.06.2021",
        entries: &[
            "Belts in blueprints should now always paste correctly",
            "You can now clear belts by selecting them and then pressing 'B'",
            "Preparations for the <a href='https://store.steampowered.com/app/1625400/shapezio__Puzzle_DLC/?utm_medium=changelog2' target='_blank'>Puzzle DLC</a>, coming June 22nd!",
        ],
    },
    Release {
        version: "1.3.1",
        date: "16.04.2021",
        entries: &[
            "Fixed savegames getting corrupt in rare conditions",
            "Fixed game crashing sometimes since the achievements update",
        ],
    },
    Release {
        version: "1.3.0",
        date: "12.03.2020",
        entries: &[
            "There are now <strong>45 Steam Achievements!</strong>",
            "Fixed constant signals being editable from the regular layer",
            "Fixed items still overlapping sometimes between buildings and belts",
            "The game is now available in finnish, italian, romanian and ukrainian! (Thanks to all contributors!)",
            "Updated translations (Thanks to all contributors!)",
        ],
    },
    Release {
        version: "1.2.2",
        date: "07.12.2020",
        entries: &[
            "Fix item readers and some other buildings slowing up belts, especially if they stalled (inspired by Keterr's fix)",
            "Added the ability to edit constant signals by left clicking them",
            "Prevent items from being rendered on each other when a belt stalls (inspired by Keterr)",
            "You can now add markers in the wire layer (partially by daanbreur)",
            "Allow to cycle backwards in the toolbar with SHIFT + Tab (idea by EmeraldBlock)",
            "Allow to cycle variants backwards with SHIFT + T",
            "Upgrade numbers now use roman numerals until tier 50 (by LeopoldTal)",
            "Add button to unpin shapes from the left side (by artemisSystem)",
            "Fix middle mouse button also placing blueprints (by Eiim)",
            "Hide wires grid when using the 'Disable Grid' setting (by EmeraldBlock)",
            "Fix UI using multiple different save icons",
            "Updated translations (Thanks to all contributors!)",
        ],
    },
    Release {
        version: "1.2.1",
        date: "31.10.2020",
        entries: &[
            "Fixed stacking bug for level 26 which required restarting the game",
            "Fix reward notification being too long sometimes (by LeopoldTal)",
            "Use locale decimal separator on belt reader display (by LeopoldTal)",
            "Vastly improved performance when saving games (by LeopoldTal)",
            "Prevent some antivirus programs blocking the opening of external links (by LeopoldTal)",
            "Match tutorials to the correct painter variants (by LeopoldTal)",
            "Prevent throughput goals containing fractional numbers (by CEbbinghaus)",
            "Updated translations and added Hungarian",
        ],
    },
    Release {
        version: "1.2.0",
        date: "09.10.2020",
        entries: &[
            "⚠️⚠️This update is HUGE, view the full changelog <a href='https://shapez.io/wires/' target='_blank'>here</a>! ⚠️⚠️",
        ],
    },
    Release {
        version: "1.1.18",
        date: "27.06.2020",
        entries: &[
            "Huge performance improvements - up to double fps and tick-rate! This will wipe out all current items on belts.",
            "Reduce story shapes required until unlocking blueprints",
            "Allow clicking on variants to select them",
            "Add 'copy key' button to shape viewer",
            "Add more FPS to the belt animation and fix belt animation seeming to go 'backwards' on high belt speeds",
            "Fix deconstruct sound being played when right clicking hub",
            "Allow clicking 'Q' over a shape or color patch to automatically select the miner building (by Gerdon262)",
            "Update belt placement performance on huge factories (by Phlosioneer)",
            "Fix duplicate waypoints with a shape not rendering (by hexy)",
            "Fix smart tunnel placement deleting wrong tunnels (by mordof)",
            "Add setting (on by default) to store the last used rotation per building instead of globally storing it (by Magos)",
            "Added chinese (traditional) translation",
            "Updated translations",
        ],
    },
    Release {
        version: "1.1.17",
        date: "22.06.2020",
        entries: &[
            "Color blind mode! You can now activate it in the settings and it will show you which color is below your cursor (Either resource or on the belt)",
            "Add info buttons to all shapes so you can figure out how they are built! (And also, which colors they have)",
            "Allow configuring autosave interval and disabling it in the settings",
            "The smart-tunnel placement has been reworked to properly replace belts. Thus the setting has been turned on again by default",
            "The soundtrack now has a higher quality on the standalone version than the web version",
            "Add setting to disable cut/delete warnings (by hexy)",
            "Fix bug where belts in blueprints don't orient correctly (by hexy)",
            "Fix camera moving weird after dragging and holding (by hexy)",
            "Fix keybinding for pipette showing while pasting blueprints",
            "Improve visibility of shape background in dark mode",
            "Added sound when destroying a building",
            "Added swedish translation",
            "Update tutorial image for tier 2 tunnels to explain mix/match (by jimmyshadow1)",
        ],
    },
    Release {
        version: "1.1.16",
        date: "21.06.2020",
        entries: &[
            "You can now pickup buildings below your cursor with 'Q'!",
            "The game soundtrack has been extended! There are now 4 songs with over 13 minutes of playtime from <a href='https://soundcloud.com/pettersumelius' target='blank'>Peppsen</a>!",
            "Refactor keybindings overlay to show more appropriate keybindings",
            "Show keybindings for area-select in the upper left instead",
            "Automatically deselect area when selecting a new building",
            "Raise markers limit from 14 characters to 71 (by Joker-vD)",
            "Optimize performance by caching extractor items (by Phlosioneer)",
            "Added setting to enable compact building infos, which only show ratios and hide the image / description",
            "Apply dark theme to menu as well (by dengr1065)",
            "Fix belt planner not placing the last belt",
            "Fix buildings getting deleted when right clicking while placing a blueprint",
            "Fix for exporting screenshots for huge bases (It was showing an empty file) (by xSparfuchs)",
            "Fix buttons not responding when using right click directly after left click (by davidburhans)",
            "Fix hub marker being hidden by building info panel",
            "Disable dialog background blur since it can cause performance issues",
            "Added simplified chinese translations",
            "Update translations (Thanks to all translators!)",
        ],
    },
    Release {
        version: "1.1.15",
        date: "17.06.2020",
        entries: &[
            "You can now place straight belts (and tunnels) by holding SHIFT! (For you, @giantwaffle ❤️)",
            "Added continue button to main menu and add separate 'New game' button (by jaysc)",
            "Added setting to disable smart tunnel placement introduced with the last update",
            "Added setting to disable vignette",
            "Update translations",
        ],
    },
    Release {
        version: "1.1.14",
        date: "16.06.2020",
        entries: &[
            "There is now an indicator (compass) to the HUB for the HUB Marker!",
            "You can now include shape short keys in markers to render shape icons instead of text!",
            "Added mirrored variant of the painter",
            "When placing tunnels, unnecessary belts inbetween are now removed!",
            "You can now drag tunnels and they will automatically expand! (Just try it out, its intuitive)",
        ],
    },
    Release {
        version: "1.1.13",
        date: "15.06.2020",
        entries: &[
            "Added shift modifier for faster pan (by jaysc)",
            "Added Japanese translations",
            "Added Portuguese (Portugal) translations",
            "Updated icon for Spanish (Latin America) - It was showing a Spanish flag before",
            "Updated existing translations",
        ],
    },
    Release {
        version: "1.1.12",
        date: "14.06.2020",
        entries: &[
            "Huge performance improvements! The game should now run up to 60% faster!",
            "Added norwegian translation",
        ],
    },
    Release {
        version: "1.1.11",
        date: "13.06.2020",
        entries: &[
            "Pinned shapes are now smart, they dynamically update their goal and also unpin when no longer required. Completed objectives are now rendered transparent.",
            "You can now cut areas, and also paste the last blueprint again! (by hexy)",
            "You can now export your whole base as an image by pressing F3!",
            "Improve upgrade number rounding, so there are no goals like '37.4k', instead it will now be '35k'",
            "You can now configure the camera movement speed when using WASD (by mini-bomba)",
            "Selecting an area now is relative to the world and thus does not move when moving the screen (by Dimava)",
            "Allow higher tick-rates up to 500hz (This will burn your PC!)",
            "Fix bug regarding number rounding",
            "Fix dialog text being hardly readable in dark theme",
            "Fix app not starting when the savegames were corrupted - there is now a better error message as well.",
            "Further translation updates - Big thanks to all contributors!",
        ],
    },
    Release {
        version: "1.1.10",
        date: "12.06.2020",
        entries: &[
            "There are now linux builds on steam! Please report any issues in the Discord!",
            "Steam cloud saves are now available!",
            "Added and update more translations (Big thank you to all translators!)",
            "Prevent invalid connection if existing underground tunnel entrance exists (by jaysc)",
        ],
    },
    Release {
        version: "1.1.9",
        date: "11.06.2020",
        entries: &[
            "Support for translations! Interested in helping out? Check out the <a target='_blank'  href='https://github.com/tobspr/shapez.io/tree/master/translations'>translation guide</a>!",
            "Update stacker artwork to clarify how it works",
            "Update keybinding hints on the top left to be more accurate",
            "Make it more clear when blueprints are unlocked when trying to use them",
            "Fix pinned shape icons not being visible in dark mode",
            "Fix being able to select buildings via hotkeys in map overview mode",
            "Make shapes unpinnable in the upgrades tab (By hexy)",
        ],
    },
    Release {
        version: "1.1.8",
        date: "07.06.2020",
        entries: &[
            "You can now purchase the standalone on steam! <a href='https://steam.shapez.io' target='blank'>View steam page</a>",
            "Added ability to create markers in the demo, but only two.",
            "Contest #01 has ended! I'll now work through the entries, select the 5 I like most and present them to the community to vote for!",
        ],
    },
    Release {
        version: "1.1.7",
        date: "04.06.2020",
        entries: &["HOTFIX: Fix savegames not showing up on the standalone version"],
    },
    Release {
        version: "1.1.6",
        date: "04.06.2020",
        entries: &[
            "The steam release will happen on the <strong>7th of June</strong> - Be sure to add it to your wishlist! <a href='https://steam.shapez.io' target='blank'>View on steam</a>",
            "Fixed level complete dialog being blurred when the shop was opened before",
            "Standalone: Increased icon visibility for windows builds",
            "Web version: Fixed firefox not loading the game when browsing in private mode",
        ],
    },
    Release {
        version: "1.1.5",
        date: "03.06.2020",
        entries: &["Added weekly contests!"],
    },
    Release {
        version: "1.1.4",
        date: "01.06.2020",
        entries: &[
            "Add 'interactive' tutorial for the first level to improve onboarding experience",
        ],
    },
    Release {
        version: "1.1.3",
        date: "01.06.2020",
        entries: &[
            "Added setting to configure zoom / mouse wheel / touchpad sensitivity",
            "Fix belts being too slow when copied via blueprint (by Dimava)",
            "Allow binding mouse buttons to actions (by Dimava)",
            "Increase readability of certain HUD elements",
        ],
    },
    Release {
        version: "1.1.2",
        date: "30.05.2020",
        entries: &[
            "The official trailer is now ready! Check it out <a href='https://www.youtube.com/watch?v=KyorY1uIqiQ' target='_blank'>here</a>!",
            "The <a href='https://steam.shapez.io' target='_blank'>steam page</a> is now live!",
            "Experimental linux builds are now available! Please give me feedback on them in the Discord",
            "Allow hovering pinned shapes to enlarge them",
            "Allow deselecting blueprints with right click and 'Q'",
            "Move default key for deleting from 'X' to 'DEL'",
            "Show confirmation when deleting more than 100 buildings",
            "Reintroduce 'SPACE' keybinding to center on map",
            "Improved keybinding hints",
            "Fixed some keybindings showing as 'undefined'",
        ],
    },
    Release {
        version: "1.1.1",
        date: "28.05.2020",
        entries: &["Fix crash when 'Show Hints' setting was turned off"],
    },
    Release {
        version: "1.1.0",
        date: "28.05.2020",
        entries: &[
            "BLUEPRINTS! They are unlocked at level 12 and cost a special shape to build.",
            "MAP MARKERS! Press 'M' to create a waypoint and be able to jump to it",
            "Savegame levels are now shown in the main menu. For existing games, save them again to make the level show up.",
            "Allow holding SHIFT to rotate counter clockwise",
            "Added confirmation when deleting more than 500 buildings at a time",
            "Added background to toolbar to increase contrast",
            "Further decerase requirements of first levels",
            "Pinned shapes now are saved",
            "Allow placing extractors anywhere again, but they don't work at all if not placed on a resource",
            "Show dialog explaining some keybindings after completing level 4",
            "Fix keys being stuck when opening a dialog",
            "Swapped shape order for painting upgrades",
            "Allow changing all keybindings, including CTRL, ALT and SHIFT (by Dimava)",
            "Fix cycling through keybindings selecting locked buildings as well (by Dimava)",
            "There is now a github action, checking all pull requests with eslint. (by mrHedgehog)",
        ],
    },
    Release {
        version: "1.0.4",
        date: "26.05.2020",
        entries: &[
            "Reduce cost of first painting upgrade, and change 'Shape Processing' to 'Cutting, Rotating & Stacking'",
            "Add dialog after completing level 2 to check out the upgrades tab.",
            "Allow changing the keybindings in the demo version",
        ],
    },
    Release {
        version: "1.0.3",
        date: "24.05.2020",
        entries: &[
            "Reduced the amount of shapes required for the first 5 levels to make it easier to get into the game.",
        ],
    },
    Release {
        version: "1.0.2",
        date: "23.05.2020",
        entries: &[
            "Introduced changelog",
            "Removed 'early access' label because the game isn't actually early access - its in a pretty good state already! (No worries, a lot more updates will follow!)",
            "Added a 'Show hint' button which shows a small video for almost all levels to help out",
            "Now showing proper descriptions when completing levels, with instructions on what the gained reward does.",
            "Show a landing page on mobile devices about the game not being ready to be played on mobile yet",
            "Fix painters and mixers being affected by the shape processors upgrade and not the painter one",
            "Added 'multiplace' setting which is equivalent to holding SHIFT all the time",
            "Added keybindings to zoom in / zoom out",
            "Tunnels now also show connection lines to tunnel exits, instead of just tunnel entries",
            "Lots of minor fixes and improvements",
        ],
    },
    Release {
        version: "1.0.1",
        date: "21.05.2020",
        entries: &["Initial release!"],
    },
];

#[cfg(test)]
mod tests {
    use super::*;
    use crate::about::{SpanKind, rich_spans};

    #[test]
    fn changelog_matches_the_original() {
        assert_eq!(CHANGELOG.len(), 39);
        assert_eq!(CHANGELOG[0].version, "1.5.7");
        assert_eq!(CHANGELOG[0].date, "28.04.2026");
        assert_eq!(CHANGELOG.last().map(|r| r.version), Some("1.0.1"));
        assert!(CHANGELOG.iter().all(|r| !r.entries.is_empty()));
    }

    #[test]
    fn every_entry_renders_without_tags() {
        for release in CHANGELOG {
            for entry in release.entries {
                let spans = rich_spans(entry);
                assert!(!spans.is_empty(), "{entry}");
                assert!(spans.iter().all(|(text, _)| !text.contains('<')), "{entry}");
            }
        }
        let links = rich_spans(CHANGELOG[0].entries[0]);
        assert!(links.contains(&("Click here".to_string(), SpanKind::Link)));
    }
}
