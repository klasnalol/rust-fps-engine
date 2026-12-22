use engine_core::{ActionPhase, WeaponBake};

use crate::STEP_SECONDS;

/// Render and HUD state of the virtual launcher. Travel values are unitless
/// fractions for the game animation.
#[derive(Debug, Clone, Copy)]
pub struct CycleView {
    pub ammo: u8,
    pub capacity: u8,
    pub carrier_travel: f32,
    pub magazine_travel: f32,
    pub phase: ActionPhase,
}

#[derive(Debug, Clone, Copy)]
enum ActionState {
    Ready,
    Cycling { elapsed: u16 },
    Reloading { elapsed: u16, start_carrier: f32 },
    Stalled,
}

#[derive(Debug, Clone)]
pub struct RuntimeWeapon {
    pub bake: WeaponBake,
    pub heat: f32,
    pub wear: f32,
    ammo: u8,
    action: ActionState,
    reload_held: bool,
    reload_queued: bool,
}

impl RuntimeWeapon {
    pub fn new(bake: WeaponBake) -> Self {
        Self {
            ammo: bake.action.capacity,
            bake,
            heat: 0.0,
            wear: 0.0,
            action: ActionState::Ready,
            reload_held: false,
            reload_queued: false,
        }
    }

    /// Advances one game tick. A reload press can be queued during a cycle.
    pub fn tick(&mut self, reload: bool) {
        self.cool(STEP_SECONDS);
        if reload
            && !self.reload_held
            && self.ammo < self.bake.action.capacity
            && !matches!(self.action, ActionState::Reloading { .. })
        {
            self.reload_queued = true;
        }
        self.reload_held = reload;

        self.action = match self.action {
            ActionState::Cycling { elapsed } => self.advance_cycle(elapsed + 1),
            ActionState::Reloading {
                elapsed,
                start_carrier,
            } => {
                let elapsed = elapsed + 1;
                if elapsed >= self.bake.action.reload_ticks.max(1) {
                    self.ammo = self.bake.action.capacity;
                    ActionState::Ready
                } else {
                    ActionState::Reloading {
                        elapsed,
                        start_carrier,
                    }
                }
            }
            other => other,
        };

        if self.reload_queued && matches!(self.action, ActionState::Ready | ActionState::Stalled) {
            self.reload_queued = false;
            self.action = ActionState::Reloading {
                elapsed: 0,
                start_carrier: self.cycle_view().carrier_travel,
            };
        }
    }

    fn advance_cycle(&self, elapsed: u16) -> ActionState {
        let (retreat, back) = self.cycle_lengths();
        if elapsed == retreat {
            if self.ammo == 0 {
                return ActionState::Ready;
            }
            // An abstract balance rule turns heat and wear into feed stress.
            // Stable builds tolerate more stress before the animation stalls.
            let stress = self.heat * 0.42 + self.wear * 0.58;
            if stress > self.bake.action.feed_tolerance {
                return ActionState::Stalled;
            }
        }
        if elapsed >= retreat + back {
            ActionState::Ready
        } else {
            ActionState::Cycling { elapsed }
        }
    }

    pub fn fire(&mut self) -> bool {
        if !matches!(self.action, ActionState::Ready)
            || self.ammo == 0
            || self.overheated()
            || self.wear >= 1.0
        {
            return false;
        }
        self.ammo -= 1;
        self.action = ActionState::Cycling { elapsed: 0 };
        self.heat = (self.heat + self.bake.heat_per_shot).min(1.0);
        let curve_position = self.heat * 4.0;
        let lower = (curve_position as usize).min(3);
        let fraction = curve_position - lower as f32;
        let a = self.bake.wear_by_heat[lower];
        let b = self.bake.wear_by_heat[lower + 1];
        let wear = self.bake.wear_per_shot * (a + (b - a) * fraction);
        self.wear = (self.wear + wear).clamp(0.0, 1.0);
        true
    }

    pub fn cool(&mut self, delta_seconds: f32) {
        self.heat = (self.heat - self.bake.cooling_per_second * delta_seconds).max(0.0);
    }

    pub fn overheated(&self) -> bool {
        self.heat >= self.bake.heat_limit
    }

    fn cycle_lengths(&self) -> (u16, u16) {
        (
            u16::from(self.bake.action.retreat_ticks.max(1)),
            u16::from(self.bake.action.return_ticks.max(1)),
        )
    }

    pub fn cycle_view(&self) -> CycleView {
        let (phase, carrier_travel, magazine_travel) = match self.action {
            ActionState::Ready if self.ammo == 0 => (ActionPhase::Empty, 1.0, 0.0),
            ActionState::Ready => (ActionPhase::Ready, 0.0, 0.0),
            ActionState::Stalled => (ActionPhase::Stalled, 1.0, 0.0),
            ActionState::Cycling { elapsed } => {
                let (retreat, back) = self.cycle_lengths();
                let travel = if elapsed <= retreat {
                    f32::from(elapsed) / f32::from(retreat)
                } else {
                    1.0 - f32::from(elapsed - retreat) / f32::from(back)
                };
                (ActionPhase::Cycling, travel.clamp(0.0, 1.0), 0.0)
            }
            ActionState::Reloading {
                elapsed,
                start_carrier,
            } => {
                let progress = f32::from(elapsed) / f32::from(self.bake.action.reload_ticks.max(1));
                let magazine = (1.0 - (2.0 * progress - 1.0).abs()).clamp(0.0, 1.0);
                let carrier = start_carrier * ((1.0 - progress) * 3.0).clamp(0.0, 1.0);
                (ActionPhase::Reloading, carrier, magazine)
            }
        };
        CycleView {
            ammo: self.ammo,
            capacity: self.bake.action.capacity,
            carrier_travel,
            magazine_travel,
            phase,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn weapon(capacity: u8) -> RuntimeWeapon {
        let mut bake = weapon_sim::bake(&weapon_sim::training_design()).unwrap();
        bake.action.capacity = capacity;
        bake.action.retreat_ticks = 3;
        bake.action.return_ticks = 5;
        bake.action.reload_ticks = 20;
        bake.action.feed_tolerance = 1.0;
        RuntimeWeapon::new(bake)
    }

    fn ticks(weapon: &mut RuntimeWeapon, count: usize) {
        for _ in 0..count {
            weapon.tick(false);
        }
    }

    #[test]
    fn magazine_depletes_and_refills_only_after_a_reload() {
        let mut weapon = weapon(2);
        assert_eq!(weapon.cycle_view().ammo, 2);
        assert!(weapon.fire());
        assert!(!weapon.fire());
        ticks(&mut weapon, 3);
        assert_eq!(weapon.cycle_view().carrier_travel, 1.0);
        ticks(&mut weapon, 4);
        assert_eq!(weapon.cycle_view().ammo, 1);
        assert!(!weapon.fire());
        ticks(&mut weapon, 1);
        assert!(weapon.fire());
        ticks(&mut weapon, 3);
        assert_eq!(weapon.cycle_view().phase, ActionPhase::Empty);
        assert!(!weapon.fire());

        weapon.tick(true);
        assert_eq!(weapon.cycle_view().phase, ActionPhase::Reloading);
        ticks(&mut weapon, 10);
        assert_eq!(weapon.cycle_view().magazine_travel, 1.0);
        assert_eq!(weapon.cycle_view().ammo, 0);
        assert!(!weapon.fire());
        ticks(&mut weapon, 10);
        assert_eq!(weapon.cycle_view().phase, ActionPhase::Ready);
        assert_eq!(weapon.cycle_view().ammo, 2);
        assert!(weapon.fire());
    }

    #[test]
    fn virtual_feed_stall_keeps_ammo_and_reload_clears_it() {
        let mut weapon = weapon(3);
        weapon.bake.action.feed_tolerance = 0.2;
        weapon.wear = 0.6;
        assert!(weapon.fire());
        ticks(&mut weapon, 3);
        assert_eq!(weapon.cycle_view().phase, ActionPhase::Stalled);
        assert_eq!(weapon.cycle_view().ammo, 2);
        assert!(!weapon.fire());
        weapon.tick(true);
        ticks(&mut weapon, 20);
        assert_eq!(weapon.cycle_view().phase, ActionPhase::Ready);
        assert_eq!(weapon.cycle_view().ammo, 3);
        assert!(weapon.wear >= 0.6);
    }

    #[test]
    fn a_short_reload_press_during_cycle_is_safe_to_queue() {
        let mut weapon = weapon(4);
        assert!(weapon.fire());
        weapon.tick(true);
        assert_eq!(weapon.cycle_view().phase, ActionPhase::Cycling);
        ticks(&mut weapon, 7);
        assert_eq!(weapon.cycle_view().phase, ActionPhase::Reloading);
        assert_eq!(weapon.cycle_view().ammo, 3);
        ticks(&mut weapon, 20);
        assert_eq!(weapon.cycle_view().ammo, 4);
    }
}
