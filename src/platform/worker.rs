//! Thread de travail (port de `worker.c`).
//!
//! Le thread principal y envoie des tâches longues (scan de dossier, lancement,
//! réseau) ; elles renvoient leurs effets sur l'interface sous forme de
//! closures exécutées au début de la trame suivante.

use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::Arc;
use std::thread::JoinHandle;

use super::ui::App;
use super::Shared;

pub type Effect = Box<dyn FnOnce(&mut App) + Send>;
pub type Job = Box<dyn FnOnce(&Ctx) + Send>;

/// Contexte passé aux tâches.
pub struct Ctx {
    pub shared: Arc<Shared>,
    effects: Sender<Effect>,
}

impl Ctx {
    /// Applique `f` sur l'interface au début de la prochaine trame.
    pub fn post(&self, f: impl FnOnce(&mut App) + Send + 'static) {
        let _ = self.effects.send(Box::new(f));
    }
}

pub struct Worker {
    jobs: Option<Sender<Job>>,
    effects: Receiver<Effect>,
    effects_tx: Sender<Effect>,
    thread: Option<JoinHandle<()>>,
}

impl Worker {
    pub fn spawn(shared: Arc<Shared>) -> Worker {
        let (jtx, jrx) = channel::<Job>();
        let (etx, erx) = channel::<Effect>();
        let effects_tx = etx.clone();
        let thread = std::thread::Builder::new()
            .name("worker".into())
            .stack_size(256 * 1024)
            .spawn(move || {
                let ctx = Ctx {
                    shared,
                    effects: etx,
                };
                for job in jrx {
                    job(&ctx);
                }
            })
            .expect("création du worker");
        Worker {
            jobs: Some(jtx),
            effects: erx,
            effects_tx,
            thread: Some(thread),
        }
    }

    pub fn schedule(&self, job: Job) {
        if let Some(j) = &self.jobs {
            let _ = j.send(job);
        }
    }

    /// Pour un thread autre que le worker qui veut aussi poster des effets.
    pub fn effect_sender(&self) -> Sender<Effect> {
        self.effects_tx.clone()
    }

    pub fn try_recv(&self) -> Option<Effect> {
        self.effects.try_recv().ok()
    }

    /// Termine le thread après la tâche en cours.
    pub fn shutdown(&mut self) {
        self.jobs = None;
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}
