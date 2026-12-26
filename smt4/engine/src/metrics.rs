//! Optional per-tick counters for bounded SDL replays. Intervals are between
//! SDL present returns (including skips), not monitor scanout timestamps.
use crate::pacing::Playback;
use std::{
    fs::File,
    io::{self, BufWriter, Write},
    path::Path,
    time::{Instant, SystemTime},
};

/// Verify that a performance run actually decoded replacement textures.
/// Count once at shutdown, outside the timed loop.
pub fn texture_summary(pack: Option<&zakuro_gpu::pack::Pack>) {
    if let Some(pack) = pack {
        let (indexed, decoded) = pack.counts();
        println!("texture_keys={indexed} decoded={decoded}");
    }
}

#[derive(Copy, Clone, Debug)]
pub enum Scene {
    Field,
    World,
    Combat,
    Fusion,
    Menu,
    Movie,
    Dialogue,
    Boot,
    Other,
}

pub struct Trace {
    out: BufWriter<File>,
    epoch: u128,
    start: Instant,
    last: Option<Instant>,
    shown: u64,
}

impl Trace {
    pub fn open(data: &Path, replay: bool) -> io::Result<Option<Self>> {
        if !replay || std::env::var_os("MIDO_METRICS").as_deref() != Some("1".as_ref()) {
            return Ok(None);
        }
        let mut out = BufWriter::with_capacity(128 * 1024, File::create(data.join("mido.tsv"))?);
        writeln!(out, "frame\tscene\tbetween\tunix_us\tinterval_us\tguest_us\twork_us\tpresent_us\treserve_us\trefills\tskips\tdropped\tdump\textra_interval_us\textra_work_us\textra_present_us")?;
        Ok(Some(Self {
            out,
            epoch: SystemTime::now()
                .duration_since(SystemTime::UNIX_EPOCH)
                .unwrap_or_default()
                .as_micros(),
            start: Instant::now(),
            last: None,
            shown: 0,
        }))
    }

    pub fn record(&mut self, tick: Tick, p: &Playback, presented: u64) -> io::Result<()> {
        let Tick {
            frame,
            scene,
            between,
            dump,
            start,
            guest_end,
        } = tick;
        let now = Instant::now();
        let delta = presented
            .checked_sub(self.shown)
            .filter(|&n| n <= 2)
            .ok_or_else(|| io::Error::other("invalid SDL presentation count"))?;
        let mut extra = (0, 0, 0);
        let (stamp, interval, work, submit) = if delta != 0 {
            let stamp = p
                .last_present
                .ok_or_else(|| io::Error::other("missing SDL present"))?;
            let first = if delta == 2 {
                let first = p
                    .previous_present
                    .ok_or_else(|| io::Error::other("missing primary SDL present"))?;
                extra = (
                    stamp.duration_since(first).as_micros(),
                    p.extra_measured.0,
                    p.extra_measured.1,
                );
                first
            } else {
                stamp
            };
            self.shown = presented;
            let interval = self
                .last
                .replace(stamp)
                .map_or(0, |t| first.duration_since(t).as_micros());
            (stamp, interval, p.measured.0, p.measured.1)
        } else {
            // Sound and the guest still ran. The next displayed interval
            // includes the entire gap; a skip isn't a zero-length picture.
            (now, 0, now.duration_since(start).as_micros(), 0)
        };
        let time = self.epoch + stamp.duration_since(self.start).as_micros();
        let guest = guest_end.duration_since(start).as_micros();
        let reserve = p.reserve.map_or(-1, |d| d.as_micros() as i64);
        writeln!(self.out, "{frame}\t{scene:?}\t{}\t{time}\t{interval}\t{guest}\t{work}\t{submit}\t{reserve}\t{}\t{}\t{}\t{}\t{}\t{}\t{}", between as u8, p.starved, p.skipped, p.discarded, dump as u8, extra.0, extra.1, extra.2)
    }

    pub fn finish(mut self) -> io::Result<()> {
        self.out.flush()
    }
}

pub struct Tick {
    pub frame: u64,
    pub scene: Scene,
    pub between: bool,
    pub dump: bool,
    pub start: Instant,
    pub guest_end: Instant,
}

#[test]
fn skipped_ticks_are_included_in_the_next_interval() {
    use std::time::Duration;
    let file = tempfile::tempdir().unwrap();
    let start = Instant::now();
    let path = file.path().join("mido.tsv");
    let mut trace = Trace {
        out: BufWriter::new(File::create(&path).unwrap()),
        epoch: 0,
        start,
        last: None,
        shown: 0,
    };
    let mut playback = Playback::default();
    for (frame, shown) in [(1, 1), (2, 1), (3, 2), (4, 4), (6, 5)] {
        let t = start + Duration::from_millis(frame * 17);
        if frame != 2 {
            playback.started = Some(t - Duration::from_millis(5));
            playback.record_present(t, t, t);
            playback.started = None;
            if frame == 4 {
                let done = t + Duration::from_millis(16);
                playback.record_present(
                    t + Duration::from_millis(4),
                    done - Duration::from_millis(2),
                    done,
                );
            }
        }
        trace
            .record(
                Tick {
                    frame,
                    scene: Scene::Field,
                    between: false,
                    dump: false,
                    start,
                    guest_end: start,
                },
                &playback,
                shown,
            )
            .unwrap();
    }
    trace.finish().unwrap();
    let rows = std::fs::read_to_string(path).unwrap();
    let gaps: Vec<_> = rows
        .lines()
        .map(|line| line.split('\t').nth(4).unwrap())
        .collect();
    assert_eq!(gaps, ["0", "0", "34000", "17000", "18000"]);
    let row: Vec<_> = rows.lines().nth(3).unwrap().split('\t').collect();
    assert_eq!(row[6], "5000");
    assert_eq!(&row[13..], ["16000", "4000", "2000"]);
}
