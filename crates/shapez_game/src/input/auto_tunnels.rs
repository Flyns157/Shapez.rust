//! Tunnels automatiques du planificateur de convoyeurs (réglage `autoTunnels`, repris
//! du mod « Auto Tunnels » de Sense101) : quand on trace des convoyeurs avec Maj, un
//! tunnel passe sous chaque bâtiment, et sous chaque convoyeur orienté autrement, qui
//! barre le tracé. Les tunnels de niveau 2 servent quand ceux de niveau 1 ne vont pas
//! assez loin.
//!
//! Le plan est calculé sur la carte avant la pose. Le départ et l'arrivée du tracé ne
//! sont jamais des obstacles (on les remplace comme avant) mais peuvent recevoir
//! l'entrée ou la sortie d'un tunnel. Là où aucun tunnel ne convient (obstacle au coude
//! ou trop long, tunnel existant qui volerait la liaison), le tracé reste tel qu'avant.

use shapez_core::{Rotation, TilePos};
use shapez_sim::{
    building::{BuildingKind, Variant, tunnel_range, tunnel_variant},
    placement::{Buildings, Placement},
};

/// Ce que reçoit une tuile du tracé.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Step {
    /// Un convoyeur, comme sans le réglage.
    Belt,
    /// Rien : la tuile est sous un tunnel.
    Under,
    /// Entrée de tunnel de ce niveau.
    Sender(Variant),
    /// Sortie de tunnel de ce niveau.
    Receiver(Variant),
}

impl Step {
    /// Tunnel à poser sur la tuile `tile` du tracé, orienté comme elle.
    pub(crate) fn tunnel(self, tile: TilePos, rotation: Rotation) -> Option<Placement> {
        let (variant, mode) = match self {
            Self::Sender(v) => (v, tunnel_variant::SENDER),
            Self::Receiver(v) => (v, tunnel_variant::RECEIVER),
            Self::Belt | Self::Under => return None,
        };
        let mut p =
            Placement::new(BuildingKind::UndergroundBelt, tile, rotation).with_variant(variant);
        p.rotation_variant = mode;
        Some(p)
    }
}

/// La tuile barre-t-elle un convoyeur qui va dans le sens `rotation` ? Oui pour tout
/// bâtiment sauf un convoyeur qui va déjà dans ce sens.
fn blocks(buildings: &Buildings, tile: TilePos, rotation: Rotation) -> bool {
    buildings
        .building_at(tile)
        .is_some_and(|(_, b)| !(b.kind == BuildingKind::Belt && b.rotation == rotation))
}

/// Un tunnel peut-il se poser sur cette tuile (vide ou convoyeur, qu'il remplace) ?
fn placeable(buildings: &Buildings, tile: TilePos) -> bool {
    buildings
        .building_at(tile)
        .is_none_or(|(_, b)| b.kind == BuildingKind::Belt)
}

/// Un tunnel existant de ce niveau et de ce sens, entre l'entrée et la sortie, se
/// relierait à l'entrée à la place de la sortie (`findRecieverForSender`).
fn steals_link(buildings: &Buildings, tile: TilePos, rotation: Rotation, tier: Variant) -> bool {
    buildings.building_at(tile).is_some_and(|(_, b)| {
        b.kind == BuildingKind::UndergroundBelt
            && (b.variant == Variant::Tier2) == (tier == Variant::Tier2)
            && b.rotation == rotation
    })
}

/// Sortie d'un tunnel de niveau `tier` dont l'entrée est en `entrance` : la première
/// tuile libre après l'obstacle dont la suivante est libre aussi (pour ne pas buter
/// tout de suite sur un autre obstacle), sinon la première tuile libre. Le tunnel reste
/// sur une ligne droite du tracé et à portée.
fn exit_for(
    buildings: &Buildings,
    path: &[(TilePos, Rotation)],
    obstacle: &[bool],
    entrance: usize,
    tier: Variant,
) -> (Option<usize>, Option<usize>) {
    let rotation = path[entrance].1;
    let last = (entrance + tunnel_range(tier) as usize).min(path.len() - 1);
    let mut first_free = None;
    for j in entrance + 2..=last {
        if path[j].1 != rotation || steals_link(buildings, path[j - 1].0, rotation, tier) {
            break;
        }
        if obstacle[j] || !placeable(buildings, path[j].0) {
            continue;
        }
        first_free.get_or_insert(j);
        if !obstacle.get(j + 1).copied().unwrap_or(false) {
            return (Some(j), first_free);
        }
    }
    (None, first_free)
}

/// Plan du tracé `path` (tuiles et rotations du planificateur, dans l'ordre de pose)
/// avec les niveaux de tunnel `tiers` déverrouillés, du préféré au dernier recours.
pub(crate) fn plan(
    buildings: &Buildings,
    path: &[(TilePos, Rotation)],
    tiers: &[Variant],
) -> Vec<Step> {
    let n = path.len();
    let mut steps = vec![Step::Belt; n];
    let obstacle: Vec<bool> = (0..n)
        .map(|i| i != 0 && i + 1 != n && blocks(buildings, path[i].0, path[i].1))
        .collect();
    let mut i = 0;
    while i + 1 < n {
        // Entrée juste avant un obstacle, alimentée par l'arrière : pas sur le coude, où
        // le convoyeur précédent arrive par le côté.
        let fed_from_behind = i == 0 || path[i - 1].1 == path[i].1;
        if obstacle[i] || !obstacle[i + 1] || !fed_from_behind || !placeable(buildings, path[i].0) {
            i += 1;
            continue;
        }
        let exits: Vec<_> = tiers
            .iter()
            .map(|&tier| (tier, exit_for(buildings, path, &obstacle, i, tier)))
            .collect();
        let chosen = exits
            .iter()
            .find_map(|&(tier, (good, _))| good.map(|j| (tier, j)))
            .or_else(|| {
                exits
                    .iter()
                    .find_map(|&(tier, (_, any))| any.map(|j| (tier, j)))
            });
        let Some((tier, exit)) = chosen else {
            i += 1;
            continue;
        };
        steps[i] = Step::Sender(tier);
        for step in &mut steps[i + 1..exit] {
            *step = Step::Under;
        }
        steps[exit] = Step::Receiver(tier);
        i = exit + 1;
    }
    steps
}

#[cfg(test)]
mod tests {
    use shapez_sim::building::belt_variant;

    use super::*;

    fn put(b: &mut Buildings, kind: BuildingKind, x: i32, rotation: Rotation) {
        let mut p = Placement::new(kind, TilePos::new(x, 0), rotation);
        p.rotation_variant = belt_variant::STRAIGHT;
        b.place(p, &mut Vec::new()).unwrap();
    }

    /// Tracé vers la droite de x = 0 à `len - 1`.
    fn right(len: i32) -> Vec<(TilePos, Rotation)> {
        (0..len)
            .map(|x| (TilePos::new(x, 0), Rotation::R90))
            .collect()
    }

    use Step::{Belt as B, Receiver as R, Sender as S, Under as U};
    const T1: Variant = Variant::Default;
    const T2: Variant = Variant::Tier2;

    #[test]
    fn tunnels_under_a_building() {
        let mut b = Buildings::default();
        put(&mut b, BuildingKind::Trash, 3, Rotation::R0);
        let steps = plan(&b, &right(6), &[T1]);
        assert_eq!(steps, [B, B, S(T1), U, R(T1), B]);
        // Sans tunnels déverrouillés, rien ne change.
        assert_eq!(plan(&b, &right(6), &[]), [B; 6]);
    }

    #[test]
    fn crosses_belts_going_elsewhere_but_not_along() {
        let mut b = Buildings::default();
        put(&mut b, BuildingKind::Belt, 2, Rotation::R0);
        put(&mut b, BuildingKind::Belt, 4, Rotation::R90);
        assert_eq!(plan(&b, &right(6), &[T1]), [B, S(T1), U, R(T1), B, B]);
    }

    #[test]
    fn neighbouring_obstacles_share_one_tunnel() {
        // Obstacles en 2 et 4 : une seule traversée de 1 à 5 plutôt qu'une sortie en 3
        // qui buterait aussitôt sur 4.
        let mut b = Buildings::default();
        put(&mut b, BuildingKind::Trash, 2, Rotation::R0);
        put(&mut b, BuildingKind::Trash, 4, Rotation::R0);
        assert_eq!(plan(&b, &right(7), &[T1]), [B, S(T1), U, U, U, R(T1), B]);
    }

    #[test]
    fn tier_two_reaches_further() {
        // Cinq obstacles de suite : hors de portée du niveau 1 (4 tuiles au plus).
        let mut b = Buildings::default();
        for x in 2..=6 {
            put(&mut b, BuildingKind::Trash, x, Rotation::R0);
        }
        assert_eq!(plan(&b, &right(9), &[T1]), [B; 9]);
        assert_eq!(
            plan(&b, &right(9), &[T1, T2]),
            [B, S(T2), U, U, U, U, U, R(T2), B]
        );
    }

    #[test]
    fn ends_and_corners_stay_belts() {
        let mut b = Buildings::default();
        put(&mut b, BuildingKind::Trash, 1, Rotation::R0);
        // Obstacle juste après le départ : l'entrée se pose sur le départ.
        assert_eq!(plan(&b, &right(4), &[T1]), [S(T1), U, R(T1), B]);
        // Obstacle juste avant l'arrivée : la sortie se pose sur l'arrivée…
        assert_eq!(plan(&b, &right(3), &[T1]), [S(T1), U, R(T1)]);
        // … sauf si un bâtiment l'occupe.
        put(&mut b, BuildingKind::Trash, 2, Rotation::R0);
        assert_eq!(plan(&b, &right(3), &[T1]), [B; 3]);
        let mut b = Buildings::default();
        put(&mut b, BuildingKind::Trash, 1, Rotation::R0);
        // Coude en (2, 0) puis vers le bas : le tunnel ne tourne pas.
        let mut path = right(3);
        path.push((TilePos::new(2, 1), Rotation::R180));
        path[2].1 = Rotation::R180;
        assert_eq!(plan(&b, &path, &[T1]), [B; 4]);
    }

    #[test]
    fn existing_tunnel_would_steal_the_link() {
        let mut b = Buildings::default();
        put(&mut b, BuildingKind::Trash, 2, Rotation::R0);
        let mut p = Placement::new(
            BuildingKind::UndergroundBelt,
            TilePos::new(3, 0),
            Rotation::R90,
        );
        p.rotation_variant = tunnel_variant::RECEIVER;
        b.place(p, &mut Vec::new()).unwrap();
        // Le récepteur existant en 3 prendrait la liaison du niveau 1 ; le niveau 2 passe.
        assert_eq!(plan(&b, &right(6), &[T1]), [B; 6]);
        assert_eq!(plan(&b, &right(6), &[T1, T2]), [B, S(T2), U, U, R(T2), B]);
    }
}
