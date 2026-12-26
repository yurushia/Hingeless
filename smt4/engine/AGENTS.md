# Mido

Fix common behavior once here. Check both callers in Dagda and Masakado. Keep title-specific hooks, saves, controls and art direction in the games. When sharing hurts fidelity, responsiveness or stability, separate the smallest affected part and record a focused comparison.

Run `scripts/test.sh` here and test both frontends with the candidate at `engine/`. For replay checks use `scripts/regress-pair.py --help` with private copies of each game's own recordings, saves and baseline. Never upload player data. Use real SDL windows for startup, live input for controls and target hardware for pacing.

For performance comparisons use `scripts/replay-bench.py --help`. Freeze samples before comparing builds, keep each game’s recordings and save tree paired, and separate unpaced discovery, cold starts and warm playback.

Publish Mido first when authorized. Each game pins a tested commit independently. Prioritize both upgrades for shared crashes or save risks. Keep game releases separate.
