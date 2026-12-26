//! Bâtiments et variantes déverrouillés par la progression
//! (`MetaBuilding.getIsUnlocked` et `getAvailableVariants` des bâtiments du JS).
//!
//! La simulation accepte tout bâtiment (bac à sable, tests) : c'est l'interface qui
//! filtre la barre d'outils avec ces fonctions.

use crate::SimWorld;
use crate::building::{BuildingKind, Variant};
use crate::hub_goals::{HubGoals, Reward};

/// Le bâtiment apparaît-il dans la barre d'outils ? Ceux du mode créatif y sont dès le
/// premier niveau.
pub fn is_unlocked(kind: BuildingKind, world: &SimWorld) -> bool {
    use BuildingKind::*;
    let reward = match kind {
        Belt | Miner => return true,
        Hub => return false,
        ItemProducer => return world.mode().is_creative(),
        Cutter | Trash => Reward::CutterAndTrash,
        Balancer => Reward::Balancer,
        Rotater => Reward::Rotater,
        UndergroundBelt => Reward::Tunnel,
        Painter => Reward::Painter,
        Mixer => Reward::Mixer,
        Stacker => Reward::Stacker,
        Storage => Reward::Storage,
        Wire | WireTunnel | Lever => Reward::WiresPainterAndLevers,
        ConstantSignal => Reward::ConstantSignal,
        LogicGate | Transistor => Reward::LogicGates,
        Filter => Reward::Filter,
        Reader => Reward::BeltReader,
        Display => Reward::Display,
        Analyzer | Comparator | VirtualProcessor => Reward::VirtualProcessing,
    };
    world.hub.is_reward_unlocked(reward)
}

/// Variantes proposées, dans l'ordre de la touche T.
pub fn available_variants(kind: BuildingKind, hub: &HubGoals) -> Vec<Variant> {
    use Variant::*;
    let has = |r| hub.is_reward_unlocked(r);
    let mut out = Vec::new();
    match kind {
        BuildingKind::Cutter => {
            out.push(Default);
            if has(Reward::CutterQuad) {
                out.push(Quad);
            }
        }
        BuildingKind::Balancer => {
            out.push(Default);
            if has(Reward::Merger) {
                out.extend([Merger, MergerInverse]);
            }
            if has(Reward::Splitter) {
                out.extend([Splitter, SplitterInverse]);
            }
        }
        BuildingKind::Rotater => {
            out.push(Default);
            if has(Reward::RotaterCcw) {
                out.push(Ccw);
            }
            if has(Reward::Rotater180) {
                out.push(Rotate180);
            }
        }
        BuildingKind::UndergroundBelt => {
            out.push(Default);
            if has(Reward::UndergroundBeltTier2) {
                out.push(Tier2);
            }
        }
        BuildingKind::Painter => {
            out.extend([Default, Mirrored]);
            if has(Reward::PainterDouble) {
                out.push(Double);
            }
            // Le peintre quadruple a besoin des fils (M8).
            if has(Reward::WiresPainterAndLevers) {
                out.push(Quad);
            }
        }
        // L'extracteur chaînable remplace le normal (`getAvailableVariants`).
        BuildingKind::Miner => out.push(if has(Reward::MinerChainable) {
            Chainable
        } else {
            Default
        }),
        BuildingKind::Wire
        | BuildingKind::LogicGate
        | BuildingKind::Transistor
        | BuildingKind::VirtualProcessor => out.extend_from_slice(kind.variants()),
        _ => out.push(Default),
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mode::GameOptions;

    fn unlocked(world: &SimWorld) -> Vec<BuildingKind> {
        BuildingKind::ALL
            .into_iter()
            .filter(|&k| is_unlocked(k, world))
            .collect()
    }

    #[test]
    fn a_new_game_only_has_belts_and_miners() {
        let world = SimWorld::new(0);
        assert_eq!(unlocked(&world), [BuildingKind::Belt, BuildingKind::Miner]);
        assert_eq!(
            available_variants(BuildingKind::Painter, &world.hub),
            [Variant::Default, Variant::Mirrored]
        );
    }

    #[test]
    fn the_item_producer_belongs_to_creative_mode() {
        let world = SimWorld::with_options(GameOptions::creative(0));
        assert_eq!(
            unlocked(&world),
            [
                BuildingKind::Belt,
                BuildingKind::Miner,
                BuildingKind::ItemProducer
            ]
        );
    }

    #[test]
    fn rewards_unlock_buildings_and_variants() {
        let mut world = SimWorld::new(0);
        world.hub.grant_reward(Reward::CutterAndTrash);
        world.hub.grant_reward(Reward::MinerChainable);
        world.hub.grant_reward(Reward::Splitter);
        assert!(is_unlocked(BuildingKind::Trash, &world));
        assert!(!is_unlocked(BuildingKind::Balancer, &world));
        assert_eq!(
            available_variants(BuildingKind::Miner, &world.hub),
            [Variant::Chainable]
        );
        assert_eq!(
            available_variants(BuildingKind::Balancer, &world.hub),
            [
                Variant::Default,
                Variant::Splitter,
                Variant::SplitterInverse
            ]
        );
    }
}
