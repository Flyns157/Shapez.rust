//! Outils communs aux tests qui font jouer la même partie pseudo-aléatoire à deux mondes.

use shapez_core::Rotation;

/// Générateur congruentiel : la suite d'opérations est la même à chaque exécution.
pub struct Lcg(pub u64);

impl Lcg {
    fn next(&mut self) -> u32 {
        self.0 = self
            .0
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        (self.0 >> 33) as u32
    }

    pub fn below(&mut self, n: u32) -> u32 {
        self.next() % n
    }

    /// Un élément de `choices`, tiré au hasard.
    pub fn pick<T: Copy>(&mut self, choices: &[T]) -> T {
        choices[self.below(choices.len() as u32) as usize]
    }

    pub fn rotation(&mut self) -> Rotation {
        self.pick(&[Rotation::R0, Rotation::R90, Rotation::R180, Rotation::R270])
    }
}
