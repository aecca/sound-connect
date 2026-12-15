# Sound Lab

Sound Lab is a Mac-side audio processor added to this fork of [Sound Connect](https://github.com/aecca/sound-connect). The headset's own equalizer stops at five bands; Sound Lab processes everything your Mac plays before it reaches the headphones.

Open it from the menu bar: **Sound Lab…**

## Sound
- **10-band EQ** (31 Hz–16 kHz, ±15 dB, adjustable width) with preamp
- **Bass** level down to fully off, adjustable corner, and a steep **sub-bass guard** (48 dB/octave) that also calms noise-cancelling flutter from deep bass
- **Pitch** shift (−12 to +12 semitones, tempo unchanged), **stereo width**, **balance**
- **Loudness maximizer**: drive, limiter, ceiling
- **Volume leveler** that evens out loud and quiet songs and videos
- **Crossfeed** for a more speaker-like, less tiring headphone image
- **Hearing Match**: a short tone test per ear that builds a gentle left/right compensation curve

## Finding and keeping a sound
- **Discover My Sound**: A/B comparisons (level-matched) across bass, warmth, vocals, treble, rumble, loudness and width
- **Profiles** per listener, saved as you tweak; switch from the window or the menu bar
- **Automatic switching** by output device (or off on a device) and by front app
- **Copy Sound to Headset EQ**: saves a 5-band approximation into the headphones themselves

## Behaves itself
- **Steps aside during calls**: any app using a microphone gets the untouched audio path
- **Rests when nothing plays** to save battery
- Shortcuts: ⌃⌥⌘S on/off, ⌃⌥⌘P next profile, hold ⌃⌥⌘B to compare with the original

## How it works
A Core Audio process tap (macOS 14.2+) captures every app's output except Sound Connect's and mutes the original. A private aggregate device pairs the tap with the current output; a real-time IO callback runs the chain (biquad filters, a two-head delay-line pitch shifter, crossfeed, an RMS leveler and a stereo-linked peak limiter) and writes to the headphones. macOS asks once for permission to record system audio.

This fork also turns on the WH-1000XM5's "Priority on sound quality / stable connection" setting, which Sony's help guide lists for that model.

Build with `bash build-soundlab.sh` (installs Rust if needed, builds, installs to /Applications).
