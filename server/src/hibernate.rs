//! A server without players stands still, like the stock one: no ticks, so no Think, timers, entities or physics, and
//! `CurTime` does not advance. Commands, connections, HTTP replies and `timer.Simple(0, ...)` still work.
//! `sv_hibernate_think 1` keeps everything running.

use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

use tracing::info;

use crate::server::Server;

/// Longest wait between two turns of the main loop. A packet or an RCON command ends it at once, an HTTP reply does not.
const NAP: Duration = Duration::from_millis(50);
/// Seconds of simulation after a map is loaded: its first events happen and its props come to rest.
const SETTLE: f32 = 1.0;
/// Time without players before the restart into a downloaded update.
const RESTART_AFTER: Duration = Duration::from_secs(30);

#[derive(Debug, PartialEq)]
enum Step {
    Run,
    DropBots,
    Sleep,
}

#[derive(Default)]
pub struct Hibernation {
    asleep: bool,
    humans: bool,
    /// The last human left and their bots are still there.
    left: bool,
    /// Maps loaded so far, and the tick at which the last one has settled.
    map: (u32, u64),
    chores: Option<Instant>,
    empty_since: Option<Instant>,
}

impl Hibernation {
    pub fn asleep(&self) -> bool {
        self.asleep
    }

    /// A bot added to an empty server wakes it, but bots do not stay behind when the last human leaves.
    fn step(&mut self, humans: bool, bots: bool, think: bool, drop_bots: bool, settled: bool) -> Step {
        self.left = !humans && !think && (self.left || self.humans);
        self.humans = humans;
        if humans || think || !settled {
            return Step::Run;
        }
        let left = std::mem::take(&mut self.left);
        match (bots, left && drop_bots) {
            (false, _) => Step::Sleep,
            (true, true) => Step::DropBots,
            (true, false) => Step::Run,
        }
    }
}

impl Server {
    /// One turn of the main loop. True when the server sleeps: there is no tick to run.
    pub fn hibernate(&mut self) -> bool {
        if self.hibernation.map.0 != self.eng.maps_loaded {
            self.hibernation.map = (self.eng.maps_loaded, self.tick + (SETTLE * self.cfg.tickrate as f32) as u64);
        }
        let settled = self.tick >= self.hibernation.map.1;
        let humans = self.clients.iter().any(|c| c.is_some());
        let think = self.cvars.bool("sv_hibernate_think");
        let bots: Vec<usize> = if humans { Vec::new() } else { self.game.lock().players.iter().enumerate().filter(|(_, p)| p.is_some()).map(|(i, _)| i).collect() };
        let step = self.hibernation.step(humans, !bots.is_empty(), think, self.cvars.bool("sv_hibernate_drop_bots"), settled);
        if step == Step::DropBots {
            for slot in bots {
                self.drop_client(slot, "Punting bot, server is hibernating");
            }
        }
        let asleep = step == Step::Sleep;
        if asleep != self.hibernation.asleep {
            self.hibernation.asleep = asleep;
            if asleep {
                crate::conln!("The server is empty and hibernates: Lua timers and Think hooks wait for a player (sv_hibernate_think 1 keeps them running)");
                gmod::set_net_listeners(false);
                self.eng.ticks.clear();
                self.eng.busy = 0.0;
                if self.cvars.bool("lemni_trim_memory") {
                    crate::server::trim_memory();
                }
            } else {
                info!("The server wakes up");
            }
        }
        if asleep {
            self.sleep_turn();
        }
        asleep
    }

    /// Waits until there is something to do, for `NAP` at most.
    pub fn nap(&self) {
        let mut s = crossbeam_channel::Select::new();
        s.recv(&self.inbound);
        if let Some(r) = &self.rcon_rx {
            s.recv(r);
        }
        let _ = s.ready_timeout(NAP);
    }

    /// What goes on without ticks.
    fn sleep_turn(&mut self) {
        if let Some(rt) = &self.lua {
            rt.think_asleep();
        }
        if self.hibernation.chores.is_none_or(|t| t.elapsed() >= Duration::from_secs(1)) {
            self.hibernation.chores = Some(Instant::now());
            self.bans.purge();
            self.bans.save_if_dirty();
            self.save_changed_lua_archive();
            self.update_game_description();
            if self.cfg.lua_refresh {
                if let Some(rt) = &self.lua {
                    rt.autorefresh();
                }
                self.client_lua_refresh();
            }
            self.restart_if_empty();
        }
        self.process_lua_console();
        self.broadcast_cvar_changes();
        self.process_outbox();
        self.sync_lua_tables();
    }

    /// Restarts into a downloaded update once nobody has played for a while.
    pub fn restart_if_empty(&mut self) {
        if !crate::updater::UPDATE_READY.load(Ordering::Relaxed) || !crate::settings::get().update_restart_when_empty || self.clients.iter().any(|c| c.is_some()) {
            self.hibernation.empty_since = None;
            return;
        }
        if self.hibernation.empty_since.get_or_insert_with(Instant::now).elapsed() >= RESTART_AFTER {
            info!("Server is empty, restarting into the downloaded Rusty SRCDS update");
            crate::updater::RESTART.store(true, Ordering::Relaxed);
            self.quit = true;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Hibernation, Step::*};

    #[test]
    fn sleeps_only_when_nobody_plays() {
        let mut h = Hibernation::default();
        // humans, bots, sv_hibernate_think, sv_hibernate_drop_bots, settled
        assert_eq!(h.step(false, false, false, true, false), Run, "a map that was just loaded");
        assert_eq!(h.step(false, false, false, true, true), Sleep);
        assert_eq!(h.step(false, false, true, true, true), Run, "asked to think");
        assert_eq!(h.step(false, true, false, true, true), Run, "a bot added to an empty server");
        assert_eq!(h.step(false, false, false, true, true), Sleep, "the bot was kicked");
        assert_eq!(h.step(true, false, false, true, true), Run, "somebody connects");
        assert_eq!(h.step(false, false, false, true, true), Sleep);
    }

    #[test]
    fn bots_leave_with_the_last_human() {
        let mut h = Hibernation::default();
        assert_eq!(h.step(true, true, false, true, true), Run);
        assert_eq!(h.step(false, true, false, true, true), DropBots);
        assert_eq!(h.step(false, false, false, true, true), Sleep);
        // During the first second of a map, the bots go once it has settled.
        h.step(true, true, false, true, false);
        assert_eq!(h.step(false, true, false, true, false), Run);
        assert_eq!(h.step(false, true, false, true, true), DropBots);
        // Bots that may stay keep the server awake.
        h.step(true, true, false, false, true);
        assert_eq!(h.step(false, true, false, false, true), Run);
        assert_eq!(h.step(false, true, false, true, true), Run, "nobody left since");
        // A server that thinks while empty never drops them, even if that is turned off later.
        h.step(true, true, true, true, true);
        assert_eq!(h.step(false, true, true, true, true), Run);
        assert_eq!(h.step(false, true, false, true, true), Run);
    }
}
