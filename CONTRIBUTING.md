# Contributing

The most useful thing to add is a **kit**, which puts one more game on one screen. It is one text file in `kits/`.
[docs/making-a-kit.md](docs/making-a-kit.md) shows how to make one and what to send along.

For code, run `cargo test -p player` first. Changes to `engine/` go into `engine/CHANGES.md`, as it comes from other
projects.

Never add game files, saves, texture packs, keys or anything else made by a game's publisher.

## Making a release

For the project's owner, as updates only install over an APK signed with the same `android/signing.keystore`. Keep a copy of
that file somewhere safe and private. Without it no player can update, and the build stops:

1. Raise the version in `android/native/Cargo.toml`, and say what is new in `CHANGELOG.md`. The app compares it with the tag, so a rebuild needs a new version too.
2. Run `python3 android/build.py` and try the APK over the last one.
3. Publish a release with the tag `v` and the version, such as `v0.7.0`, and attach `dist/Hingeless.apk` under that name. The app shows
   the first 600 letters of the release's text.
