//! Le témoin : un second monde qui refait la partie avec du retard, sur son propre fil.
//!
//! [`Follower`] ne sait pas sur quel fil il tourne. [`Link`] le fait travailler sur un fil à
//! part, ou sur celui de l'appelant quand la plateforme n'en a pas d'autre (version web).

use std::{
    collections::VecDeque,
    sync::mpsc::{Receiver, Sender, channel},
    thread,
};

use shapez_core::ShapeDef;

use crate::{Action, SimWorld};

/// Ce que la partie apprend au témoin après quelques ticks.
#[derive(Debug)]
pub(super) struct Progress {
    /// Actions du joueur, avec le tick où elles ont eu lieu.
    pub actions: Vec<(u64, Action)>,
    /// Formes découvertes, dans l'ordre : elles gardent ainsi le même numéro des deux côtés.
    pub shapes: Vec<ShapeDef>,
    /// Tick que le témoin doit atteindre.
    pub until: u64,
}

/// Le témoin et ce qu'il lui reste à refaire.
#[derive(Debug)]
pub(super) struct Follower {
    /// La partie au tick le plus ancien où l'on peut revenir, avant les actions de ce tick.
    witness: SimWorld,
    /// Actions que le témoin n'a pas encore refaites.
    actions: VecDeque<(u64, Action)>,
}

impl Follower {
    pub fn new(witness: SimWorld) -> Self {
        Self {
            witness,
            actions: VecDeque::new(),
        }
    }

    fn follow(&mut self, progress: Progress) {
        // Avant d'avancer : la partie connaît déjà toutes les formes que le témoin va
        // rencontrer, puisqu'elle est en avance.
        for shape in progress.shapes {
            self.witness.registry.intern(shape);
        }
        let shapes = self.witness.registry.len();
        self.actions.extend(progress.actions);
        while self.witness.tick_count() < progress.until {
            while let Some((_, action)) = self
                .actions
                .pop_front_if(|(tick, _)| *tick <= self.witness.tick_count())
            {
                self.witness.replay(&action);
            }
            self.witness.tick();
            // Personne ne regarde le témoin.
            self.witness.drain_events();
        }
        debug_assert_eq!(
            self.witness.registry.len(),
            shapes,
            "le témoin a trouvé une forme inconnue de la partie"
        );
    }

    /// La partie telle qu'elle était au tick `target`, avec les actions de ce tick. Les
    /// actions suivantes sont oubliées : elles n'ont plus eu lieu.
    fn past(&mut self, target: u64) -> SimWorld {
        while self
            .actions
            .pop_back_if(|(tick, _)| *tick > target)
            .is_some()
        {}
        let mut past = self.witness.clone();
        let mut actions = self.actions.iter().peekable();
        loop {
            while let Some((_, action)) = actions.next_if(|(tick, _)| *tick <= past.tick_count()) {
                past.replay(action);
            }
            if past.tick_count() >= target {
                return past;
            }
            past.tick();
        }
    }

    /// Nombre d'actions gardées pour les rejouer.
    #[cfg(test)]
    pub fn action_count(&self) -> usize {
        self.actions.len()
    }
}

/// Message pour le fil du témoin, traité dans l'ordre d'envoi.
#[derive(Debug)]
pub(super) enum Order {
    Follow(Progress),
    /// Envoie la partie telle qu'elle était à ce tick.
    Past(u64, Sender<Box<SimWorld>>),
    /// Monde devenu inutile, à libérer ailleurs que sur le fil du jeu.
    Discard(Box<SimWorld>),
}

/// Le fil du témoin s'est arrêté sur une erreur.
#[derive(Debug)]
pub(super) struct Stopped;

/// Accès au témoin depuis le fil du jeu.
#[derive(Debug)]
pub(super) enum Link {
    /// Le témoin avance pendant les ticks du jeu.
    Inline(Box<Follower>),
    /// Le témoin a son fil, qui s'arrête quand cet envoi est libéré.
    Thread(Sender<Order>),
}

impl Link {
    pub fn inline(follower: Follower) -> Self {
        Self::Inline(Box::new(follower))
    }

    /// Donne un fil au témoin, ou le garde sur celui-ci si la plateforme refuse.
    pub fn spawn(follower: Follower) -> Self {
        // Le témoin est envoyé après coup : un fil refusé ne doit pas l'emporter.
        let (start, started) = channel::<Follower>();
        let (orders, inbox) = channel();
        let spawned = thread::Builder::new().name("temoin".into()).spawn(move || {
            if let Ok(follower) = started.recv() {
                serve(follower, &inbox);
            }
        });
        if spawned.is_err() {
            return Self::inline(follower);
        }
        match start.send(follower) {
            Ok(()) => Self::Thread(orders),
            Err(refused) => Self::inline(refused.0),
        }
    }

    /// Témoin dont le fil s'est arrêté.
    #[cfg(test)]
    pub fn stopped() -> Self {
        Self::Thread(channel().0)
    }

    pub fn follow(&mut self, progress: Progress) -> Result<(), Stopped> {
        match self {
            Self::Inline(follower) => {
                follower.follow(progress);
                Ok(())
            }
            Self::Thread(orders) => orders.send(Order::Follow(progress)).map_err(|_| Stopped),
        }
    }

    /// La partie telle qu'elle était au tick `target` ; attend que le témoin l'ait refaite.
    pub fn past(&mut self, target: u64) -> Result<SimWorld, Stopped> {
        match self {
            Self::Inline(follower) => Ok(follower.past(target)),
            Self::Thread(orders) => {
                let (reply, past) = channel();
                orders
                    .send(Order::Past(target, reply))
                    .map_err(|_| Stopped)?;
                past.recv().map(|world| *world).map_err(|_| Stopped)
            }
        }
    }

    /// Libère un monde sans retenir le fil du jeu, si possible.
    pub fn discard(&self, world: SimWorld) {
        if let Self::Thread(orders) = self {
            // Fil arrêté : le monde est libéré ici.
            let _ = orders.send(Order::Discard(Box::new(world)));
        }
    }
}

/// Boucle du fil du témoin, jusqu'à ce que le jeu n'en ait plus besoin.
fn serve(mut follower: Follower, inbox: &Receiver<Order>) {
    for order in inbox {
        match order {
            Order::Follow(progress) => follower.follow(progress),
            Order::Past(target, reply) => {
                // Une partie fermée entre-temps n'attend plus la réponse.
                let _ = reply.send(Box::new(follower.past(target)));
            }
            Order::Discard(world) => drop(world),
        }
    }
}
