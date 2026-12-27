//! Plays a recording with no window and writes the one-screen picture of some frames, and the
//! moments the game went through.
//! shots GAME DATA_DIR RECORDING OUT_DIR FRAMES [--state FILE] [--save-state FILE] [--at f,f] [--every n] [--size WxH] [--resolution n] [--audio] [--both] [--glow] [--smooth] [--times] [--kit FILE]

use std::path::PathBuf;

use player::{Options, Player};

fn main() {
    env_logger::init();
    let mut args: Vec<String> = std::env::args().skip(1).collect();
    let mut option = |name: &str| args.iter().position(|arg| arg == name).map(|at| args.drain(at..at + 2).nth(1).unwrap());
    let (state, save, at, every, size) = (option("--state"), option("--save-state"), option("--at"), option("--every"), option("--size"));
    let kit = option("--kit");
    let resolution = option("--resolution").map_or(5, |n| n.parse().unwrap());
    let audio = args.iter().position(|arg| arg == "--audio").map(|at| args.remove(at)).is_some();
    let both = args.iter().position(|arg| arg == "--both").map(|at| args.remove(at)).is_some();
    let glow = args.iter().position(|arg| arg == "--glow").map(|at| args.remove(at)).is_some();
    let times = args.iter().position(|arg| arg == "--times").map(|at| args.remove(at)).is_some();
    let smooth = args.iter().position(|arg| arg == "--smooth").map(|at| args.remove(at)).is_some();
    let [game, data, recording, out, frames] = &args[..] else { panic!("see the top of the file") };
    let (width, height) = size.as_deref().unwrap_or("1920x1080").split_once('x').map(|(w, h)| (w.parse().unwrap(), h.parse().unwrap())).unwrap();
    let at: Vec<u64> = at.iter().flat_map(|at| at.split(',')).map(|f| f.parse().unwrap()).collect();
    let every: u64 = every.map_or(0, |n| n.parse().unwrap());

    let mut replay = zakuro_core::replay::Replay::open(recording.as_ref()).expect("the recording opens");
    let options = Options { kit: kit.map(Into::into), keep_bottom: both, resolution, glow, smooth, clock: Some(replay.clock()), ..Options::new(game.into(), data.into()) };
    let mut player = Player::open(options).unwrap();
    if let Some(state) = state {
        player.load_state(&std::fs::read(state).unwrap()).unwrap();
    }
    let out = PathBuf::from(out);
    std::fs::create_dir_all(&out).unwrap();
    let mut moment = None;
    let mut sound = Vec::new();
    // the time a frame takes, from the 60th on, and what the GPU's work has in it
    let mut parts = [0u64; zakuro_gpu::FRAME_PARTS.len()];
    let mut took = std::time::Duration::ZERO;
    let mut timed = 0;
    for frame in 1..=frames.parse::<u64>().unwrap() {
        if frame == 60 {
            zakuro_gpu::take_wait_stats();
            zakuro_gpu::take_caller_stats();
        }
        let began = std::time::Instant::now();
        player.frame(replay.input(frame - 1));
        let counted = zakuro_gpu::FRAME_NS.each_ref().map(|part| part.swap(0, std::sync::atomic::Ordering::Relaxed));
        if times {
            let (fences, waited, reads, _) = zakuro_gpu::take_wait_stats();
            let parts: Vec<String> = counted.iter().map(|ns| format!("{:.2}", *ns as f64 / 1e6)).collect();
            println!("time {frame} {:.2} waits {fences} {:.2} reads {reads} parts {}", began.elapsed().as_secs_f64() * 1e3, waited.as_secs_f64() * 1e3, parts.join(" "));
        }
        if frame >= 60 {
            took += began.elapsed();
            timed += 1;
            parts.iter_mut().zip(counted).for_each(|(sum, part)| *sum += part);
        }
        let now = player.moment().map(str::to_owned);
        if now != moment {
            println!("{frame:5} {}", now.as_deref().unwrap_or("-"));
            moment = now;
        }
        if audio {
            sound.extend(player.system.take_audio().into_iter().flatten().flat_map(i16::to_le_bytes));
        }
        if at.contains(&frame) || (every > 0 && frame % every == 0) {
            player.picture(width, height).save(out.join(format!("{frame:06}.png"))).unwrap();
            if both {
                player.screens()[1].save(out.join(format!("{frame:06}-bottom.png"))).unwrap();
            }
        }
    }
    if timed > 0 {
        let each = |ns: f64| ns / timed as f64 / 1e6;
        let (fences, waited, reads, reading) = zakuro_gpu::take_wait_stats();
        let named: Vec<String> = zakuro_gpu::FRAME_PARTS.iter().zip(parts).map(|(name, ns)| format!("{name} {:.2}", each(ns as f64))).collect();
        println!("a frame took {:.2} ms, of it {}", each(took.as_nanos() as f64), named.join(", "));
        println!("waits a frame: {:.2} fences for {:.2} ms, {:.2} readbacks for {:.2} ms", fences as f64 / timed as f64, each(waited.as_nanos() as f64), reads as f64 / timed as f64, each(reading.as_nanos() as f64));
        for (name, (count, time)) in ["sync", "fill", "rows", "read", "flush", "picture", "room"].iter().zip(zakuro_gpu::take_caller_stats()).filter(|(_, (count, _))| *count > 0) {
            println!("  written back for {name}: {:.2} a frame, {:.2} ms", count as f64 / timed as f64, each(time.as_nanos() as f64));
        }
    }
    if audio {
        std::fs::write(out.join("sound.pcm"), sound).unwrap();
    }
    if let Some(save) = save {
        std::fs::write(save, player.system.save_state().unwrap()).unwrap();
    }
}
