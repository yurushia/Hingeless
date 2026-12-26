//! The console's sound through AAudio, with the PC app's queue.

#[path = "../../../desktop/src/audio/queue.rs"]
#[allow(dead_code)]
mod queue;

use std::cell::RefCell;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use ndk::audio::{AudioCallbackResult, AudioDirection, AudioFormat, AudioPerformanceMode, AudioStream, AudioStreamBuilder, AudioUsage};
use queue::{enqueue, Queue, Stretch};

pub struct Audio {
    stream: AudioStream,
    queue: Arc<Mutex<Queue>>,
    stretch: RefCell<Stretch>,
    /// the output went away, headphones pulled out say.
    lost: Arc<AtomicBool>,
}

impl Audio {
    pub fn open() -> Result<Audio, String> {
        let queue = Arc::new(Mutex::new(Queue::new(1.0)));
        let lost = Arc::new(AtomicBool::new(false));
        let (reader, failed) = (queue.clone(), lost.clone());
        let stream = AudioStreamBuilder::new()
            .map_err(|error| error.to_string())?
            .usage(AudioUsage::Game)
            .direction(AudioDirection::Output)
            .channel_count(2)
            .format(AudioFormat::PCM_Float)
            .performance_mode(AudioPerformanceMode::LowLatency)
            .error_callback(Box::new(move |_, _| failed.store(true, Ordering::Relaxed)))
            .data_callback(Box::new(move |stream, data, count| {
                // SAFETY: AAudio gives count frames in the format asked for, two floats each
                let out = unsafe { std::slice::from_raw_parts_mut(data.cast::<[f32; 2]>(), count as usize) };
                match reader.lock() {
                    Ok(mut queue) => {
                        queue.step = zakuro_core::AUDIO_SAMPLE_RATE / f64::from(stream.sample_rate());
                        out.fill_with(|| queue.next());
                    }
                    Err(_) => out.fill([0.0; 2]),
                }
                AudioCallbackResult::Continue
            }))
            .open_stream()
            .map_err(|error| error.to_string())?;
        if stream.channel_count() != 2 || stream.format() != AudioFormat::PCM_Float || stream.sample_rate() <= 0 {
            return Err("the output takes another format".into());
        }
        stream.request_start().map_err(|error| error.to_string())?;
        log::info!("sound at {} Hz in bursts of {}", stream.sample_rate(), stream.frames_per_burst());
        Ok(Audio { stream, queue, stretch: RefCell::new(Stretch::new()), lost })
    }

    pub fn push(&self, samples: &[[i16; 2]], volume: f32) {
        let scale = volume / 32768.0;
        let samples: Vec<[f32; 2]> = samples.iter().map(|sample| sample.map(|v| f32::from(v) * scale)).collect();
        if let Ok(mut queue) = self.queue.lock() {
            enqueue(&mut queue, &mut self.stretch.borrow_mut(), &samples);
        }
    }

    pub fn clear(&self) {
        if let Ok(mut queue) = self.queue.lock() {
            queue.clear();
        }
        self.stretch.borrow_mut().clear();
    }

    pub fn lost(&self) -> bool {
        self.lost.load(Ordering::Relaxed)
    }
}

impl Drop for Audio {
    fn drop(&mut self) {
        let _ = self.stream.request_stop();
    }
}
