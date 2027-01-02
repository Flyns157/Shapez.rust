//! Touches réassignables (port de `KEYMAPPINGS` dans `game/key_action_mapper.js` et des
//! surcharges `keybindingOverrides` des paramètres).
//!
//! Les touches sont physiques (`KeyCode`) : la touche à la place du W sur un clavier
//! QWERTY reste « monter » quel que soit l'agencement. Leur libellé suit l'agencement dès
//! que la touche a été tapée une fois (`KeyboardInput::logical_key`) ; avant, c'est le
//! nom QWERTY.
//!
//! Les modificateurs (Maj, Ctrl, Alt) sont assignables ; une touche gauche vaut aussi
//! pour sa jumelle de droite, et Ctrl pour Cmd (Super) sur macOS.
//!
//! Les raccourcis d'édition (copier, couper, coller, annuler, rétablir) se tapent avec
//! Ctrl (ou Cmd), qui reste fixe ; seule leur lettre se réassigne. Tant qu'elle ne l'est
//! pas, la lettre suit l'agencement (Ctrl+Z annule aussi sur un AZERTY), comme les
//! `keyCode` du navigateur dans l'original.
//!
//! Restent fixes, comme `back` (`builtin`) dans l'original : Échap et Entrée.

use std::{
    collections::{BTreeMap, HashMap},
    sync::{OnceLock, RwLock},
};

use bevy::{
    input::{
        ButtonState,
        keyboard::{Key, KeyboardInput},
    },
    prelude::*,
};
use shapez_sim::building::BuildingKind;

use crate::{i18n, persistence::settings::Settings};

/// Catégories de l'écran des touches (`keybindings.categoryLabels`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Category {
    /// Touches valables partout, menus compris (`general` de `KEYMAPPINGS`).
    General,
    Ingame,
    Navigation,
    Buildings,
    Placement,
    MassSelect,
    PlacementModifiers,
}

impl Category {
    pub const fn id(self) -> &'static str {
        match self {
            Self::General => "general",
            Self::Ingame => "ingame",
            Self::Navigation => "navigation",
            Self::Buildings => "buildings",
            Self::Placement => "placement",
            Self::MassSelect => "massSelect",
            Self::PlacementModifiers => "placementModifiers",
        }
    }
}

/// Une action réassignable ; `id()` est l'identifiant du JS, ou un identifiant propre
/// au portage pour les actions que l'original n'a pas ([`Action::is_port_only`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Action {
    /// Portage : passer en plein écran ou en sortir (le réglage « Plein écran »).
    ToggleFullscreen,
    MenuOpenShop,
    MenuOpenStats,
    /// Portage : ouvrir la collection de plans.
    MenuOpenBlueprints,
    /// Portage : ouvrir les plans épinglés, là où le réglage `blueprintAccess` les met.
    OpenPinnedBlueprints,
    /// Portage : prendre en main le plan épinglé à cet emplacement, de 0 à 8.
    BlueprintPin(u8),
    ToggleHud,
    ExportScreenshot,
    ToggleFpsInfo,
    SwitchLayers,
    ShowShapeTooltip,
    /// Portage : mettre la partie en pause ou la reprendre.
    TogglePause,
    /// Portage : vitesse suivante (mode créatif).
    CycleGameSpeed,
    /// Portage : reculer d'un tick (mode créatif).
    StepTickBack,
    /// Portage : avancer d'un tick (mode créatif).
    StepTickForward,
    /// Portage : reculer de dix ticks (mode créatif).
    StepTenTicksBack,
    /// Portage : avancer de dix ticks (mode créatif).
    StepTenTicksForward,
    /// Portage : vitesse x0,1 (mode créatif).
    SpeedTenth,
    /// Portage : vitesse x0,5 (mode créatif).
    SpeedHalf,
    /// Portage : vitesse normale (mode créatif).
    SpeedNormal,
    /// Portage : vitesse x2 (mode créatif).
    SpeedDouble,
    /// Portage : vitesse x4 (mode créatif).
    SpeedQuadruple,
    MapMoveUp,
    MapMoveRight,
    MapMoveDown,
    MapMoveLeft,
    MapMoveFaster,
    CenterMap,
    MapZoomIn,
    MapZoomOut,
    CreateMarker,
    /// Portage : revenir où était la vue avant la dernière balise utilisée (mode créatif).
    ReturnFromMarker,
    Building(BuildingKind),
    Pipette,
    RotateWhilePlacing,
    RotateInverseModifier,
    RotateToUp,
    RotateToDown,
    RotateToRight,
    RotateToLeft,
    CycleBuildingVariants,
    CycleBuildings,
    SwitchDirectionLockSide,
    CopyWireValue,
    /// Portage : supprimer ce que survole le curseur, touche maintenue.
    DestroyUnderCursor,
    MassSelectStart,
    MassSelectSelectMultiple,
    /// Portage : étendre la sélection aux deux calques (mod « Multi Layer
    /// Copy/Blueprint »).
    MassSelectAllLayers,
    /// Portage : avec un clic gauche, sélectionner tout le convoyeur ou tout le câble.
    MassSelectLine,
    MassSelectCopy,
    MassSelectCut,
    MassSelectClear,
    /// Portage : inverser la couleur des câbles sélectionnés (mode créatif).
    MassSelectInvertWires,
    ConfirmMassDelete,
    PasteLastBlueprint,
    /// Portage : annuler.
    Undo,
    /// Portage : rétablir.
    Redo,
    LockBeltDirection,
    PlacementDisableAutoOrientation,
    PlaceMultiple,
    PlaceInverse,
}

/// Bâtiments des barres d'outils, dans l'ordre du JS.
const BUILDINGS: [BuildingKind; 24] = {
    use BuildingKind as K;
    [
        K::Belt,
        K::Balancer,
        K::UndergroundBelt,
        K::Miner,
        K::Cutter,
        K::Rotater,
        K::Stacker,
        K::Mixer,
        K::Painter,
        K::Trash,
        K::Storage,
        K::Reader,
        K::Lever,
        K::Filter,
        K::Display,
        K::ItemProducer,
        K::Wire,
        K::WireTunnel,
        K::ConstantSignal,
        K::LogicGate,
        K::VirtualProcessor,
        K::Analyzer,
        K::Comparator,
        K::Transistor,
    ]
};

impl Action {
    /// Toutes les actions, dans l'ordre de l'écran des touches.
    pub fn all() -> impl Iterator<Item = Self> {
        use Action as A;
        [
            A::ToggleFullscreen,
            A::MenuOpenShop,
            A::MenuOpenStats,
            A::MenuOpenBlueprints,
            A::OpenPinnedBlueprints,
            A::BlueprintPin(0),
            A::BlueprintPin(1),
            A::BlueprintPin(2),
            A::BlueprintPin(3),
            A::BlueprintPin(4),
            A::BlueprintPin(5),
            A::BlueprintPin(6),
            A::BlueprintPin(7),
            A::BlueprintPin(8),
            A::ToggleHud,
            A::ExportScreenshot,
            A::ToggleFpsInfo,
            A::SwitchLayers,
            A::ShowShapeTooltip,
            A::TogglePause,
            A::CycleGameSpeed,
            A::StepTickBack,
            A::StepTickForward,
            A::StepTenTicksBack,
            A::StepTenTicksForward,
            A::SpeedTenth,
            A::SpeedHalf,
            A::SpeedNormal,
            A::SpeedDouble,
            A::SpeedQuadruple,
            A::MapMoveUp,
            A::MapMoveRight,
            A::MapMoveDown,
            A::MapMoveLeft,
            A::MapMoveFaster,
            A::CenterMap,
            A::MapZoomIn,
            A::MapZoomOut,
            A::CreateMarker,
            A::ReturnFromMarker,
        ]
        .into_iter()
        .chain(BUILDINGS.into_iter().map(A::Building))
        .chain([
            A::Pipette,
            A::RotateWhilePlacing,
            A::RotateInverseModifier,
            A::RotateToUp,
            A::RotateToDown,
            A::RotateToRight,
            A::RotateToLeft,
            A::CycleBuildingVariants,
            A::CycleBuildings,
            A::SwitchDirectionLockSide,
            A::CopyWireValue,
            A::DestroyUnderCursor,
            A::MassSelectStart,
            A::MassSelectSelectMultiple,
            A::MassSelectAllLayers,
            A::MassSelectLine,
            A::MassSelectCopy,
            A::MassSelectCut,
            A::MassSelectClear,
            A::MassSelectInvertWires,
            A::ConfirmMassDelete,
            A::PasteLastBlueprint,
            A::Undo,
            A::Redo,
            A::LockBeltDirection,
            A::PlacementDisableAutoOrientation,
            A::PlaceMultiple,
            A::PlaceInverse,
        ])
    }

    pub const fn id(self) -> &'static str {
        match self {
            Self::ToggleFullscreen => "toggleFullscreen",
            Self::MenuOpenShop => "menuOpenShop",
            Self::MenuOpenStats => "menuOpenStats",
            Self::MenuOpenBlueprints => "menuOpenBlueprints",
            Self::OpenPinnedBlueprints => "openPinnedBlueprints",
            Self::BlueprintPin(pin) => match pin {
                0 => "blueprintPin1",
                1 => "blueprintPin2",
                2 => "blueprintPin3",
                3 => "blueprintPin4",
                4 => "blueprintPin5",
                5 => "blueprintPin6",
                6 => "blueprintPin7",
                7 => "blueprintPin8",
                _ => "blueprintPin9",
            },
            Self::ToggleHud => "toggleHud",
            Self::ExportScreenshot => "exportScreenshot",
            Self::ToggleFpsInfo => "toggleFPSInfo",
            Self::SwitchLayers => "switchLayers",
            Self::ShowShapeTooltip => "showShapeTooltip",
            Self::TogglePause => "togglePause",
            Self::CycleGameSpeed => "cycleGameSpeed",
            Self::StepTickBack => "stepTickBack",
            Self::StepTickForward => "stepTickForward",
            Self::StepTenTicksBack => "stepTenTicksBack",
            Self::StepTenTicksForward => "stepTenTicksForward",
            Self::SpeedTenth => "speedTenth",
            Self::SpeedHalf => "speedHalf",
            Self::SpeedNormal => "speedNormal",
            Self::SpeedDouble => "speedDouble",
            Self::SpeedQuadruple => "speedQuadruple",
            Self::MapMoveUp => "mapMoveUp",
            Self::MapMoveRight => "mapMoveRight",
            Self::MapMoveDown => "mapMoveDown",
            Self::MapMoveLeft => "mapMoveLeft",
            Self::MapMoveFaster => "mapMoveFaster",
            Self::CenterMap => "centerMap",
            Self::MapZoomIn => "mapZoomIn",
            Self::MapZoomOut => "mapZoomOut",
            Self::CreateMarker => "createMarker",
            Self::ReturnFromMarker => "returnFromMarker",
            Self::Building(kind) => kind.js_id(),
            Self::Pipette => "pipette",
            Self::RotateWhilePlacing => "rotateWhilePlacing",
            Self::RotateInverseModifier => "rotateInverseModifier",
            Self::RotateToUp => "rotateToUp",
            Self::RotateToDown => "rotateToDown",
            Self::RotateToRight => "rotateToRight",
            Self::RotateToLeft => "rotateToLeft",
            Self::CycleBuildingVariants => "cycleBuildingVariants",
            Self::CycleBuildings => "cycleBuildings",
            Self::SwitchDirectionLockSide => "switchDirectionLockSide",
            Self::CopyWireValue => "copyWireValue",
            Self::DestroyUnderCursor => "destroyUnderCursor",
            Self::MassSelectStart => "massSelectStart",
            Self::MassSelectSelectMultiple => "massSelectSelectMultiple",
            Self::MassSelectAllLayers => "massSelectAllLayers",
            Self::MassSelectLine => "massSelectLine",
            Self::MassSelectCopy => "massSelectCopy",
            Self::MassSelectCut => "massSelectCut",
            Self::MassSelectClear => "massSelectClear",
            Self::MassSelectInvertWires => "massSelectInvertWires",
            Self::ConfirmMassDelete => "confirmMassDelete",
            Self::PasteLastBlueprint => "pasteLastBlueprint",
            Self::Undo => "undo",
            Self::Redo => "redo",
            Self::LockBeltDirection => "lockBeltDirection",
            Self::PlacementDisableAutoOrientation => "placementDisableAutoOrientation",
            Self::PlaceMultiple => "placeMultiple",
            Self::PlaceInverse => "placeInverse",
        }
    }

    pub fn from_id(id: &str) -> Option<Self> {
        Self::all().find(|a| a.id() == id)
    }

    pub const fn category(self) -> Category {
        match self {
            Self::ToggleFullscreen => Category::General,
            Self::MenuOpenShop
            | Self::MenuOpenStats
            | Self::MenuOpenBlueprints
            | Self::OpenPinnedBlueprints
            | Self::BlueprintPin(_)
            | Self::ToggleHud
            | Self::ExportScreenshot
            | Self::ToggleFpsInfo
            | Self::SwitchLayers
            | Self::ShowShapeTooltip
            | Self::TogglePause
            | Self::CycleGameSpeed
            | Self::StepTickBack
            | Self::StepTickForward
            | Self::StepTenTicksBack
            | Self::StepTenTicksForward
            | Self::SpeedTenth
            | Self::SpeedHalf
            | Self::SpeedNormal
            | Self::SpeedDouble
            | Self::SpeedQuadruple => Category::Ingame,
            Self::MapMoveUp
            | Self::MapMoveRight
            | Self::MapMoveDown
            | Self::MapMoveLeft
            | Self::MapMoveFaster
            | Self::CenterMap
            | Self::MapZoomIn
            | Self::MapZoomOut
            | Self::CreateMarker
            | Self::ReturnFromMarker => Category::Navigation,
            Self::Building(_) => Category::Buildings,
            Self::Pipette
            | Self::RotateWhilePlacing
            | Self::RotateInverseModifier
            | Self::RotateToUp
            | Self::RotateToDown
            | Self::RotateToRight
            | Self::RotateToLeft
            | Self::CycleBuildingVariants
            | Self::CycleBuildings
            | Self::SwitchDirectionLockSide
            | Self::CopyWireValue
            | Self::DestroyUnderCursor => Category::Placement,
            Self::MassSelectStart
            | Self::MassSelectSelectMultiple
            | Self::MassSelectAllLayers
            | Self::MassSelectLine
            | Self::MassSelectCopy
            | Self::MassSelectCut
            | Self::MassSelectClear
            | Self::MassSelectInvertWires
            | Self::ConfirmMassDelete
            | Self::PasteLastBlueprint
            | Self::Undo
            | Self::Redo => Category::MassSelect,
            Self::LockBeltDirection
            | Self::PlacementDisableAutoOrientation
            | Self::PlaceMultiple
            | Self::PlaceInverse => Category::PlacementModifiers,
        }
    }

    /// Action propre au portage, absente de `KEYMAPPINGS` : son titre est sous
    /// `port.keybindings.mappings`.
    pub const fn is_port_only(self) -> bool {
        matches!(
            self,
            Self::ToggleFullscreen
                | Self::MenuOpenBlueprints
                | Self::OpenPinnedBlueprints
                | Self::BlueprintPin(_)
                | Self::TogglePause
                | Self::CycleGameSpeed
                | Self::StepTickBack
                | Self::StepTickForward
                | Self::StepTenTicksBack
                | Self::StepTenTicksForward
                | Self::SpeedTenth
                | Self::SpeedHalf
                | Self::SpeedNormal
                | Self::SpeedDouble
                | Self::SpeedQuadruple
                | Self::ReturnFromMarker
                | Self::DestroyUnderCursor
                | Self::MassSelectAllLayers
                | Self::MassSelectLine
                | Self::MassSelectInvertWires
                | Self::Undo
                | Self::Redo
        )
    }

    /// Raccourci d'édition tapé avec Ctrl (ou Cmd) : la lettre par défaut, qui suit
    /// l'agencement tant que la touche n'a pas été réassignée.
    pub const fn shortcut_letter(self) -> Option<char> {
        match self {
            Self::MassSelectCopy => Some('c'),
            Self::MassSelectCut => Some('x'),
            Self::PasteLastBlueprint => Some('v'),
            Self::Undo => Some('z'),
            Self::Redo => Some('y'),
            _ => None,
        }
    }

    /// Touche par défaut du JS ; pour les actions du portage, celle qu'il utilisait
    /// avant qu'elles soient réassignables.
    pub const fn default_key(self) -> KeyCode {
        use BuildingKind as K;
        use KeyCode as C;
        match self {
            Self::ToggleFullscreen => C::F11,
            Self::MenuOpenShop => C::KeyF,
            Self::MenuOpenStats => C::KeyG,
            Self::MenuOpenBlueprints => C::KeyJ,
            Self::OpenPinnedBlueprints => C::Backquote,
            // Les chiffres du clavier principal sont aux bâtiments.
            Self::BlueprintPin(pin) => match pin {
                0 => C::Numpad1,
                1 => C::Numpad2,
                2 => C::Numpad3,
                3 => C::Numpad4,
                4 => C::Numpad5,
                5 => C::Numpad6,
                6 => C::Numpad7,
                7 => C::Numpad8,
                _ => C::Numpad9,
            },
            Self::ToggleHud => C::F2,
            Self::ExportScreenshot => C::F3,
            Self::ToggleFpsInfo => C::F4,
            Self::SwitchLayers => C::KeyE,
            Self::ShowShapeTooltip => C::AltLeft,
            // Espace recentre la carte, comme dans l'original.
            Self::TogglePause => C::KeyK,
            // Tab est à `cycleBuildings` dans l'original.
            Self::CycleGameSpeed => C::KeyH,
            Self::StepTickBack => C::Comma,
            Self::StepTickForward => C::Period,
            Self::StepTenTicksBack => C::BracketLeft,
            Self::StepTenTicksForward => C::BracketRight,
            Self::SpeedTenth => C::F6,
            Self::SpeedHalf => C::F7,
            Self::SpeedNormal => C::F8,
            Self::SpeedDouble => C::F9,
            Self::SpeedQuadruple => C::F10,
            Self::MapMoveUp => C::KeyW,
            Self::MapMoveRight => C::KeyD,
            Self::MapMoveDown => C::KeyS,
            Self::MapMoveLeft => C::KeyA,
            Self::CenterMap => C::Space,
            // `KEYCODES.Plus` (187) est la touche `=` / `+` du clavier principal.
            Self::MapZoomIn => C::Equal,
            Self::MapZoomOut => C::Minus,
            Self::CreateMarker => C::KeyM,
            Self::ReturnFromMarker => C::Backspace,
            Self::Building(kind) => match kind {
                K::Belt | K::Wire => C::Digit1,
                K::Balancer | K::WireTunnel => C::Digit2,
                K::UndergroundBelt | K::ConstantSignal => C::Digit3,
                K::Miner | K::LogicGate => C::Digit4,
                K::Cutter | K::VirtualProcessor => C::Digit5,
                K::Rotater | K::Analyzer => C::Digit6,
                K::Stacker | K::Comparator => C::Digit7,
                K::Mixer | K::Transistor => C::Digit8,
                K::Painter => C::Digit9,
                K::Trash => C::Digit0,
                K::Storage => C::KeyY,
                K::Reader => C::KeyU,
                K::Lever => C::KeyI,
                K::Filter => C::KeyO,
                K::Display => C::KeyP,
                K::ItemProducer => C::KeyL,
                // Le hub n'est sur aucune barre d'outils.
                K::Hub => C::Unidentified(bevy::input::keyboard::NativeKeyCode::Unidentified),
            },
            Self::Pipette => C::KeyQ,
            Self::RotateWhilePlacing | Self::SwitchDirectionLockSide => C::KeyR,
            Self::MapMoveFaster
            | Self::RotateInverseModifier
            | Self::MassSelectSelectMultiple
            | Self::LockBeltDirection
            | Self::PlaceMultiple => C::ShiftLeft,
            Self::RotateToUp => C::ArrowUp,
            Self::RotateToDown => C::ArrowDown,
            Self::RotateToRight => C::ArrowRight,
            Self::RotateToLeft => C::ArrowLeft,
            Self::CycleBuildingVariants => C::KeyT,
            Self::CycleBuildings => C::Tab,
            Self::CopyWireValue => C::KeyZ,
            Self::PlacementDisableAutoOrientation => C::ControlLeft,
            Self::PlaceInverse | Self::MassSelectAllLayers | Self::MassSelectLine => C::AltLeft,
            Self::DestroyUnderCursor | Self::MassSelectCut => C::KeyX,
            Self::MassSelectStart => C::ControlLeft,
            Self::MassSelectCopy => C::KeyC,
            Self::MassSelectClear => C::KeyB,
            Self::MassSelectInvertWires => C::KeyN,
            Self::ConfirmMassDelete => C::Delete,
            Self::PasteLastBlueprint => C::KeyV,
            Self::Undo => C::KeyZ,
            Self::Redo => C::KeyY,
        }
    }

    /// Nom affiché (`keybindings.mappings.<id>`).
    pub fn title(self) -> String {
        if self.is_port_only() {
            i18n::t(&format!("port.keybindings.mappings.{}", self.id()))
        } else {
            i18n::t(&format!("keybindings.mappings.{}", self.id()))
        }
    }
}

/// Touches qu'on peut assigner, avec leur nom QWERTY (les modificateurs, Espace, Tab
/// et Retour arrière ont un nom traduit, voir [`key_label`]). Échap et Entrée gardent
/// leur rôle fixe ; les modificateurs de droite sont ramenés à ceux de gauche
/// ([`canonical`]). Les flèches s'écrivent en lettres : la police du jeu n'a pas les ⬆ ➡
/// de l'original.
const ASSIGNABLE: &[(KeyCode, &str)] = {
    use KeyCode as C;
    &[
        (C::ShiftLeft, "SHIFT"),
        (C::ControlLeft, "CTRL"),
        (C::AltLeft, "ALT"),
        (C::Space, "SPACE"),
        (C::Tab, "TAB"),
        (C::ArrowUp, "UP"),
        (C::ArrowDown, "DOWN"),
        (C::ArrowLeft, "LEFT"),
        (C::ArrowRight, "RIGHT"),
        (C::KeyA, "A"),
        (C::KeyB, "B"),
        (C::KeyC, "C"),
        (C::KeyD, "D"),
        (C::KeyE, "E"),
        (C::KeyF, "F"),
        (C::KeyG, "G"),
        (C::KeyH, "H"),
        (C::KeyI, "I"),
        (C::KeyJ, "J"),
        (C::KeyK, "K"),
        (C::KeyL, "L"),
        (C::KeyM, "M"),
        (C::KeyN, "N"),
        (C::KeyO, "O"),
        (C::KeyP, "P"),
        (C::KeyQ, "Q"),
        (C::KeyR, "R"),
        (C::KeyS, "S"),
        (C::KeyT, "T"),
        (C::KeyU, "U"),
        (C::KeyV, "V"),
        (C::KeyW, "W"),
        (C::KeyX, "X"),
        (C::KeyY, "Y"),
        (C::KeyZ, "Z"),
        (C::Digit0, "0"),
        (C::Digit1, "1"),
        (C::Digit2, "2"),
        (C::Digit3, "3"),
        (C::Digit4, "4"),
        (C::Digit5, "5"),
        (C::Digit6, "6"),
        (C::Digit7, "7"),
        (C::Digit8, "8"),
        (C::Digit9, "9"),
        (C::F1, "F1"),
        (C::F2, "F2"),
        (C::F3, "F3"),
        (C::F4, "F4"),
        (C::F5, "F5"),
        (C::F6, "F6"),
        (C::F7, "F7"),
        (C::F8, "F8"),
        (C::F9, "F9"),
        (C::F10, "F10"),
        (C::F11, "F11"),
        (C::F12, "F12"),
        (C::Numpad0, "NUM 0"),
        (C::Numpad1, "NUM 1"),
        (C::Numpad2, "NUM 2"),
        (C::Numpad3, "NUM 3"),
        (C::Numpad4, "NUM 4"),
        (C::Numpad5, "NUM 5"),
        (C::Numpad6, "NUM 6"),
        (C::Numpad7, "NUM 7"),
        (C::Numpad8, "NUM 8"),
        (C::Numpad9, "NUM 9"),
        (C::NumpadAdd, "+"),
        (C::NumpadSubtract, "-"),
        (C::NumpadMultiply, "*"),
        (C::NumpadDivide, "/"),
        (C::Delete, "DEL"),
        (C::Insert, "INS"),
        (C::Home, "HOME"),
        (C::End, "END"),
        (C::PageUp, "PGUP"),
        (C::PageDown, "PGDOWN"),
        (C::Backspace, "BACKSPACE"),
        (C::Minus, "-"),
        (C::Equal, "="),
        (C::Comma, ","),
        (C::Period, "."),
        (C::Slash, "/"),
        (C::Semicolon, ";"),
        (C::Quote, "'"),
        (C::BracketLeft, "["),
        (C::BracketRight, "]"),
        (C::Backslash, "\\"),
        (C::Backquote, "`"),
        (C::IntlBackslash, "<"),
    ]
};

/// Vrai si la touche peut être assignée à une action.
pub fn is_assignable(key: KeyCode) -> bool {
    ASSIGNABLE.iter().any(|&(k, _)| k == key)
}

/// Touche enregistrée pour une touche tapée : un modificateur de droite devient celui de
/// gauche, qui vaut pour les deux.
pub const fn canonical(key: KeyCode) -> KeyCode {
    match key {
        KeyCode::ShiftRight => KeyCode::ShiftLeft,
        KeyCode::ControlRight => KeyCode::ControlLeft,
        KeyCode::AltRight => KeyCode::AltLeft,
        other => other,
    }
}

/// Touches physiques qui comptent pour une touche assignée.
fn physical_keys(key: KeyCode) -> &'static [KeyCode] {
    use KeyCode as C;
    match key {
        C::ShiftLeft => &[C::ShiftLeft, C::ShiftRight],
        // Cmd sur macOS.
        C::ControlLeft => &[C::ControlLeft, C::ControlRight, C::SuperLeft, C::SuperRight],
        C::AltLeft => &[C::AltLeft, C::AltRight],
        _ => &[],
    }
}

/// Vrai si `test` l'est pour la touche ou l'une de ses jumelles.
fn any_physical(key: KeyCode, test: impl Fn(KeyCode) -> bool) -> bool {
    match physical_keys(key) {
        [] => test(key),
        keys => keys.iter().any(|&k| test(k)),
    }
}

/// Nom enregistré dans les paramètres (`KeyW`, `Digit1`, `F3`…).
pub fn key_name(key: KeyCode) -> String {
    format!("{key:?}")
}

pub fn key_from_name(name: &str) -> Option<KeyCode> {
    ASSIGNABLE
        .iter()
        .map(|&(k, _)| k)
        .find(|&k| key_name(k) == name)
}

/// Touches courantes et libellés appris de l'agencement.
#[derive(Debug, Default)]
struct State {
    overrides: HashMap<Action, KeyCode>,
    /// Lettre réellement imprimée sur la touche, apprise à la première frappe.
    learned: HashMap<KeyCode, String>,
}

fn global() -> &'static RwLock<State> {
    static STATE: OnceLock<RwLock<State>> = OnceLock::new();
    STATE.get_or_init(Default::default)
}

/// Surcharges lues des paramètres (identifiant JS → nom de touche) ; les entrées
/// inconnues sont ignorées.
pub fn parse_overrides(map: &BTreeMap<String, String>) -> HashMap<Action, KeyCode> {
    map.iter()
        .filter_map(|(id, key)| Some((Action::from_id(id)?, key_from_name(key)?)))
        .collect()
}

/// Enregistre une touche dans les surcharges ; la touche par défaut retire la surcharge.
pub fn set_key(settings: &mut Settings, action: Action, key: KeyCode) {
    if key == action.default_key() {
        settings.keybindings.remove(action.id());
    } else {
        settings
            .keybindings
            .insert(action.id().to_owned(), key_name(key));
    }
}

fn set_overrides(overrides: HashMap<Action, KeyCode>) {
    global()
        .write()
        .unwrap_or_else(|e| e.into_inner())
        .overrides = overrides;
}

/// Touche choisie par le joueur pour l'action, s'il l'a changée.
fn override_of(action: Action) -> Option<KeyCode> {
    global()
        .read()
        .unwrap_or_else(|e| e.into_inner())
        .overrides
        .get(&action)
        .copied()
}

/// Touche de l'action.
pub fn key(action: Action) -> KeyCode {
    override_of(action).unwrap_or_else(|| action.default_key())
}

pub fn just_pressed(keys: &ButtonInput<KeyCode>, action: Action) -> bool {
    any_physical(key(action), |k| keys.just_pressed(k))
}

pub fn just_released(keys: &ButtonInput<KeyCode>, action: Action) -> bool {
    any_physical(key(action), |k| keys.just_released(k))
}

/// Vrai si la touche physique tapée est celle de l'action ou l'une de ses jumelles,
/// pour les actions qui suivent la répétition du clavier (`repeated` du JS).
pub fn is_key_of(action: Action, typed: KeyCode) -> bool {
    any_physical(key(action), |k| k == typed)
}

pub fn pressed(keys: &ButtonInput<KeyCode>, action: Action) -> bool {
    key_pressed(keys, key(action))
}

/// Vrai si la touche assignable `key` ou l'une de ses jumelles est maintenue.
pub fn key_pressed(keys: &ButtonInput<KeyCode>, key: KeyCode) -> bool {
    any_physical(key, |k| keys.pressed(k))
}

/// Ctrl (ou Cmd) maintenu, pour les raccourcis d'édition. Un raccourci tapé très vite
/// peut relâcher Ctrl dans la même image que la lettre.
pub fn shortcut_modifier(keys: &ButtonInput<KeyCode>) -> bool {
    any_physical(KeyCode::ControlLeft, |k| {
        keys.pressed(k) || keys.just_released(k)
    })
}

/// Maj maintenue, pour Ctrl+Maj+Z (rétablir), convention fixe des logiciels.
pub fn shift_held(keys: &ButtonInput<KeyCode>) -> bool {
    key_pressed(keys, KeyCode::ShiftLeft)
}

/// Touche logique `c` (minuscule ou majuscule) enfoncée à cette image.
fn letter(letters: &ButtonInput<Key>, c: char) -> bool {
    let lower = Key::Character(c.to_ascii_lowercase().to_string().into());
    let upper = Key::Character(c.to_ascii_uppercase().to_string().into());
    letters.just_pressed(lower) || letters.just_pressed(upper)
}

/// Lettre d'un raccourci d'édition ([`Action::shortcut_letter`]) enfoncée à cette
/// image, sans regarder Ctrl : la lettre de l'agencement par défaut, la touche physique
/// une fois réassignée.
pub fn shortcut_key_just_pressed(
    keys: &ButtonInput<KeyCode>,
    letters: &ButtonInput<Key>,
    action: Action,
) -> bool {
    match (override_of(action), action.shortcut_letter()) {
        (None, Some(c)) => letter(letters, c),
        _ => just_pressed(keys, action),
    }
}

/// Raccourci d'édition (Ctrl + lettre de l'action) tapé à cette image.
pub fn shortcut_just_pressed(
    keys: &ButtonInput<KeyCode>,
    letters: &ButtonInput<Key>,
    action: Action,
) -> bool {
    shortcut_modifier(keys) && shortcut_key_just_pressed(keys, letters, action)
}

/// Libellé d'une touche : la lettre de l'agencement si elle est connue, sinon le nom
/// QWERTY (`getStringForKeyCode`).
pub fn key_label(key: KeyCode) -> String {
    let translated = match key {
        KeyCode::ShiftLeft => Some("global.keys.shift"),
        KeyCode::ControlLeft => Some("global.keys.control"),
        KeyCode::AltLeft => Some("global.keys.alt"),
        KeyCode::Space => Some("global.keys.space"),
        KeyCode::Tab => Some("global.keys.tab"),
        KeyCode::Backspace => Some("port.keybindingsScreen.backspace"),
        _ => None,
    };
    if let Some(id) = translated {
        return i18n::t(id);
    }
    let learned = global()
        .read()
        .unwrap_or_else(|e| e.into_inner())
        .learned
        .get(&key)
        .cloned();
    learned.unwrap_or_else(|| {
        ASSIGNABLE
            .iter()
            .find(|&&(k, _)| k == key)
            .map_or_else(|| key_name(key), |&(_, name)| name.to_owned())
    })
}

/// Libellé de la touche d'une action, sans le Ctrl des raccourcis d'édition, pour une
/// surcharge donnée (l'écran des touches lit celles des paramètres, pas l'état global).
pub fn base_label_with(action: Action, overridden: Option<KeyCode>) -> String {
    match (overridden, action.shortcut_letter()) {
        (Some(key), _) => key_label(key),
        (None, Some(c)) => c.to_ascii_uppercase().to_string(),
        (None, None) => key_label(action.default_key()),
    }
}

/// [`label`] pour une surcharge donnée.
pub fn label_with(action: Action, overridden: Option<KeyCode>) -> String {
    let base = base_label_with(action, overridden);
    if action.shortcut_letter().is_some() {
        format!("{}+{base}", i18n::t("global.keys.control"))
    } else {
        base
    }
}

/// Libellé de la touche d'une action, sans le Ctrl des raccourcis d'édition.
pub fn base_label(action: Action) -> String {
    base_label_with(action, override_of(action))
}

/// Libellé de la touche d'une action (« CTRL+C » pour les raccourcis d'édition).
pub fn label(action: Action) -> String {
    label_with(action, override_of(action))
}

/// Retient le caractère d'une touche ; les chiffres et le pavé numérique gardent leur
/// nom (sur un AZERTY, la touche « 1 » donne « & » sans Maj).
fn learn(key: KeyCode, text: &str) {
    let name = key_name(key);
    let mut chars = text.chars();
    let (Some(c), None) = (chars.next(), chars.next()) else {
        return;
    };
    if name.starts_with("Digit")
        || name.starts_with("Numpad")
        || c.is_control()
        || c.is_whitespace()
        || !is_assignable(key)
    {
        return;
    }
    let label = c.to_uppercase().to_string();
    let mut state = global().write().unwrap_or_else(|e| e.into_inner());
    if state.learned.get(&key) != Some(&label) {
        state.learned.insert(key, label);
    }
}

/// `tf` avec un paramètre par action (`<pipette>`, `<menuOpenShop>`…), plus ceux de
/// `args` : les textes d'aide affichent les touches courantes.
pub fn tk_with(key: &str, args: &[(&str, &str)]) -> String {
    let labels: Vec<(&'static str, String)> = Action::all()
        .filter(|a| a.category() != Category::Buildings)
        .map(|a| (a.id(), label(a)))
        .collect();
    let mut all: Vec<(&str, &str)> = args.to_vec();
    all.extend(labels.iter().map(|(id, l)| (*id, l.as_str())));
    i18n::tf(key, &all)
}

#[derive(Debug, Default)]
pub struct KeybindingsPlugin;

impl Plugin for KeybindingsPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(PreUpdate, (apply_overrides, learn_labels));
    }
}

fn apply_overrides(settings: Res<Settings>) {
    if settings.is_changed() {
        set_overrides(parse_overrides(&settings.keybindings));
    }
}

fn learn_labels(mut input: MessageReader<KeyboardInput>) {
    for event in input.read() {
        if event.state == ButtonState::Pressed
            && let Key::Character(text) = &event.logical_key
        {
            learn(event.key_code, text);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ids_are_unique_and_round_trip() {
        let mut seen = std::collections::HashSet::new();
        for action in Action::all() {
            assert!(seen.insert(action.id()), "id en double : {}", action.id());
            assert_eq!(Action::from_id(action.id()), Some(action));
            assert!(is_assignable(action.default_key()), "{}", action.id());
        }
        assert_eq!(seen.len(), 39 + 24 + 29);
    }

    #[test]
    fn key_names_round_trip() {
        for &(key, _) in ASSIGNABLE {
            assert_eq!(key_from_name(&key_name(key)), Some(key));
        }
        assert_eq!(key_name(KeyCode::KeyW), "KeyW");
        assert_eq!(key_from_name("ShiftLeft"), Some(KeyCode::ShiftLeft));
        assert_eq!(key_from_name("ShiftRight"), None);
        assert_eq!(key_from_name("Escape"), None);
    }

    #[test]
    fn unknown_overrides_are_ignored() {
        let map = BTreeMap::from([
            ("pipette".to_owned(), "KeyH".to_owned()),
            ("nope".to_owned(), "KeyA".to_owned()),
            ("belt".to_owned(), "Escape".to_owned()),
        ]);
        let parsed = parse_overrides(&map);
        assert_eq!(parsed.len(), 1);
        assert_eq!(parsed[&Action::Pipette], KeyCode::KeyH);
    }

    #[test]
    fn modifiers_count_for_both_sides() {
        let mut keys = ButtonInput::<KeyCode>::default();
        assert!(!pressed(&keys, Action::MassSelectStart));
        keys.press(KeyCode::ControlRight);
        assert!(pressed(&keys, Action::MassSelectStart));
        assert!(shortcut_modifier(&keys));
        keys.release_all();
        keys.clear();
        keys.press(KeyCode::SuperLeft);
        assert!(pressed(&keys, Action::MassSelectStart));
        keys.press(KeyCode::ShiftRight);
        assert!(pressed(&keys, Action::RotateInverseModifier));
        assert!(pressed(&keys, Action::PlaceMultiple));
        assert_eq!(canonical(KeyCode::AltRight), KeyCode::AltLeft);
        assert_eq!(canonical(KeyCode::KeyA), KeyCode::KeyA);
    }

    /// Comme dans l'original, les flèches orientent le bâtiment en main et ne
    /// déplacent pas la carte.
    #[test]
    fn arrows_rotate_the_building() {
        let mut keys = ButtonInput::<KeyCode>::default();
        keys.press(KeyCode::ArrowLeft);
        assert!(pressed(&keys, Action::RotateToLeft));
        assert!(!pressed(&keys, Action::MapMoveLeft));
        assert!(is_assignable(KeyCode::ArrowLeft));
        assert_eq!(key_from_name("ArrowUp"), Some(KeyCode::ArrowUp));
    }

    /// Sans surcharge, un raccourci d'édition suit la lettre de l'agencement (Ctrl+Z
    /// sur la touche marquée Z d'un AZERTY, physiquement `KeyW`).
    #[test]
    fn edit_shortcuts_follow_the_layout_by_default() {
        let mut keys = ButtonInput::<KeyCode>::default();
        let mut letters = ButtonInput::<Key>::default();
        keys.press(KeyCode::ControlLeft);
        keys.press(KeyCode::KeyW);
        letters.press(Key::Character("z".into()));
        assert!(shortcut_just_pressed(&keys, &letters, Action::Undo));
        assert!(!shortcut_just_pressed(
            &keys,
            &letters,
            Action::MassSelectCopy
        ));
        keys.release(KeyCode::ControlLeft);
        keys.clear();
        assert!(!shortcut_just_pressed(&keys, &letters, Action::Undo));
    }

    #[test]
    fn edit_shortcut_labels_show_ctrl() {
        assert!(label_with(Action::MassSelectCopy, None).ends_with("+C"));
        assert!(label_with(Action::MassSelectCopy, Some(KeyCode::KeyK)).ends_with("+K"));
        assert_eq!(base_label_with(Action::Undo, None), "Z");
        assert_eq!(
            base_label_with(Action::MenuOpenShop, Some(KeyCode::F7)),
            "F7"
        );
    }

    #[test]
    fn defaults_follow_the_js_toolbars() {
        assert_eq!(
            Action::Building(BuildingKind::Belt).default_key(),
            KeyCode::Digit1
        );
        assert_eq!(
            Action::Building(BuildingKind::Wire).default_key(),
            KeyCode::Digit1
        );
        assert_eq!(
            Action::Building(BuildingKind::Display).default_key(),
            KeyCode::KeyP
        );
    }
}
