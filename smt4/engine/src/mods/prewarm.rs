//! Remember the first uses in this profile. The current pack resolves keys
//! again on every boot, including any category changes.
use std::{fs, path::Path};
use zakuro_gpu::pack::Pack;

pub fn anticipate(data: &Path, pack: &mut Pack, scale: u32, seeds: impl IntoIterator<Item = u64>) {
    let dir = data.join("cache");
    let path = dir.join("texture-order.bin");
    let order = fs::symlink_metadata(&path)
        .ok()
        .filter(|m| m.is_file() && m.len() <= 4096 && m.len() % 8 == 0)
        .and_then(|_| fs::read(&path).ok())
        .unwrap_or_default();
    let mut seen = std::collections::HashSet::new();
    let ids: Vec<_> = order
        .as_chunks::<8>()
        .0
        .iter()
        .map(|b| u64::from_le_bytes(*b))
        .chain(seeds)
        .filter(|id| seen.insert(*id))
        .take(512)
        .collect();
    let kept = if scale <= 4 { 4096 } else { 8192 };
    pack.anticipate(&ids, kept, move |next| {
        use std::io::Write;
        let bytes: Vec<_> = next.iter().flat_map(|k| k.to_le_bytes()).collect();
        if bytes == order || fs::create_dir_all(&dir).is_err() {
            return;
        }
        if let Ok(mut file) = tempfile::NamedTempFile::new_in(&dir) {
            if file.write_all(&bytes).is_ok() {
                let _ = file.persist(&path);
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use zakuro_gpu::{pack, texture::TextureFormat};

    #[test]
    fn records_only_uses_in_this_mount_and_ignores_bad_history() {
        let root = tempfile::tempdir().unwrap();
        let dir = root.path();
        let file = dir.join("cache/texture-order.bin");
        fs::create_dir(dir.join("cache")).unwrap();
        fs::write(&file, [1; 15]).unwrap();
        let bytes = [0u8; 256];
        let id = pack::texture_id(&bytes);
        for key in [id, 12] {
            fs::write(dir.join(format!("tex1_8x8_{key:016X}_0.png")), []).unwrap();
        }
        let rules = pack::Rules {
            prewarm: true,
            ..Default::default()
        };
        let mut pack = Pack::open_with(dir, &rules).unwrap();
        anticipate(dir, &mut pack, 2, [1, 2, 12]);
        for _ in 0..2 {
            assert!(pack
                .find(&bytes, TextureFormat::Rgba8, 8, 8, &mut vec![])
                .is_some());
        }
        drop(pack);
        assert_eq!(fs::read(file).unwrap(), id.to_le_bytes());
    }
}
