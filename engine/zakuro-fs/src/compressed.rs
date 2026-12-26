//! Z3DS files (.zcci, .zcxi, .zcia), the compressed ROMs Azahar makes: a header, metadata,
//! then the ROM in zstd's seekable format, frames that decompress on their own w/ a table of their sizes at the end
//! only the frames a read touches get decompressed, the ROM never exists whole in memory or on disk

use std::sync::Mutex;

use memmap2::Mmap;
use zstd::bulk::Decompressor;

use crate::reader::Reader;
use crate::FsError;

const HEADER_SIZE: usize = 0x20;
const VERSION: u8 = 1;
const TABLE_MAGIC: u32 = 0x184D_2A5E;
const FOOTER_MAGIC: u32 = 0x8F92_EAB1;
const FOOTER_SIZE: usize = 9;
/// Azahar makes frames of 256 KiB, or of 32 MiB for a CIA, one much bigger can't be read in pieces
const MAX_FRAME: u64 = 64 << 20;
/// how much decompressed data stays around for the next reads
const CACHE_SIZE: usize = 32 << 20;
/// that many frames stay however big they are, a title reads music and maps in turns
const CACHE_FRAMES: usize = 4;

/// where a frame ends in the file and in the ROM, it starts where the one before it ends
#[derive(Clone, Copy)]
struct Frame {
    file_end: u64,
    end: u64,
}

struct Cache {
    decompressor: Decompressor<'static>,
    /// frames by their index, the one used last at the end
    frames: Vec<(usize, Vec<u8>)>,
}

pub struct Compressed {
    map: Mmap,
    /// where the first frame starts in the file
    start: u64,
    frames: Vec<Frame>,
    cache: Mutex<Cache>,
}

impl Compressed {
    pub fn detect(data: &[u8]) -> bool {
        data.starts_with(b"Z3DS")
    }

    pub fn new(map: Mmap) -> Result<Compressed, FsError> {
        let header = Reader::new(&map);
        if header.u8(0x08)? != VERSION {
            return Err(FsError::BadCompressed("unknown version"));
        }
        let header_size = header.u16(0x0A)? as usize;
        if header_size < HEADER_SIZE {
            return Err(FsError::BadCompressed("bad header size"));
        }
        let start = header_size + header.u32(0x0C)? as usize;
        let size = header.u64(0x18)?;
        let frames = frames(header.at(start)?)?;
        if frames.last().map_or(0, |frame| frame.end) != size {
            return Err(FsError::BadCompressed("its size doesn't match its contents"));
        }
        let frames = frames.into_iter().map(|frame| Frame { file_end: start as u64 + frame.file_end, ..frame }).collect();
        let cache = Mutex::new(Cache { decompressor: Decompressor::new()?, frames: Vec::new() });
        Ok(Compressed { map, start: start as u64, frames, cache })
    }

    /// the ROM's size, decompressed
    pub fn len(&self) -> u64 {
        self.frames.last().map_or(0, |frame| frame.end)
    }

    pub fn read(&self, offset: u64, len: usize) -> Option<Vec<u8>> {
        if offset.checked_add(len as u64)? > self.len() {
            return None;
        }
        let mut out = Vec::with_capacity(len);
        let mut index = self.frames.partition_point(|frame| frame.end <= offset);
        let mut cache = self.cache.lock().unwrap();
        while out.len() < len {
            let from = (offset + out.len() as u64 - self.before(index).end) as usize;
            let frame = match self.frame(&mut cache, index) {
                Ok(frame) => &frame[from..],
                Err(error) => {
                    log::error!("the compressed ROM is damaged, frame {index}: {error}");
                    return None;
                }
            };
            out.extend_from_slice(&frame[..frame.len().min(len - out.len())]);
            index += 1;
        }
        Some(out)
    }

    /// where the frame before index ends, which is where that one starts
    fn before(&self, index: usize) -> Frame {
        index.checked_sub(1).map_or(Frame { file_end: self.start, end: 0 }, |before| self.frames[before])
    }

    fn frame<'a>(&self, cache: &'a mut Cache, index: usize) -> std::io::Result<&'a [u8]> {
        if let Some(at) = cache.frames.iter().position(|&(known, _)| known == index) {
            let frame = cache.frames.remove(at);
            cache.frames.push(frame);
        } else {
            let (before, frame) = (self.before(index), self.frames[index]);
            let size = (frame.end - before.end) as usize;
            let data = cache.decompressor.decompress(&self.map[before.file_end as usize..frame.file_end as usize], size)?;
            if data.len() != size {
                return Err(std::io::ErrorKind::UnexpectedEof.into());
            }
            let mut held = size + cache.frames.iter().map(|(_, data)| data.len()).sum::<usize>();
            while held > CACHE_SIZE && cache.frames.len() >= CACHE_FRAMES {
                held -= cache.frames.remove(0).1.len();
            }
            cache.frames.push((index, data));
        }
        Ok(&cache.frames.last().unwrap().1)
    }
}

/// the frames the table at the end of a seekable stream lists, placed from the stream's start
fn frames(stream: Reader) -> Result<Vec<Frame>, FsError> {
    const INCOMPLETE: FsError = FsError::BadCompressed("the file is incomplete");
    let footer = stream.at(stream.len().checked_sub(FOOTER_SIZE).ok_or(INCOMPLETE)?)?;
    if footer.u32(5)? != FOOTER_MAGIC {
        return Err(INCOMPLETE);
    }
    let count = footer.u32(0)? as usize;
    // a checksum may follow each pair of sizes
    let entry_size = if footer.u8(4)? & 0x80 != 0 { 12 } else { 8 };
    let table_size = count * entry_size + FOOTER_SIZE;
    let data_size = stream.len().checked_sub(8 + table_size).ok_or(INCOMPLETE)?;
    let table = stream.at(data_size)?;
    if table.u32(0)? != TABLE_MAGIC || table.u32(4)? as usize != table_size {
        return Err(FsError::BadCompressed("bad frame table"));
    }
    let mut frames = Vec::with_capacity(count);
    let mut last = Frame { file_end: 0, end: 0 };
    for i in 0..count {
        let size = table.u32(8 + i * entry_size + 4)? as u64;
        if size > MAX_FRAME {
            return Err(FsError::BadCompressed("its frames are too large, compress it again with Azahar's default settings"));
        }
        last = Frame { file_end: last.file_end + table.u32(8 + i * entry_size)? as u64, end: last.end + size };
        frames.push(last);
    }
    if last.file_end != data_size as u64 {
        return Err(FsError::BadCompressed("bad frame table"));
    }
    Ok(frames)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{cia, ncch, ncsd, write, z3ds};
    use crate::{Bytes, Dlc, RomImage, Title};

    const GAME: u64 = 0x0004_0000_00AB_CD00;

    fn noise(len: usize) -> Vec<u8> {
        let mut state = 1u32;
        (0..len).map(|i| {
            state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            if i % 3 == 0 { (state >> 24) as u8 } else { (i >> 8) as u8 }
        }).collect()
    }

    fn open(name: &str, bytes: &[u8]) -> Result<RomImage, FsError> {
        let path = write("compressed", name, bytes);
        let image = RomImage::open(&path);
        // Windows keeps a mapped file from being deleted
        let _ = std::fs::remove_file(path);
        image
    }

    #[test]
    fn a_read_gets_the_same_bytes_wherever_the_frames_split() {
        let data = noise(100_000);
        let image = open("reads.zcci", &z3ds(&data, 4096)).unwrap();
        assert_eq!(image.len(), data.len());
        for (at, len) in [(0, 0), (0, 100_000), (4095, 2), (4096, 4096), (99_999, 1), (100_000, 0), (12_345, 40_000), (3, 5)] {
            assert_eq!(image.read(at as u64, len).unwrap()[..], data[at..at + len], "{len} at {at}");
        }
        assert!(image.read(99_999, 2).is_none());
        assert!(image.read(u64::MAX, 2).is_none());
    }

    #[test]
    fn the_cache_stays_within_its_size() {
        let data = vec![7; 3 * CACHE_SIZE];
        let bytes = z3ds(&data, 8 << 20);
        let path = write("compressed", "cache.zcci", &bytes);
        let map = unsafe { Mmap::map(&std::fs::File::open(&path).unwrap()).unwrap() };
        let rom = Compressed::new(map).unwrap();
        assert_eq!(rom.read(0, data.len()).unwrap(), data);
        assert_eq!(rom.cache.lock().unwrap().frames.len(), CACHE_SIZE / (8 << 20));
        drop(rom);
        std::fs::remove_file(path).unwrap();
    }

    /// a CIA's frames fill the cache one at a time, reading two places in turns must not decompress them again
    #[test]
    fn a_few_big_frames_stay() {
        let data = vec![7; 6 * CACHE_SIZE];
        let path = write("compressed", "big.zcia", &z3ds(&data, CACHE_SIZE));
        let map = unsafe { Mmap::map(&std::fs::File::open(&path).unwrap()).unwrap() };
        let rom = Compressed::new(map).unwrap();
        let kept = || rom.cache.lock().unwrap().frames.iter().map(|&(index, _)| index).collect::<Vec<_>>();
        for index in [0, 3, 0, 3, 5, 1] {
            assert_eq!(rom.read((index * CACHE_SIZE) as u64, 16).unwrap(), [7; 16]);
        }
        assert_eq!(kept(), [0, 3, 5, 1]);
        rom.read((2 * CACHE_SIZE) as u64, 16).unwrap();
        assert_eq!(kept(), [3, 5, 1, 2]);
        drop(rom);
        std::fs::remove_file(path).unwrap();
    }

    /// reads what zstd's own writer, the one Azahar uses, makes
    #[test]
    fn frames_from_zstds_seekable_writer_read_back() {
        let data = noise(1_000_000);
        for checksums in [false, true] {
            let mut stream = zstd_safe::seekable::SeekableCStream::create();
            stream.init(3, checksums, 65_536).unwrap();
            let mut packed = vec![0u8; 2_000_000];
            let mut output = zstd_safe::OutBuffer::around(&mut packed[..]);
            let mut input = zstd_safe::InBuffer::around(&data[..]);
            while input.pos() < data.len() {
                stream.compress_stream(&mut output, &mut input).unwrap();
            }
            while stream.end_stream(&mut output).unwrap() != 0 {}
            let len = output.pos();
            let mut file = crate::testing::z3ds_header(len as u64, data.len() as u64);
            // metadata between the header and the frames, Azahar always writes some
            file[0x0C] = 0x10;
            file.extend([1; 0x10]);
            file.extend_from_slice(&packed[..len]);
            let image = open("official.zcci", &file).unwrap();
            assert_eq!(image.read(0, data.len()).unwrap()[..], data);
            assert_eq!(image.read(65_530, 70_000).unwrap()[..], data[65_530..135_530]);
        }
    }

    #[test]
    fn games_and_dlc_open_compressed() {
        let game = ncch(GAME, Some(&[1; 8]), &[("dir/a.bin", b"game")]);
        for (name, bytes) in [("game.zcci", ncsd(&game)), ("game.zcxi", game.clone()), ("game.zcia", cia(GAME, 1, &[(0, Some(&game))]))] {
            let path = write("compressed", name, &z3ds(&bytes, 512));
            let title = Title::load(&path).unwrap();
            assert_eq!((title.program_id(), title.code().unwrap()), (GAME, vec![1; 8]));
            let file = title.romfs.as_ref().unwrap().lookup("dir/a.bin").unwrap();
            assert_eq!(title.read_romfs(&file, 0, 100).unwrap()[..], *b"game");
            drop(title);
            std::fs::remove_file(path).unwrap();
        }
        let id = 0x0004_008C_00AB_CD00;
        let content = ncch(id, None, &[("b.bin", b"dlc")]);
        let path = write("compressed", "dlc.zcia", &z3ds(&cia(id, 1, &[(0, Some(&content))]), 512));
        assert!(Dlc::load(&path).unwrap().romfs(0).is_some());
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn damaged_files_are_refused() {
        let good = z3ds(&noise(20_000), 4096);
        assert!(open("good.zcci", &good).is_ok());
        for len in [4, 0x1F, 0x20, 0x28, good.len() / 2, good.len() - 1] {
            assert!(open("cut.zcci", &good[..len]).is_err(), "cut to {len}");
        }
        let footer = good.len() - FOOTER_SIZE;
        // the version, the header's size, the metadata's, the ROM's, then the frame count
        for at in [0x08, 0x0A, 0x0F, 0x18, footer, footer + 3] {
            let mut bad = good.clone();
            bad[at] ^= 0x10;
            assert!(open("bad.zcci", &bad).is_err(), "changed at {at:X}");
        }
        // a frame whose data is damaged gives nothing instead of wrong bytes, the others still read
        let mut bad = good.clone();
        bad[0x20..0x40].fill(0);
        let image = open("frame.zcci", &bad).unwrap();
        assert!(image.read(0, 16).is_none());
        assert!(image.read(5000, 16).is_some());
    }
}
