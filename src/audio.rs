use cpal::{
    traits::{DeviceTrait, HostTrait, StreamTrait},
    SampleFormat, Stream,
};
use std::{
    collections::VecDeque,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex,
    },
};
const STEPS: [i32; 89] = [
    7, 8, 9, 10, 11, 12, 13, 14, 16, 17, 19, 21, 23, 25, 28, 31, 34, 37, 41, 45, 50, 55, 60, 66,
    73, 80, 88, 97, 107, 118, 130, 143, 157, 173, 190, 209, 230, 253, 279, 307, 337, 371, 408, 449,
    494, 544, 598, 658, 724, 796, 876, 963, 1060, 1166, 1282, 1411, 1552, 1707, 1878, 2066, 2272,
    2499, 2749, 3024, 3327, 3660, 4026, 4428, 4871, 5358, 5894, 6484, 7132, 7845, 8630, 9493,
    10442, 11487, 12635, 13899, 15289, 16818, 18500, 20350, 22385, 24686, 27086, 29794, 32767,
];
#[derive(Default)]
pub struct Decoder {
    p: i32,
    i: i32,
    dc: f32,
    prev: f32,
    auto: f32,
}
impl Decoder {
    fn sample(&mut self, n: u8) -> i32 {
        let step = STEPS[self.i as usize];
        let mut d = step >> 3;
        for j in 0..3 {
            if n & (1 << j) != 0 {
                d += step >> (2 - j)
            }
        }
        self.p = (self.p + if n & 8 != 0 { -d } else { d }).clamp(-32768, 32767);
        self.i = (self.i + [-1, -1, -1, -1, 2, 4, 6, 8][(n & 7) as usize]).clamp(0, 88);
        self.p
    }
    pub fn decode(&mut self, data: &[u8], gain: f32, agc: bool) -> ([f32; 768], f32) {
        let mut out = [0.; 768];
        let mut peak = 0f32;
        for (b, seg) in data.iter().zip(out.as_chunks_mut::<6>().0) {
            for (n, three) in [b >> 4, b & 15].into_iter().zip(seg.as_chunks_mut::<3>().0) {
                let x = self.sample(n) as f32 / 32768.;
                self.dc += 0.038 * (x - self.dc);
                let y = x - self.dc;
                for (j, v) in three.iter_mut().enumerate() {
                    *v = self.prev + (y - self.prev) * (j + 1) as f32 / 3.;
                }
                self.prev = y;
                peak = peak.max(y.abs());
            }
        }
        let target = (0.72 / peak.max(0.02)).clamp(0.25, 8.0);
        if self.auto == 0. {
            self.auto = 1.;
        }
        self.auto += (target - self.auto) * if target < self.auto { 0.65 } else { 0.035 };
        let g = if agc { self.auto * gain / 4.0 } else { gain };
        for x in &mut out {
            *x = (*x * g).tanh();
        }
        (out, (peak * g).tanh())
    }
}
pub fn cable(name: &str) -> bool {
    let s = name.to_uppercase();
    s.starts_with("CABLE INPUT (") && s.contains("VB-AUDIO")
}
fn device(selected: &str) -> Result<cpal::Device, String> {
    cpal::default_host()
        .output_devices()
        .map_err(|e| e.to_string())?
        .find(|d| {
            d.name().is_ok_and(|s| {
                if selected.is_empty() {
                    cable(&s)
                } else {
                    s == selected
                }
            })
        })
        .ok_or_else(|| {
            if selected.is_empty() {
                "找不到 CABLE Input，未向扬声器输出".into()
            } else {
                "所选输出设备不可用，请刷新设备".into()
            }
        })
}
pub fn available() -> bool {
    device("").is_ok()
}
type Queue = Arc<Mutex<VecDeque<f32>>>;
pub struct Sink {
    q: Queue,
    bad: Arc<AtomicBool>,
    _stream: Stream,
}
impl Sink {
    pub fn open(selected: &str) -> Result<Self, String> {
        let dev = device(selected)?;
        let format = dev
            .supported_output_configs()
            .map_err(|e| e.to_string())?
            .find(|f| {
                f.channels() == 2
                    && f.min_sample_rate().0 <= 48000
                    && f.max_sample_rate().0 >= 48000
                    && matches!(f.sample_format(), SampleFormat::F32 | SampleFormat::I16)
            })
            .ok_or("请将所选音频输出设置为双声道 48000 Hz")?
            .with_sample_rate(cpal::SampleRate(48000));
        let q = Arc::new(Mutex::new(VecDeque::with_capacity(36000)));
        let bad = Arc::new(AtomicBool::new(false));
        let stream = match format.sample_format() {
            SampleFormat::F32 => stream::<f32>,
            _ => stream::<i16>,
        }(&dev, &format.config(), q.clone(), bad.clone())
        .map_err(|e| e.to_string())?;
        stream.play().map_err(|e| e.to_string())?;
        Ok(Self {
            q,
            bad,
            _stream: stream,
        })
    }
    pub fn failed(&self) -> bool {
        self.bad.load(Ordering::Relaxed)
    }
    pub fn push(&self, b: &[f32]) {
        let mut q = self.q.lock().unwrap();
        let skip = (q.len() + b.len()).saturating_sub(36000);
        q.drain(..skip);
        q.extend(b);
    }
    // While opt-in PTT awaits focus, retain audio and original silence lead-in.
    // The limit is two seconds; overflow aborts rather than dropping speech.
    pub fn push_ptt(&self, b: &[f32]) -> bool {
        let mut q = self.q.lock().unwrap();
        if q.len() + b.len() > 96000 {
            return false;
        }
        q.extend(b);
        true
    }
    pub fn clear(&self) {
        self.q.lock().unwrap().clear()
    }
    pub fn pending(&self) -> bool {
        !self.q.lock().unwrap().is_empty()
    }
}
fn stream<T: cpal::SizedSample + cpal::FromSample<f32>>(
    dev: &cpal::Device,
    c: &cpal::StreamConfig,
    q: Queue,
    bad: Arc<AtomicBool>,
) -> Result<Stream, cpal::BuildStreamError> {
    dev.build_output_stream(
        c,
        move |dst: &mut [T], _| {
            let mut buf = q.try_lock().ok();
            for lr in dst.as_chunks_mut::<2>().0 {
                let x = buf.as_mut().and_then(|b| b.pop_front()).unwrap_or_default();
                lr.fill(T::from_sample(x));
            }
        },
        move |_| bad.store(true, Ordering::Relaxed),
        None,
    )
}
pub fn outputs() -> Vec<String> {
    cpal::default_host()
        .output_devices()
        .into_iter()
        .flatten()
        .filter_map(|d| {
            let name = d.name().ok()?;
            d.supported_output_configs()
                .ok()?
                .any(|f| {
                    f.channels() == 2
                        && f.min_sample_rate().0 <= 48000
                        && f.max_sample_rate().0 >= 48000
                        && matches!(f.sample_format(), SampleFormat::F32 | SampleFormat::I16)
                })
                .then_some(name)
        })
        .collect()
}
pub fn microphone(name: &str) -> bool {
    let s = name.to_uppercase();
    s.starts_with("CABLE OUTPUT (") && s.contains("VB-AUDIO")
}
fn mic() -> Option<cpal::Device> {
    cpal::default_host()
        .input_devices()
        .ok()?
        .find(|d| d.name().is_ok_and(|n| microphone(&n)))
}
pub fn mic_available() -> bool {
    mic().is_some()
}
type Peak = Arc<std::sync::atomic::AtomicU32>;
pub struct Meter {
    _stream: Stream,
    peak: Peak,
    pub started: std::time::Instant,
    bad: Arc<AtomicBool>,
}
fn monitor<T: cpal::SizedSample + Copy>(
    d: &cpal::Device,
    c: &cpal::StreamConfig,
    p: Peak,
    bad: Arc<AtomicBool>,
) -> Result<Stream, cpal::BuildStreamError>
where
    f32: cpal::FromSample<T>,
{
    d.build_input_stream(
        c,
        move |samples: &[T], _| {
            let level = samples
                .iter()
                .map(|&x| <f32 as cpal::Sample>::from_sample(x).abs())
                .fold(0f32, f32::max);
            p.fetch_max(level.to_bits(), Ordering::Relaxed);
        },
        move |_| bad.store(true, Ordering::Relaxed),
        None,
    )
}
impl Meter {
    pub fn start() -> Result<Self, String> {
        let d = mic().ok_or("找不到 CABLE Output")?;
        let fmt = d.default_input_config().map_err(|e| e.to_string())?;
        let peak = Peak::default();
        let bad = Arc::new(AtomicBool::new(false));
        let build = match fmt.sample_format() {
            SampleFormat::F32 => monitor::<f32>,
            SampleFormat::I16 => monitor::<i16>,
            SampleFormat::I32 => monitor::<i32>,
            _ => return Err("录制格式不支持".into()),
        };
        let stream =
            build(&d, &fmt.config(), peak.clone(), bad.clone()).map_err(|e| e.to_string())?;
        stream.play().map_err(|e| e.to_string())?;
        Ok(Self {
            _stream: stream,
            peak,
            bad,
            started: std::time::Instant::now(),
        })
    }
    pub fn level(&self) -> f32 {
        f32::from_bits(self.peak.swap(0, Ordering::Relaxed)).clamp(0., 1.)
    }
    pub fn failed(&self) -> bool {
        self.bad.load(Ordering::Relaxed)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn ima() {
        let mut d = Decoder::default();
        assert_eq!(d.sample(7), 11);
        assert_eq!(d.sample(15), -19);
        for _ in 0..255 {
            d.sample(7);
        }
        assert_eq!((d.p, d.i), (32767, 88));
    }
    #[test]
    fn silence() {
        let (f, p) = Decoder::default().decode(&[0; 128], 4., true);
        assert_eq!(p, 0.);
        assert_eq!(f, [0.; 768]);
    }
    #[test]
    fn safe_route() {
        assert!(!cable("Speakers"));
        assert!(!cable("CABLE Output (VB-Audio Virtual Cable)"));
        assert!(cable("CABLE Input (VB-Audio Virtual Cable)"));
    }
}
