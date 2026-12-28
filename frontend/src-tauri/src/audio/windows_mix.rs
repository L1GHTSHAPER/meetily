use super::{
    devices::{AudioDevice, DeviceType as Endpoint},
    recording_preferences::RecordingPreferences,
    recording_state::DeviceType,
};
use std::collections::VecDeque;

pub(super) fn additional_devices(
    prefs: &RecordingPreferences,
    mic: Option<&AudioDevice>,
    output: Option<&AudioDevice>,
) -> Vec<AudioDevice> {
    let mut extra = Vec::new();
    for (ids, role, primary) in [
        (&prefs.additional_mics, Endpoint::Input, mic),
        (&prefs.additional_outputs, Endpoint::Output, output),
    ] {
        for id in ids {
            let device = AudioDevice::new(id.clone(), role.clone());
            if !id.trim().is_empty() && Some(&device) != primary && !extra.contains(&device) {
                extra.push(device);
            }
        }
    }
    extra
}

// CPAL callback times fluctuate. Advance by the actual number of resampled
// frames until a discontinuity (e.g. an idle loopback endpoint) needs a new origin.
#[derive(Default)]
pub(super) struct SourceClock(Option<u64>);
impl SourceClock {
    pub fn start(&mut self, now: f64, frames: usize) -> f64 {
        let measured = ((now * 48000.).round() as u64).saturating_sub(frames as u64);
        let start = match self.0 {
            Some(next) if next.abs_diff(measured) < 2400 => next,
            Some(next) => next.max(measured),
            None => measured,
        };
        self.0 = Some(start + frames as u64);
        start as f64 / 48000.
    }
}

// One shared 48 kHz timeline. Sum simultaneous devices within a role, then
// use the existing mic/system mixer, VAD and recorder for the resulting pair.
#[derive(Default)]
pub(super) struct Timeline {
    cursor: u64,
    frames: VecDeque<[f32; 2]>,
}
const WINDOW: usize = 28_800;
const HOLD_BACK: usize = 9_600;
impl Timeline {
    pub fn push(&mut self, role: DeviceType, start: u64, data: &[f32]) {
        let channel = if role == DeviceType::Microphone { 0 } else { 1 };
        let skip = self.cursor.saturating_sub(start) as usize;
        if skip >= data.len() {
            return;
        }
        let offset = start.saturating_sub(self.cursor) as usize;
        // Don't allocate a full gap after sleep or a clock jump.
        if offset > 48000 * 5 + self.frames.len() {
            self.cursor = start.saturating_sub(self.frames.len() as u64);
        }
        let offset = start.saturating_sub(self.cursor) as usize;
        let data = &data[skip..];
        if self.frames.len() < offset + data.len() {
            self.frames.resize(offset + data.len(), [0.; 2]);
        }
        for (i, sample) in data.iter().enumerate() {
            self.frames[offset + i][channel] += sample;
        }
    }
    pub fn pop(&mut self, flush: bool) -> Option<(Vec<f32>, Vec<f32>, f64)> {
        if self.frames.is_empty() || (!flush && self.frames.len() < WINDOW + HOLD_BACK) {
            return None;
        }
        let count = self.frames.len().min(WINDOW);
        let time = self.cursor as f64 / 48000.;
        self.cursor += count as u64;
        let (mic, system) = self
            .frames
            .drain(..count)
            .map(|[a, b]| (a.clamp(-1., 1.), b.clamp(-1., 1.)))
            .unzip();
        Some((mic, system, time))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use DeviceType::*;
    #[test]
    fn concurrent_sources_share_one_timeline_and_flush_once() {
        let mut t = Timeline::default();
        t.push(Microphone, 0, &vec![0.25; 48000]);
        t.push(System, 12000, &vec![0.5; 24000]);
        t.push(Microphone, 12000, &vec![0.25; 24000]);
        t.push(System, 0, &vec![0.25; 48000]);
        let (a, b, ts) = t.pop(false).unwrap();
        assert_eq!((a.len(), b.len(), ts), (WINDOW, WINDOW, 0.));
        assert_eq!((a[0], b[0], a[12000], b[12000]), (0.25, 0.25, 0.5, 0.75));
        assert!(t.pop(false).is_none());
        let (a, b, ts) = t.pop(true).unwrap();
        assert_eq!(
            (a.len(), b.len(), ts),
            (48000 - WINDOW, 48000 - WINDOW, 0.6)
        );
        assert_eq!((a[0], b[0], a[8000], b[8000]), (0.5, 0.75, 0.25, 0.25));
        assert!(t.pop(true).is_none());
    }
    #[test]
    fn late_chunks_cannot_duplicate_emitted_samples() {
        let mut t = Timeline::default();
        t.push(System, 0, &[0.8; 4]);
        t.pop(true).unwrap();
        t.push(Microphone, 2, &[0.5; 4]);
        t.push(Microphone, 4, &[0.9; 2]);
        let (m, s, _) = t.pop(true).unwrap();
        assert_eq!(m, vec![1.; 2]);
        assert_eq!(s, vec![0.; 2]);
    }
    #[test]
    fn clock_handles_jitter_and_silence() {
        let mut clock = SourceClock::default();
        assert_eq!(clock.start(0.01, 480), 0.);
        assert_eq!(clock.start(0.021, 480), 0.01);
        assert_eq!(clock.start(1.01, 480), 1.);
    }
    #[test]
    fn selection_is_unique_by_role_and_preserves_old_settings() {
        let prefs: RecordingPreferences =
            serde_json::from_str(r#"{"save_folder":"test","auto_save":true,"file_format":"mp4"}"#)
                .unwrap();
        assert!(additional_devices(&prefs, None, None).is_empty());
        let mut prefs = prefs;
        prefs.additional_mics = vec!["A".into(), "B".into(), "B".into()];
        prefs.additional_outputs = vec!["B".into(), "C".into()];
        let prefs = serde_json::from_value(serde_json::to_value(prefs).unwrap()).unwrap();
        let devices = additional_devices(
            &prefs,
            Some(&AudioDevice::new("A".into(), Endpoint::Input)),
            Some(&AudioDevice::new("C".into(), Endpoint::Output)),
        );
        assert_eq!(
            devices,
            vec![
                AudioDevice::new("B".into(), Endpoint::Input),
                AudioDevice::new("B".into(), Endpoint::Output)
            ]
        );
    }
}
