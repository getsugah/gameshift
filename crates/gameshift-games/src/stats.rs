//! Frame-time statistics with constant cost per frame: a fixed histogram for
//! percentiles and one point per second of play for the timeline.
use crate::{FrameTimes, Game, Session, PAUSE_SECONDS, SCHEMA_VERSION};
use serde::{Deserialize, Serialize};

/// Histogram resolution: 0.05 ms per bucket, up to 250 ms (slower frames share the last bucket).
const BUCKET_SECONDS: f64 = 0.000_05;
const BUCKETS: usize = 5000;
/// Timeline size stored in a session file.
pub const TIMELINE_POINTS: usize = 600;

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq)]
pub struct Point {
    /// Active play time at the end of the point, in seconds.
    pub t: f64,
    pub fps: f64,
    /// Slowest frame of the point, in milliseconds.
    pub frame_time_max_ms: f64,
}

#[derive(Debug, Clone)]
pub struct FrameStats {
    histogram: Vec<u32>,
    frames: u64,
    active: f64,
    max: f64,
    pauses: u32,
    seconds: Vec<Point>,
    second_frames: u32,
    second_time: f64,
    second_max: f64,
}
impl Default for FrameStats {
    fn default() -> Self {
        Self {
            histogram: vec![0; BUCKETS],
            frames: 0,
            active: 0.,
            max: 0.,
            pauses: 0,
            seconds: Vec::new(),
            second_frames: 0,
            second_time: 0.,
            second_max: 0.,
        }
    }
}
impl FrameStats {
    /// Record the interval between two presents, in seconds.
    pub fn record(&mut self, interval: f64) {
        if !interval.is_finite() || interval <= 0. {
            return;
        }
        if interval > PAUSE_SECONDS {
            self.pauses = self.pauses.saturating_add(1);
            return;
        }
        let bucket = ((interval / BUCKET_SECONDS) as usize).min(BUCKETS - 1);
        self.histogram[bucket] = self.histogram[bucket].saturating_add(1);
        self.frames += 1;
        self.active += interval;
        self.max = self.max.max(interval);
        self.second_frames += 1;
        self.second_time += interval;
        self.second_max = self.second_max.max(interval);
        if self.second_time >= 1. {
            self.seconds.push(Point {
                t: self.active,
                fps: self.second_frames as f64 / self.second_time,
                frame_time_max_ms: self.second_max * 1000.,
            });
            self.second_frames = 0;
            self.second_time = 0.;
            self.second_max = 0.;
        }
    }
    pub fn frames(&self) -> u64 {
        self.frames
    }
    pub fn active_seconds(&self) -> f64 {
        self.active
    }
    /// Frame time (seconds) below which `fraction` of the frames fall (bucket upper bound).
    pub fn percentile(&self, fraction: f64) -> Option<f64> {
        if self.frames == 0 {
            return None;
        }
        let wanted = ((self.frames as f64 * fraction).ceil() as u64).clamp(1, self.frames);
        let mut seen = 0u64;
        for (index, count) in self.histogram.iter().enumerate() {
            seen += *count as u64;
            if seen >= wanted {
                return Some(((index + 1) as f64 * BUCKET_SECONDS).min(self.max));
            }
        }
        Some(self.max)
    }
    /// Timeline merged down to at most `points` points (FPS weighted by time, max kept).
    pub fn timeline(&self, points: usize) -> Vec<Point> {
        let seconds = &self.seconds;
        if seconds.len() <= points || points == 0 {
            return seconds.clone();
        }
        let group = seconds.len().div_ceil(points);
        let mut previous = 0.;
        seconds
            .chunks(group)
            .map(|chunk| {
                let end = chunk.last().map_or(previous, |p| p.t);
                let frames: f64 = chunk
                    .iter()
                    .scan(previous, |start, p| {
                        let span = p.t - *start;
                        *start = p.t;
                        Some(p.fps * span)
                    })
                    .sum();
                let span = (end - previous).max(f64::EPSILON);
                previous = end;
                Point {
                    t: end,
                    fps: frames / span,
                    frame_time_max_ms: chunk.iter().map(|p| p.frame_time_max_ms).fold(0., f64::max),
                }
            })
            .collect()
    }
    /// Session record for the frames seen so far; display fields (GPU, resolution) are filled by the caller.
    pub fn session(&self, game: Game, pid: u32, started_at: u64, updated_at: u64, finished: bool) -> Session {
        let fps = |seconds: Option<f64>| seconds.filter(|s| *s > 0.).map_or(0., |s| 1. / s);
        let ms = |seconds: Option<f64>| seconds.map_or(0., |s| s * 1000.);
        Session {
            schema_version: SCHEMA_VERSION,
            layer_version: env!("CARGO_PKG_VERSION").into(),
            pid,
            started_at,
            updated_at,
            finished,
            game,
            gpu: None,
            width: None,
            height: None,
            present_mode: None,
            frames: self.frames,
            active_seconds: self.active,
            pauses: self.pauses,
            fps_average: if self.active > 0. { self.frames as f64 / self.active } else { 0. },
            fps_low_1: fps(self.percentile(0.99)),
            fps_low_0_1: fps(self.percentile(0.999)),
            frame_time_ms: FrameTimes {
                average: if self.frames > 0 { self.active / self.frames as f64 * 1000. } else { 0. },
                p50: ms(self.percentile(0.5)),
                p99: ms(self.percentile(0.99)),
                p99_9: ms(self.percentile(0.999)),
                max: self.max * 1000.,
            },
            timeline: self.timeline(TIMELINE_POINTS),
            fps_now: None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn steady_60_fps_with_rare_stutters_gives_expected_lows() {
        let mut stats = FrameStats::default();
        for i in 0..10_000 {
            // 1 frame in 200 takes 50 ms: 0.5 % of frames, so it shows in the 0.1 % low only.
            stats.record(if i % 200 == 0 { 0.050 } else { 1. / 60. });
        }
        let session = stats.session(Game::identify("/usr/bin/game", &[], None), 1, 0, 0, true);
        assert!((session.fps_average - 10_000. / session.active_seconds).abs() < 1e-9);
        assert!((session.fps_low_1 - 60.).abs() < 0.2, "{}", session.fps_low_1);
        assert!((session.fps_low_0_1 - 20.).abs() < 0.1, "{}", session.fps_low_0_1);
        assert!((session.frame_time_ms.max - 50.).abs() < 1e-9);
        assert_eq!(session.frames, 10_000);
    }
    #[test]
    fn pauses_are_not_frames_and_bad_intervals_are_ignored() {
        let mut stats = FrameStats::default();
        stats.record(0.010);
        stats.record(5.);
        stats.record(f64::NAN);
        stats.record(-1.);
        assert_eq!(stats.frames(), 1);
        assert!((stats.active_seconds() - 0.010).abs() < 1e-12);
        assert_eq!(stats.session(Game::identify("g", &[], None), 1, 0, 0, false).pauses, 1);
        assert_eq!(FrameStats::default().percentile(0.99), None);
    }
    #[test]
    fn timeline_has_one_point_per_second_and_is_merged_to_the_limit() {
        let mut stats = FrameStats::default();
        // 30 minutes: 15 min at 100 FPS then 15 min at 50 FPS.
        for _ in 0..90_000 {
            stats.record(0.010);
        }
        for _ in 0..45_000 {
            stats.record(0.020);
        }
        assert_eq!(stats.seconds.len(), 1800);
        let merged = stats.timeline(TIMELINE_POINTS);
        assert_eq!(merged.len(), TIMELINE_POINTS);
        assert!((merged[0].fps - 100.).abs() < 0.5);
        assert!((merged.last().unwrap().fps - 50.).abs() < 0.5);
        assert!((merged.last().unwrap().t - 1800.).abs() < 1.);
        assert!((merged.last().unwrap().frame_time_max_ms - 20.).abs() < 1e-6);
    }
}
