//! Procedural, asset-free sound effects for the local weapon mechanism.

mod mechanism;
mod synthesis;

use mechanism::MechanismTracker;
use rodio::{OutputStream, OutputStreamHandle, buffer::SamplesBuffer};

/// Sounds produced by firing and manipulating the local weapon.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SoundEffect {
    Shot,
    CarrierOut,
    CarrierReturn,
    MagazineOut,
    MagazineIn,
}

struct AudioOutput {
    // The stream must outlive its handle for playback to continue.
    _stream: OutputStream,
    handle: OutputStreamHandle,
}

/// Plays procedural weapon sounds, or silently does nothing when unavailable.
pub struct AudioSystem {
    output: Option<AudioOutput>,
    tracker: MechanismTracker,
}

impl AudioSystem {
    /// Opens the default output device, disabling audio if none is available.
    pub fn new() -> Self {
        let output = match OutputStream::try_default() {
            Ok((stream, handle)) => Some(AudioOutput {
                _stream: stream,
                handle,
            }),
            Err(error) => {
                eprintln!("game-audio: no output device; audio disabled: {error}");
                None
            }
        };

        Self {
            output,
            tracker: MechanismTracker::default(),
        }
    }

    /// Observes a weapon snapshot and plays sounds for new mechanism events.
    pub fn update(
        &mut self,
        ammo: u8,
        phase: engine_core::ActionPhase,
        carrier_travel: f32,
        magazine_travel: f32,
    ) {
        for effect in self
            .tracker
            .update(ammo, phase, carrier_travel, magazine_travel)
        {
            self.play(effect);
        }
    }

    /// Plays an effect immediately, independently of mechanism tracking.
    pub fn play(&mut self, effect: SoundEffect) {
        let Some(output) = &self.output else {
            return;
        };

        let source = SamplesBuffer::new(1, synthesis::SAMPLE_RATE, synthesis::render(effect));
        if let Err(error) = output.handle.play_raw(source) {
            eprintln!("game-audio: playback failed; audio disabled: {error}");
            self.output = None;
        }
    }

    /// Clears mechanism history when switching to a different weapon snapshot.
    pub fn reset(&mut self) {
        self.tracker = MechanismTracker::default();
    }

    /// Returns whether an output stream is currently available.
    pub fn is_available(&self) -> bool {
        self.output.is_some()
    }
}

impl Default for AudioSystem {
    fn default() -> Self {
        Self::new()
    }
}
