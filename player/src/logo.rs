//! A game's title logo, from the banner the HOME Menu shows for it.
//!
//! The banner ("CBMD") holds a CGFX file for every region and one with what they share, each LZ11
//! compressed. Among their textures the logo is the wide one, on a transparent or a black ground.

use zakuro_gpu::texture::TextureFormat;
use zakuro_gpu::texture::decode_etc1_texture;

/// More than any banner unpacks to.
const LIMIT: usize = 8 * 1024 * 1024;
/// The banner's files in the order to look: English for America and for Europe, what the regions
/// share, and Japanese.
const FILES: [usize; 4] = [10, 1, 0, 9];
const TEXTURE: u32 = 0x2000_0011;

/// The logo alone, without the empty space around it. Straight RGBA, top row first.
pub struct Logo {
    pub width: usize,
    pub height: usize,
    pub rgba: Vec<[u8; 4]>,
}

pub fn logo(banner: &[u8]) -> Option<Logo> {
    if banner.get(..4)? != b"CBMD" {
        return None;
    }
    FILES.iter().find_map(|file| {
        let at = word(banner, 8 + file * 4).filter(|at| *at != 0)?;
        wide(&unpack(banner.get(at as usize..)?)?)
    })
}

fn word(data: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_le_bytes(data.get(at..at.checked_add(4)?)?.try_into().ok()?))
}

/// LZ11, which the first byte says.
fn unpack(data: &[u8]) -> Option<Vec<u8>> {
    let header = word(data, 0)?;
    let size = (header >> 8) as usize;
    if header & 0xFF != 0x11 || size > LIMIT {
        return None;
    }
    let mut out = Vec::with_capacity(size);
    let mut rest = data[4..].iter().map(|byte| usize::from(*byte));
    while out.len() < size {
        let flags = rest.next()?;
        for bit in (0..8).rev() {
            if out.len() >= size {
                break;
            }
            if flags >> bit & 1 == 0 {
                out.push(rest.next()? as u8);
                continue;
            }
            let first = rest.next()?;
            let (length, next) = match first >> 4 {
                0 => {
                    let second = rest.next()?;
                    (((first & 15) << 4 | second >> 4) + 0x11, second)
                }
                1 => {
                    let (second, third) = (rest.next()?, rest.next()?);
                    (((first & 15) << 12 | second << 4 | third >> 4) + 0x111, third)
                }
                length => (length + 1, first),
            };
            let from = out.len().checked_sub(((next & 15) << 8 | rest.next()?) + 1)?;
            for i in 0..length {
                out.push(out[from + i]);
            }
        }
    }
    Some(out)
}

/// The last wide texture of a CGFX file. Awakening has its logo's glow before the logo.
fn wide(cgfx: &[u8]) -> Option<Logo> {
    let places: Vec<usize> = cgfx.windows(4).enumerate().filter(|(_, name)| name == b"TXOB").map(|(at, _)| at).collect();
    places.into_iter().rev().find_map(|at| {
        let start = at.checked_sub(4)?;
        let field = |index: usize| word(cgfx, start + index * 4);
        let (height, width) = (field(6)?, field(7)?);
        let format = match field(13)? {
            12 => TextureFormat::Etc1,
            13 => TextureFormat::Etc1A4,
            _ => return None,
        };
        if field(0)? != TEXTURE || width < 256 || width > 1024 || height < 32 || width < height * 3 {
            return None;
        }
        let data = cgfx.get(start + 18 * 4 + field(18)? as usize..)?;
        let mut rgba = decode_etc1_texture(data.get(..field(17)? as usize)?, format, width, height)?;
        if format == TextureFormat::Etc1 {
            // On black, how bright it is says how much of it covers what is behind.
            for texel in &mut rgba {
                let light = *texel[..3].iter().max()?;
                *texel = match light {
                    0 => [0; 4],
                    _ => [scale(texel[0], light), scale(texel[1], light), scale(texel[2], light), light],
                };
            }
        }
        trim(&rgba, width as usize, height as usize)
    })
}

fn scale(value: u8, light: u8) -> u8 {
    (u32::from(value) * 255 / u32::from(light)) as u8
}

fn trim(rgba: &[[u8; 4]], width: usize, height: usize) -> Option<Logo> {
    let shows = |x: usize, y: usize| rgba[y * width + x][3] > 24;
    let left = (0..width).find(|x| (0..height).any(|y| shows(*x, y)))?;
    let right = (0..width).rfind(|x| (0..height).any(|y| shows(*x, y)))? + 1;
    let top = (0..height).find(|y| (0..width).any(|x| shows(x, *y)))?;
    let bottom = (0..height).rfind(|y| (0..width).any(|x| shows(x, *y)))? + 1;
    let rgba = (top..bottom).flat_map(|y| rgba[y * width + left..y * width + right].iter().copied()).collect();
    Some(Logo { width: right - left, height: bottom - top, rgba })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unpacks_runs_and_refuses_damage() {
        // four bytes as they are, then eight more from four back
        let packed = [0x11, 12, 0, 0, 0b0000_1000, 1, 2, 3, 4, 0x70, 3];
        assert_eq!(unpack(&packed).unwrap(), [1, 2, 3, 4, 1, 2, 3, 4, 1, 2, 3, 4]);
        for end in 0..packed.len() {
            assert!(unpack(&packed[..end]).is_none());
        }
        // a run from before the start
        assert!(unpack(&[0x11, 12, 0, 0, 0x80, 0x70, 3]).is_none());
    }

    #[test]
    fn keeps_what_shows() {
        let mut rgba = vec![[0; 4]; 8 * 4];
        rgba[8 + 2] = [9, 9, 9, 255];
        rgba[2 * 8 + 5] = [7, 7, 7, 200];
        let logo = trim(&rgba, 8, 4).unwrap();
        assert_eq!((logo.width, logo.height), (4, 2));
        assert_eq!((logo.rgba[0], logo.rgba[7]), ([9, 9, 9, 255], [7, 7, 7, 200]));
        assert!(trim(&vec![[0; 4]; 32], 8, 4).is_none());
    }

    #[test]
    fn a_damaged_banner_has_no_logo() {
        assert!(logo(b"").is_none());
        assert!(logo(b"CBMD").is_none());
        assert!(logo(&[b"CBMD".as_slice(), &[0xFF; 200]].concat()).is_none());
    }
}
