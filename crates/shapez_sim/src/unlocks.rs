//! Bâtiments et variantes déverrouillés par la progression
//! (`MetaBuilding.getIsUnlocked` et `getAvailableVariants` des bâtiments du JS).
//!
//! La simulation accepte tout bâtiment (bac à sable, tests) : c'est l'interface qui
//! filtre la barre d'outils avec ces fonctions. Le mode créatif débloque tout.

use crate::SimWorld;
use crate::building::{BuildingKind, Variant};
use crate::hub_goals::Reward;

/// Une récompense de l'histoire est-elle acquise ? Toutes le sont en mode créatif.
fn has_reward(world: &SimWorld, reward: Reward) -> bool {
    world.mode().is_creative() || world.hub.is_reward_unlocked(reward)
}

/// La couche des câbles est-elle accessible ?
pub fn wires_unlocked(world: &SimWorld) -> bool {
    has_reward(world, Reward::WiresPainterAndLevers)
}

/// Copier-coller réservé aux plans débloqués (niveau 12), comme dans le JS.
pub fn blueprints_unlocked(world: &SimWorld) -> bool {
    has_reward(world, Reward::Blueprints)
}

/// Le bâtiment apparaît-il dans la barre d'outils ?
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
    has_reward(world, reward)
}

/// Variantes proposées, dans l'ordre de la touche T.
pub fn available_variants(kind: BuildingKind, world: &SimWorld) -> Vec<Variant> {
    use Variant::*;
    let has = |reward| has_reward(world, reward);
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

/// Cette variante peut-elle être posée ? Celle par défaut l'est dès que le bâtiment est
/// débloqué, même si une autre l'a remplacée dans la barre d'outils (extracteur chaînable).
pub fn is_variant_unlocked(kind: BuildingKind, variant: Variant, world: &SimWorld) -> bool {
    is_unlocked(kind, world)
        && (variant == Variant::Default || available_variants(kind, world).contains(&variant))
}

#[cfg(test)]
mod tests {
    #[test]
    fn default_variants_stay_available_once_replaced() {
        use BuildingKind::{Cutter, Miner};
        let mut world = SimWorld::new(0);
        assert!(is_variant_unlocked(Miner, Variant::Default, &world));
        assert!(!is_variant_unlocked(Miner, Variant::Chainable, &world));
        assert!(!is_variant_unlocked(Cutter, Variant::Default, &world));
        world.hub.grant_reward(Reward::MinerChainable);
        world.hub.grant_reward(Reward::CutterAndTrash);
        assert!(is_variant_unlocked(Miner, Variant::Default, &world));
        assert!(is_variant_unlocked(Miner, Variant::Chainable, &world));
        assert!(is_variant_unlocked(Cutter, Variant::Default, &world));
        assert!(!is_variant_unlocked(Cutter, Variant::Quad, &world));
    }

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
            available_variants(BuildingKind::Painter, &world),
            [Variant::Default, Variant::Mirrored]
        );
    }

    #[test]
    fn creative_games_start_with_everything() {
        let mut world = SimWorld::with_options(GameOptions::creative(0));
        world.hub.level = 1;
        for kind in BuildingKind::ALL {
            assert_eq!(is_unlocked(kind, &world), kind != BuildingKind::Hub);
        }
        assert!(wires_unlocked(&world) && blueprints_unlocked(&world));
        for kind in [
            BuildingKind::Balancer,
            BuildingKind::Cutter,
            BuildingKind::Rotater,
            BuildingKind::UndergroundBelt,
            BuildingKind::Painter,
        ] {
            assert_eq!(
                available_variants(kind, &world).len(),
                kind.variants().len()
            );
        }
        let survival = SimWorld::new(0);
        assert!(!is_unlocked(BuildingKind::ItemProducer, &survival));
        assert!(!wires_unlocked(&survival) && !blueprints_unlocked(&survival));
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
            available_variants(BuildingKind::Miner, &world),
            [Variant::Chainable]
        );
        assert_eq!(
            available_variants(BuildingKind::Balancer, &world),
            [
                Variant::Default,
                Variant::Splitter,
                Variant::SplitterInverse
            ]
        );
    }
}
