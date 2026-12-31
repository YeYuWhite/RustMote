//! Pure, connection-scoped state machine for the optional experimental host microphone.
//! No Bluetooth or keyboard operation can occur here.
use std::time::{Duration, Instant};
pub fn safe_output(s: &str) -> bool {
    s.trim()
        .to_ascii_uppercase()
        .strip_prefix('F')
        .and_then(|n| n.parse::<u8>().ok())
        .is_some_and(|n| (13..=24).contains(&n))
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    Idle,
    Probe,
    Opening,
    AwaitFrame,
    Streaming,
    Closing,
    Blocked,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    None,
    Probe,
    Qualified,
    Open,
    Start,
    Audio,
    CloseNormal,
    Abort,
    Black,
    CloseLate,
}
pub struct Alt {
    pub phase: Phase,
    qualified: bool,
    held: bool,
    since: Instant,
    last_audio: Instant,
}
impl Alt {
    pub fn new(now: Instant) -> Self {
        Self {
            phase: Phase::Idle,
            qualified: false,
            held: false,
            since: now,
            last_audio: now,
        }
    }
    pub fn held(&self) -> bool {
        self.held
    }
    pub fn busy(&self) -> bool {
        matches!(
            self.phase,
            Phase::Opening | Phase::AwaitFrame | Phase::Streaming | Phase::Closing
        )
    }
    pub fn down(&mut self, now: Instant, allowed: bool) -> Action {
        if self.held {
            return Action::None;
        }
        self.held = true;
        if !allowed || self.phase != Phase::Idle {
            return Action::None;
        }
        self.since = now;
        if !self.qualified {
            self.phase = Phase::Probe;
            Action::Probe
        } else {
            self.phase = Phase::Opening;
            Action::Open
        }
    }
    pub fn up(&mut self, now: Instant) -> Action {
        if !self.held {
            return Action::None;
        }
        self.held = false;
        match self.phase {
            Phase::Probe => {
                self.phase = Phase::Idle;
                if now.duration_since(self.since) >= Duration::from_millis(80)
                    && now.duration_since(self.since) < Duration::from_secs(5)
                {
                    self.qualified = true;
                    Action::Qualified
                } else {
                    Action::None
                }
            }
            Phase::Streaming => {
                self.phase = Phase::Closing;
                self.since = now;
                Action::CloseNormal
            }
            Phase::Opening | Phase::AwaitFrame => self.abort(now),
            _ => Action::None,
        }
    }
    pub fn abort(&mut self, now: Instant) -> Action {
        if self.busy() {
            self.phase = Phase::Blocked;
            self.since = now;
            Action::Abort
        } else {
            if self.phase == Phase::Probe {
                self.phase = Phase::Idle;
            }
            Action::None
        }
    }
    pub fn start(&mut self, v: &[u8], now: Instant) -> Action {
        let host = v.get(1) == Some(&0);
        if host
            && v.len() >= 4
            && v[..4] == [4, 0, 2, 0]
            && self.phase == Phase::Opening
            && self.held
            && now.duration_since(self.since) < Duration::from_millis(1500)
        {
            self.phase = Phase::AwaitFrame;
            return Action::None;
        }
        if host {
            if self.busy() {
                return self.abort(now);
            }
            // Never route an unsolicited/late host start into original physical mic.
            self.phase = Phase::Blocked;
            return Action::CloseLate;
        }
        if self.busy() {
            return self.abort(now);
        }
        if self.phase == Phase::Blocked {
            return Action::None;
        }
        if self.phase == Phase::Probe {
            self.phase = Phase::Idle;
        }
        Action::Black
    }
    pub fn frame(&mut self, len: usize, now: Instant) -> Action {
        if len != 128 {
            return if matches!(self.phase, Phase::AwaitFrame | Phase::Streaming) {
                self.abort(now)
            } else {
                Action::None
            };
        }
        match self.phase {
            Phase::AwaitFrame
                if self.held && now.duration_since(self.since) < Duration::from_millis(1500) =>
            {
                self.phase = Phase::Streaming;
                self.last_audio = now;
                Action::Start
            }
            Phase::Streaming if self.held => {
                self.last_audio = now;
                Action::Audio
            }
            _ => Action::None,
        }
    }
    pub fn stop(&mut self, now: Instant) -> Action {
        if self.phase == Phase::Closing {
            self.phase = Phase::Idle;
            Action::None
        } else if self.busy() {
            self.abort(now)
        } else {
            Action::None
        }
    }
    pub fn tick(&mut self, now: Instant) -> Action {
        match self.phase {
            Phase::Probe if now.duration_since(self.since) >= Duration::from_secs(5) => {
                self.phase = Phase::Idle;
                Action::None
            }
            Phase::Opening | Phase::AwaitFrame
                if now.duration_since(self.since) >= Duration::from_millis(1500) =>
            {
                self.abort(now)
            }
            Phase::Streaming
                if now.duration_since(self.since) >= Duration::from_secs(89)
                    || now.duration_since(self.last_audio) >= Duration::from_millis(1500) =>
            {
                self.abort(now)
            }
            Phase::Closing if now.duration_since(self.since) >= Duration::from_secs(2) => {
                self.abort(now)
            }
            _ => Action::None,
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    fn qualify(a: &mut Alt, t: Instant) {
        assert_eq!(a.down(t, true), Action::Probe);
        assert_eq!(a.up(t + Duration::from_millis(100)), Action::Qualified);
    }
    #[test]
    fn qualified_normal_host_sequence() {
        let t = Instant::now();
        let mut a = Alt::new(t);
        qualify(&mut a, t);
        assert_eq!(a.down(t + Duration::from_secs(1), true), Action::Open);
        let t = t + Duration::from_secs(1);
        assert_eq!(a.down(t, true), Action::None);
        assert_eq!(a.start(&[4, 0, 2, 0], t), Action::None);
        assert_eq!(a.frame(128, t), Action::Start);
        assert_eq!(a.frame(128, t), Action::Audio);
        assert_eq!(a.up(t), Action::CloseNormal);
        assert_eq!(a.stop(t), Action::None);
        assert_eq!(a.phase, Phase::Idle);
    }
    #[test]
    fn no_response_late_start_never_starts() {
        let t = Instant::now();
        let mut a = Alt::new(t);
        qualify(&mut a, t);
        let t = t + Duration::from_secs(1);
        assert_eq!(a.down(t, true), Action::Open);
        assert_eq!(a.tick(t + Duration::from_secs(2)), Action::Abort);
        assert_eq!(
            a.start(&[4, 0, 2, 0], t + Duration::from_secs(3)),
            Action::CloseLate
        );
        assert_eq!(a.frame(128, t + Duration::from_secs(3)), Action::None);
        assert_eq!(a.up(t + Duration::from_secs(3)), Action::None);
        assert_eq!(a.down(t + Duration::from_secs(4), true), Action::None);
    }
    #[test]
    fn short_probe_lost_release_reconnect_black() {
        let t = Instant::now();
        let mut a = Alt::new(t);
        assert_eq!(a.down(t, true), Action::Probe);
        assert_eq!(a.up(t + Duration::from_millis(1)), Action::None);
        assert_eq!(a.down(t + Duration::from_secs(1), true), Action::Probe);
        assert_eq!(a.tick(t + Duration::from_secs(7)), Action::None);
        assert_eq!(
            a.start(&[4, 3, 2, 1], t + Duration::from_secs(7)),
            Action::Black
        );
        let mut a = Alt::new(t);
        assert_eq!(a.down(t, false), Action::None);
        assert_eq!(a.up(t), Action::None);
        assert_eq!(a.down(t, true), Action::Probe);
    }
    #[test]
    fn overlap_and_bad_start_cancel() {
        let t = Instant::now();
        let mut a = Alt::new(t);
        qualify(&mut a, t);
        let t = t + Duration::from_secs(1);
        a.down(t, true);
        assert_eq!(a.start(&[4, 3, 2, 1], t), Action::Abort);
        assert_eq!(a.frame(128, t), Action::None);
        let mut a = Alt::new(t);
        qualify(&mut a, t);
        let t = t + Duration::from_secs(1);
        a.down(t, true);
        assert_eq!(a.start(&[4, 0, 1, 0], t), Action::Abort);
    }
    #[test]
    fn invalid_frame_and_early_release_fail_closed() {
        let t = Instant::now();
        let mut a = Alt::new(t);
        qualify(&mut a, t);
        let t = t + Duration::from_secs(1);
        assert_eq!(a.down(t, true), Action::Open);
        assert_eq!(a.start(&[4, 0, 2, 0], t), Action::None);
        assert_eq!(a.frame(127, t), Action::Abort);
        assert_eq!(a.frame(128, t), Action::None);
        let mut a = Alt::new(t);
        qualify(&mut a, t);
        let t = t + Duration::from_secs(1);
        assert_eq!(a.down(t, true), Action::Open);
        assert_eq!(a.up(t), Action::Abort);
        assert_eq!(a.start(&[4, 0, 2, 0], t), Action::CloseLate);
    }
    #[test]
    fn streaming_watchdog_and_missing_stop_ack_fail_closed() {
        let t = Instant::now();
        let mut a = Alt::new(t);
        qualify(&mut a, t);
        let t = t + Duration::from_secs(1);
        a.down(t, true);
        a.start(&[4, 0, 2, 0], t);
        assert_eq!(a.frame(128, t), Action::Start);
        assert_eq!(a.tick(t + Duration::from_millis(1500)), Action::Abort);
        let mut a = Alt::new(t);
        qualify(&mut a, t);
        let t = t + Duration::from_secs(1);
        a.down(t, true);
        a.start(&[4, 0, 2, 0], t);
        assert_eq!(a.frame(128, t), Action::Start);
        assert_eq!(a.up(t), Action::CloseNormal);
        assert_eq!(a.tick(t + Duration::from_secs(2)), Action::Abort);
    }
}
