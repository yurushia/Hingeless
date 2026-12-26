use super::*;
use std::io::Write;
use zip::{write::SimpleFileOptions, ZipWriter};

const DEMON: &str = "Demons/tex1_8x8_BB_0.png";
const FONT: &str = "UI & Misc/Font/tex1_8x8_CC_0.png";

fn png() -> Vec<u8> {
    let mut image = vec![];
    png::Encoder::new(&mut image, 1, 1)
        .write_header()
        .unwrap()
        .write_image_data(&[123])
        .unwrap();
    image
}

fn zip(path: &Path, files: &[(&str, &[u8])]) -> Result<()> {
    let mut archive = ZipWriter::new(fs::File::create(path)?);
    for &(name, bytes) in files {
        archive.start_file(name, SimpleFileOptions::default())?;
        archive.write_all(bytes)?;
    }
    archive.finish()?;
    Ok(())
}

#[test]
fn numbered_archive_selection_mapping_and_reload() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let data = tmp.path().join("data");
    let one = tmp.path().join("Art-20261213T072713Z-1-001.zip");
    let two = tmp.path().join("Art-20261213T072713Z-1-002.zip");
    let image = png();
    zip(&two, &[(&format!("SMTIVAHD/{FONT}"), &image)])?;
    assert!(stage(&data, &two, |_| true).is_err());
    zip(
        &one,
        &[
            (&format!("SMTIVAHD/{DEMON}"), &image),
            ("SMTIVAHD/3D Models Textures/tex1_8x8_DD_0.png", &image),
            ("SMTIVAHD/Backgrounds/tex1_8x8_EE_0.png", &image),
            ("SMTIVAHD/UI & Misc/icon.png", &image),
            ("SMTIVAHD/pack.json", br#"{"textures":{"AA":"icon.png"}}"#),
            ("SMTIVAHD/unrelated.png", &image),
            ("SMTIVAHD/mod.toml", b"ignored"),
        ],
    )?;
    install_pack(&data, &two)?;
    let first = Library::read(&data)?;
    let p = &first.packs[0];
    assert_eq!(p.name, "SMTIVAHD");
    assert_eq!(p.counts.len(), 5);
    assert_eq!(p.counts[&Category::Fonts], 1);
    assert_eq!(p.counts[&Category::Models], 1);
    assert_eq!(p.disabled, BTreeSet::from([Category::Backgrounds]));
    assert!(p.prewarm);
    assert_eq!(p.selected(), 4);
    assert_eq!(p.open_with(&data, None).unwrap().counts(), (4, 0));
    assert!(!root(&data)
        .join(&p.directory)
        .join("SMTIVAHD/mod.toml")
        .exists());
    let mut next = first.clone();
    next.packs[0]
        .disabled
        .extend([Category::Models, Category::Fonts]);
    next.packs[0].prewarm = false;
    next.commit(&data, &first, None)?;
    install_pack(&data, &one)?;
    let loaded = Library::read(&data)?;
    assert!(loaded == next);
    assert_eq!(
        loaded.packs[0].open_with(&data, None).unwrap().counts().0,
        2
    );
    let mut restored = loaded.packs[0].clone();
    restored.recommended();
    assert_eq!(&restored, p);
    assert!(first.commit(&data, &first, None).is_err());
    Ok(())
}

#[test]
fn folder_update_switch_and_remove_only_installed_copies() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let data = tmp.path().join("data");
    let source = tmp.path().join("Local");
    let other = tmp.path().join("Other");
    let loose = zakuro_core::mods::textures(&data, TITLE);
    for dir in [&source, &other, &loose] {
        fs::create_dir_all(dir.join("Demons"))?;
        fs::write(dir.join(DEMON), png())?;
    }
    install_pack(&data, &source)?;
    let first = Library::read(&data)?;
    let old = root(&data).join(&first.packs[0].directory);
    let mut prefs = first.clone();
    prefs.packs[0].disabled.insert(Category::Demons);
    prefs.commit(&data, &first, None)?;
    fs::write(source.join("tex1_8x8_22_0.png"), png())?;
    install_pack(&data, &source)?;
    assert!(!old.exists());
    install_pack(&data, &other)?;
    let current = Library::read(&data)?;
    let p = &current.packs[0];
    assert_eq!(p.selected(), 1);
    assert_eq!(p.counts[&Category::Other], 1);
    assert!(!p.enabled && current.packs[1].enabled);
    assert!(stage(&data, &root(&data).join(&p.directory), |_| true).is_err());
    Library::default().commit(&data, &current, None)?;
    for dir in [&source, &other, &loose] {
        assert_eq!(fs::read(dir.join(DEMON))?, png());
    }
    assert_eq!(fs::read_dir(root(&data))?.count(), 1);
    Ok(())
}

#[test]
fn rejected_updates_leave_the_library_and_saves_alone() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let data = tmp.path().join("data");
    let path = tmp.path().join("pack.zip");
    let stale = data.join(".restore-old");
    fs::create_dir_all(&stale)?;
    let image = png();
    zip(&path, &[(DEMON, &image)])?;
    assert!(stage(&data, &path, |_| false).is_err());
    assert!(!root(&data).exists());
    install_pack(&data, &path)?;
    let current = Library::read(&data)?;
    assert!(stage(&data, &path, |_| false).is_err());
    let wrong = tmp.path().join("0004000000000001");
    fs::create_dir_all(&wrong)?;
    fs::write(wrong.join("tex1_8x8_CC_0.png"), &image)?;
    assert!(stage(&data, &wrong, |_| true).is_err());
    for bad in [
        vec![(DEMON, &image[..image.len() - 6])],
        vec![(DEMON, &image), ("pack.json", b"{")],
        vec![(DEMON, &image), ("demons/TEX1_8x8_BB_0.png", &image)],
        vec![("0004000000000001/tex1_8x8_2_0.png", &image)],
        vec![("../tex1_8x8_CC_0.png", &image)],
        vec![("random.png", &image)],
    ] {
        zip(&path, &bad)?;
        assert!(install_pack(&data, &path).is_err());
        assert!(Library::read(&data)? == current);
        assert_eq!(fs::read_dir(root(&data))?.count(), 2);
    }
    assert!(stale.is_dir() && !data.join("user").exists());
    assert_eq!(
        current.packs[0].open_with(&data, None).unwrap().counts().0,
        1
    );
    Ok(())
}

#[test]
fn categories_filter_before_hash_collisions() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let data = tmp.path().join("data");
    let path = tmp.path().join("pack.zip");
    let image = png();
    zip(
        &path,
        &[(DEMON, &image), ("Backgrounds/tex1_8x8_BB_0.png", &image)],
    )?;
    install_pack(&data, &path)?;
    let mut lib = Library::read(&data)?;
    let p = &mut lib.packs[0];
    assert_eq!(p.selected(), 2);
    assert_eq!(p.open_with(&data, None).unwrap().counts().0, 1);
    p.disabled.insert(Category::Backgrounds);
    assert_eq!(p.open_with(&data, None).unwrap().counts().0, 1);
    p.disabled.insert(Category::Demons);
    assert!(p.open_with(&data, None).is_none());
    Ok(())
}

#[test]
fn archives_with_a_shared_title_folder_keep_their_own_names() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let data = tmp.path().join("profile");
    for name in ["One", "Two"] {
        let archive = tmp.path().join(format!("{name}.zip"));
        zip(&archive, &[(&format!("{TITLE:016X}/{DEMON}"), &png())])?;
        install_pack(&data, &archive)?;
    }
    let packs = Library::read(&data)?.packs;
    assert_eq!(
        packs.iter().map(|p| p.name.as_str()).collect::<Vec<_>>(),
        ["One", "Two"]
    );
    let wrong = tmp.path().join("0004000000000001/textures");
    fs::create_dir_all(&wrong)?;
    fs::write(wrong.join("tex1_8x8_CC_0.png"), png())?;
    assert!(install_pack(&data, &wrong).is_err());
    Ok(())
}

#[test]
fn iv_hd_categories_ignore_the_optional_haze_override() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let zip_path = temp.path().join("art.zip");
    let image = png();
    zip(
        &zip_path,
        &[
            ("SMTIV HD 3.1/Compendium Demons/tex1_8x8_A0_0.png", &image),
            ("SMTIV HD 3.1/Conversation Demons/tex1_8x8_A1_0.png", &image),
            ("SMTIV HD 3.1/Armor/tex1_8x8_A2_0.png", &image),
            ("SMTIV HD 3.1/Environments/tex1_8x8_A3_0.png", &image),
            ("SMTIV HD 3.1/Stage Cards/tex1_8x8_A4_0.png", &image),
            ("SMTIV HD 3.1/Misc/Fonts/tex1_8x8_A5_0.png", &image),
            (
                "SMTIV HD 3.1/Digital Haze Filter Removal/tex1_8x8_A6_0.png",
                &image,
            ),
        ],
    )?;
    let data = temp.path().join("profile");
    install_pack(&data, &zip_path)?;
    let mut lib = Library::read(&data)?;
    let pack = &mut lib.packs[0];
    assert_eq!(pack.selected(), 6);
    assert_eq!(pack.counts[&Category::Demons], 2);
    assert_eq!(pack.counts[&Category::Models], 2);
    assert_eq!(pack.counts[&Category::Backgrounds], 1);
    assert_eq!(pack.counts[&Category::Fonts], 1);
    pack.disabled.insert(Category::Models);
    assert_eq!(pack.open_with(&data, None).unwrap().counts().0, 4);
    let rules = Rules {
        exclude: vec!["Stage Cards".into()],
        ..Default::default()
    };
    assert_eq!(pack.open_with(&data, Some(&rules)).unwrap().counts().0, 3);
    Ok(())
}

#[cfg(unix)]
#[test]
fn numbered_downloads_can_span_drives_without_publishing_a_partial_update() -> Result<()> {
    use std::os::unix::fs::symlink;
    let tmp = tempfile::tempdir()?;
    let data = tmp.path().join("profile");
    let downloads = tmp.path().join("Downloads");
    let storage = tmp.path().join("SD Card");
    fs::create_dir(&downloads)?;
    fs::create_dir(&storage)?;
    let one = downloads.join("Art-20261213T072713Z-1-001.zip");
    let two = downloads.join("Art-20261213T072713Z-1-002.zip");
    let other = storage.join(two.file_name().unwrap());
    zip(&one, &[(DEMON, &png())])?;
    zip(&other, &[(FONT, &png())])?;
    symlink(&other, &two)?;
    let alias = storage.join(one.file_name().unwrap());
    let shortcut = tmp.path().join(one.file_name().unwrap());
    symlink(&one, &alias)?;
    symlink(&one, &shortcut)?;
    for selected in [&one, &two, &alias, &other, &shortcut] {
        install_pack(&data, selected)?;
        let lib = Library::read(&data)?;
        assert_eq!(lib.packs.len(), 1);
        assert_eq!(lib.packs[0].selected(), 2);
        assert_eq!(lib.packs[0].name, "Art");
    }

    let before = Library::read(&data)?;
    fs::remove_file(&other)?;
    assert!(install_pack(&data, &one).is_err());
    fs::remove_file(&two)?;
    symlink(&one, &two)?;
    assert!(install_pack(&data, &one).is_err());
    fs::remove_file(&two)?;
    let internal = root(&data).join("private.zip");
    zip(&internal, &[(FONT, &png())])?;
    symlink(&internal, &two)?;
    assert!(install_pack(&data, &one).is_err());
    assert!(Library::read(&data)? == before);
    Ok(())
}

#[test]
fn extracted_drive_parts_stay_in_the_selected_series() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let data = tmp.path().join("profile");
    let part = |group, n| {
        tmp.path()
            .join(format!("Test.Art-20261213T072713Z-{group}-{n:03}"))
    };
    for (dir, name) in [(part(2, 1), DEMON), (part(2, 2), FONT), (part(1, 1), FONT)] {
        let dest = dir.join("Test.Art").join(name);
        fs::create_dir_all(dest.parent().unwrap())?;
        fs::write(dest, png())?;
    }
    zip(
        &part(2, 1).with_file_name("Test.Art-20261213T072713Z-2-001.zip"),
        &[("bad.png", b"invalid")],
    )?;
    for selected in [part(2, 1), part(2, 2).join("Test.Art")] {
        install_pack(&data, &selected)?;
        let packs = Library::read(&data)?.packs;
        assert_eq!(packs.len(), 1);
        assert_eq!(packs[0].name, "Test.Art");
        assert_eq!(packs[0].selected(), 2);
        assert_eq!(packs[0].counts[&Category::Fonts], 1);
    }
    let before = Library::read(&data)?;
    fs::rename(part(2, 2), part(2, 3))?;
    assert!(install_pack(&data, &part(2, 1)).is_err());
    assert!(Library::read(&data)? == before);
    Ok(())
}

#[test]
fn distinguish_both_incomplete_hd_exports_from_custom_fonts() -> Result<()> {
    use Category::*;
    let tmp = tempfile::tempdir()?;
    let source = tmp.path().join("SMTIVAHD.zip");
    zip(&source, &[(FONT, &png())])?;
    let mut pack = stage(&tmp.path().join("data"), &source, |_| true)?.entry;
    pack.counts.insert(Fonts, 7);
    assert!(!pack.incomplete_hd());
    for (counts, incomplete) in [
        ([302, 201, 131, 4, 7, 112], true),
        ([297, 208, 126, 4, 7, 115], true),
        ([599, 409, 257, 8, 14, 227], false),
    ] {
        pack.counts = [Demons, Portraits, Backgrounds, Models, Fonts, Interface]
            .into_iter()
            .zip(counts)
            .collect();
        assert_eq!(pack.incomplete_hd(), incomplete);
    }
    Ok(())
}

#[test]
fn an_overlay_does_not_count_as_mounted_base_art() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let data = tmp.path().join("profile");
    let archive = tmp.path().join("art.zip");
    let image = png();
    zip(&archive, &[(DEMON, &image), (FONT, &image)])?;
    install_pack(&data, &archive)?;
    let lib = Library::read(&data)?;
    let entry = &lib.packs[0];
    let overlay = tmp.path().join("icons");
    fs::create_dir_all(&overlay)?;
    fs::write(overlay.join("tex1_8x8_BB_0.png"), &image)?;
    fs::write(overlay.join("tex1_8x8_DD_0.png"), &image)?;
    let mut live = Live::default();
    let mut base = entry.open_with(&data, None).unwrap();
    base.overlay(Pack::open(&overlay).unwrap());
    let mixed = Arc::new(base);
    live.bind(&data, Some(entry), &mixed);
    assert_eq!(mixed.counts(), (3, 0));
    assert_eq!(live.counts(entry), Some((1, 0)));
    let buttons = Arc::new(Pack::open(&overlay).unwrap());
    live.bind(&data, Some(entry), &buttons);
    assert!(live.mounted().is_none());
    assert_eq!(live.counts(entry), None);
    Ok(())
}
