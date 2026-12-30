//! The last few seconds of a game, already compressed, held in memory.

use std::collections::VecDeque;
use std::sync::Arc;

/// Every time here is in 100-nanosecond units, which is what Windows uses.
pub const SECOND: i64 = 10_000_000;

#[derive(Clone)]
pub struct Frame {
    pub time: i64,
    /// H.264, with start codes.
    pub data: Arc<[u8]>,
    /// A picture that can be shown without the ones before it.
    pub key: bool,
}

#[derive(Clone)]
pub struct Sound {
    pub time: i64,
    /// One AAC frame.
    pub data: Arc<[u8]>,
}

#[derive(Default)]
pub struct Ring {
    keep: i64,
    video: VecDeque<Frame>,
    audio: VecDeque<Sound>,
}

impl Ring {
    pub fn new(seconds: u32) -> Self {
        Self {
            keep: i64::from(seconds) * SECOND,
            ..Self::default()
        }
    }

    pub fn push_frame(&mut self, frame: Frame) {
        // A clip cannot start in the middle of a group of pictures.
        if self.video.is_empty() && !frame.key {
            return;
        }
        let oldest_wanted = frame.time - self.keep;
        self.video.push_back(frame);
        // Drop whole groups, and only while what is left still reaches back far enough.
        while let Some(next) = self
            .video
            .iter()
            .skip(1)
            .position(|frame| frame.key)
            .map(|index| index + 1)
        {
            if self.video[next].time > oldest_wanted {
                break;
            }
            self.video.drain(..next);
        }
        self.trim_audio();
    }

    pub fn push_sound(&mut self, sound: Sound) {
        self.audio.push_back(sound);
        self.trim_audio();
    }

    fn trim_audio(&mut self) {
        let Some(start) = self.video.front().map(|frame| frame.time) else {
            // Nothing to go with yet: keep only what could still matter.
            let newest = self.audio.back().map_or(0, |sound| sound.time);
            while self
                .audio
                .front()
                .is_some_and(|s| s.time < newest - self.keep)
            {
                self.audio.pop_front();
            }
            return;
        };
        while self.audio.front().is_some_and(|sound| sound.time < start) {
            self.audio.pop_front();
        }
    }

    /// How much could be saved right now.
    #[cfg(test)]
    fn length(&self) -> i64 {
        match (self.video.front(), self.video.back()) {
            (Some(first), Some(last)) => last.time - first.time,
            _ => 0,
        }
    }

    /// A copy to write out while recording carries on. The bytes are shared.
    pub fn snapshot(&self) -> (Vec<Frame>, Vec<Sound>) {
        (
            self.video.iter().cloned().collect(),
            self.audio.iter().cloned().collect(),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn frame(time: i64, key: bool) -> Frame {
        Frame {
            time,
            data: Arc::from([0u8]),
            key,
        }
    }

    /// Ten pictures a second with a key picture every second.
    fn filled(keep: u32, seconds: i64) -> Ring {
        let mut ring = Ring::new(keep);
        for n in 0..seconds * 10 {
            let time = n * SECOND / 10;
            ring.push_sound(Sound {
                time,
                data: Arc::from([0u8]),
            });
            ring.push_frame(frame(time, n % 10 == 0));
        }
        ring
    }

    #[test]
    fn keeps_at_least_what_was_asked_and_at_most_a_group_more() {
        let ring = filled(5, 60);
        assert!(ring.length() >= 5 * SECOND, "{}", ring.length());
        assert!(ring.length() < 6 * SECOND, "{}", ring.length());
        let (video, audio) = ring.snapshot();
        assert!(video[0].key);
        assert!(audio[0].time >= video[0].time);
    }

    #[test]
    fn keeps_everything_while_there_is_less_than_asked() {
        assert_eq!(filled(30, 3).snapshot().0.len(), 30);
    }

    #[test]
    fn never_starts_on_a_picture_that_needs_an_earlier_one() {
        let mut ring = Ring::new(5);
        ring.push_frame(frame(0, false));
        assert_eq!(ring.length(), 0);
        assert!(ring.snapshot().0.is_empty());
    }
}
