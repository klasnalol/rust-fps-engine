use engine_core::ActionPhase;

use crate::SoundEffect;

#[derive(Clone, Copy)]
struct Snapshot {
    ammo: u8,
    phase: ActionPhase,
    carrier_travel: f32,
}

/// Converts weapon snapshots into edge-triggered sounds without doing I/O.
#[derive(Default)]
pub(crate) struct MechanismTracker {
    previous: Option<Snapshot>,
}

impl MechanismTracker {
    pub(crate) fn update(
        &mut self,
        ammo: u8,
        phase: ActionPhase,
        carrier_travel: f32,
        magazine_travel: f32,
    ) -> Vec<SoundEffect> {
        // Reload phase edges, rather than animation interpolation, define the
        // start and completion sounds. Keep the travel in the update contract
        // so callers can pass their complete render snapshot.
        let _ = magazine_travel;
        let current = Snapshot {
            ammo,
            phase,
            carrier_travel,
        };
        let Some(previous) = self.previous.replace(current) else {
            return Vec::new();
        };

        let mut events = Vec::with_capacity(2);
        if current.ammo < previous.ammo {
            // One snapshot represents one local shot, even if a delayed
            // snapshot happens to skip over more than one ammunition count.
            events.push(SoundEffect::Shot);
        }

        if previous.carrier_travel < 1.0 && current.carrier_travel >= 1.0 {
            events.push(SoundEffect::CarrierOut);
        }

        if previous.phase == ActionPhase::Cycling
            && current.phase != ActionPhase::Cycling
            && current.carrier_travel <= 0.0
        {
            // Empty and stalled actions remain at full rear travel, so only a
            // returned carrier produces the closing clack.
            events.push(SoundEffect::CarrierReturn);
        }

        if previous.phase != ActionPhase::Reloading && current.phase == ActionPhase::Reloading {
            events.push(SoundEffect::MagazineOut);
        }

        if previous.phase == ActionPhase::Reloading && current.phase != ActionPhase::Reloading {
            events.push(SoundEffect::MagazineIn);
        }

        events
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn update(
        tracker: &mut MechanismTracker,
        ammo: u8,
        phase: ActionPhase,
        carrier: f32,
    ) -> Vec<SoundEffect> {
        tracker.update(ammo, phase, carrier, 0.0)
    }

    #[test]
    fn first_snapshot_never_emits_events() {
        for (ammo, phase, carrier) in [
            (20, ActionPhase::Ready, 0.0),
            (19, ActionPhase::Cycling, 1.0),
            (0, ActionPhase::Reloading, 0.5),
        ] {
            let mut tracker = MechanismTracker::default();
            assert!(update(&mut tracker, ammo, phase, carrier).is_empty());
        }
    }

    #[test]
    fn ammo_decrease_emits_one_shot_without_repeating() {
        let mut tracker = MechanismTracker::default();
        assert!(update(&mut tracker, 3, ActionPhase::Ready, 0.0).is_empty());
        assert_eq!(
            update(&mut tracker, 2, ActionPhase::Cycling, 0.0),
            [SoundEffect::Shot]
        );
        assert!(update(&mut tracker, 2, ActionPhase::Cycling, 0.0).is_empty());
        assert!(update(&mut tracker, 3, ActionPhase::Cycling, 0.0).is_empty());
    }

    #[test]
    fn skipped_ammo_counts_do_not_stack_duplicate_shots() {
        let mut tracker = MechanismTracker::default();
        update(&mut tracker, 5, ActionPhase::Ready, 0.0);
        assert_eq!(
            update(&mut tracker, 2, ActionPhase::Cycling, 0.0),
            [SoundEffect::Shot]
        );
    }

    #[test]
    fn full_rear_travel_and_completed_cycle_each_sound_once() {
        let mut tracker = MechanismTracker::default();
        update(&mut tracker, 2, ActionPhase::Ready, 0.0);
        assert_eq!(
            update(&mut tracker, 1, ActionPhase::Cycling, 0.0),
            [SoundEffect::Shot]
        );
        assert!(update(&mut tracker, 1, ActionPhase::Cycling, 0.5).is_empty());
        assert_eq!(
            update(&mut tracker, 1, ActionPhase::Cycling, 1.0),
            [SoundEffect::CarrierOut]
        );
        assert!(update(&mut tracker, 1, ActionPhase::Cycling, 1.0).is_empty());
        assert!(update(&mut tracker, 1, ActionPhase::Cycling, 0.25).is_empty());
        assert_eq!(
            update(&mut tracker, 1, ActionPhase::Ready, 0.0),
            [SoundEffect::CarrierReturn]
        );
        assert!(update(&mut tracker, 1, ActionPhase::Ready, 0.0).is_empty());
    }

    #[test]
    fn empty_or_stalled_carrier_does_not_report_a_return() {
        for final_phase in [ActionPhase::Empty, ActionPhase::Stalled] {
            let mut tracker = MechanismTracker::default();
            update(&mut tracker, 1, ActionPhase::Ready, 0.0);
            update(&mut tracker, 0, ActionPhase::Cycling, 0.75);
            assert_eq!(
                update(&mut tracker, 0, final_phase, 1.0),
                [SoundEffect::CarrierOut]
            );
        }
    }

    #[test]
    fn reload_start_and_completion_each_sound_once() {
        let mut tracker = MechanismTracker::default();
        update(&mut tracker, 0, ActionPhase::Empty, 1.0);
        assert_eq!(
            update(&mut tracker, 0, ActionPhase::Reloading, 0.9),
            [SoundEffect::MagazineOut]
        );
        assert!(update(&mut tracker, 0, ActionPhase::Reloading, 0.0).is_empty());
        assert_eq!(
            update(&mut tracker, 20, ActionPhase::Ready, 0.0),
            [SoundEffect::MagazineIn]
        );
        assert!(update(&mut tracker, 20, ActionPhase::Ready, 0.0).is_empty());
    }

    #[test]
    fn cycle_return_and_queued_reload_can_share_a_snapshot() {
        let mut tracker = MechanismTracker::default();
        update(&mut tracker, 2, ActionPhase::Ready, 0.0);
        update(&mut tracker, 1, ActionPhase::Cycling, 0.2);
        assert_eq!(
            update(&mut tracker, 1, ActionPhase::Reloading, 0.0),
            [SoundEffect::CarrierReturn, SoundEffect::MagazineOut]
        );
    }
}
