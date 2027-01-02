# Editor guide

[resfx](../README.md) · [简体中文](EDITOR.zh-CN.md) · [Open the editor](https://l-chris.github.io/resfx/)

## Start with a sound

The editor starts with **Laser**. Pick one of seven examples, browse 125 **Archmage** sounds, or drop in a WAV, MP3 or OGG file. You can search by English or Chinese name or by filename. On a phone, swipe across the sound list.

Fitting starts automatically. Try **1 KB** and **500 iterations** first. Switch to **256 B** to save space or **4 KB** for more detail. Changing the budget starts a new fit. To change the search time, select 200, 500 or 1000 iterations and choose **Start fitting**. **Esc** stops the search and keeps the best patch received so far.

Export any edits you want to keep before changing the sound or fitting again.

## Listen and edit

| Key | Action |
| --- | --- |
| A / B | Play or pause the original / synthesized sound |
| S | Switch at the current position |
| L | Toggle looping |

Click a waveform to seek. **Spectrum** compares average magnitudes on a logarithmic frequency axis. **Loss** shows the best score so far at each iteration. A lower score can still sound worse to you.

All components play together. The selector chooses which one to edit.

- **Sine** controls pitched sounds. On the button example, halve the first sine’s starting frequency to lower that component by an octave. The entire pitch curve moves with it.
- **Noise** controls hiss and rumble. Adjust center frequency and bandwidth. For texture noise, **Modulation** opens the rate, depth, phase and filter controls.
- **Transient** controls short impacts. Move the start time or adjust the attack and release.

Drag envelope points to shape the sound over time. **Reset** restores the last fit or imported patch.

## Export and replay

Export **SFX** for a compact binary patch, **JSON** to edit the parameters as text, or **WAV** for 16-bit rendered audio. Only the binary patch has to fit the selected budget. Import SFX or JSON in a new session to hear and edit it without the source. See [game playback](PLAYBACK.md) to use a patch outside the editor.

The [comparison page](https://l-chris.github.io/resfx/compare.html#laser) has 34 ready-to-play pairs fitted at 1 KB and 500 iterations. Compare [embers](https://l-chris.github.io/resfx/compare.html#archmage/embers), [snow](https://l-chris.github.io/resfx/compare.html#archmage/snow), an [eagle](https://l-chris.github.io/resfx/compare.html#archmage/call_eagle) or a [wolf](https://l-chris.github.io/resfx/compare.html#archmage/call_wolf) at the same position and gain.

## Compatibility

- Use a browser with WebAssembly SIMD, module workers and Web Audio. Audio stays on your device. The editor follows browser language preferences, falls back to English and remembers a manual selection.
- Input must decode to 0.1–10 seconds. File limits are 64 MiB for WAV, 2 MiB for MP3 or OGG, 1 MiB for JSON and 4096 bytes for SFX.
- The [importer](../web/compressed.js) uses the browser’s audio decoder. OGG files (`.ogg`, `.oga`, `.opus`) must contain a single Vorbis or Opus stream. If your browser cannot decode the clip, convert it to PCM WAV first. For MP3, the importer checks Xing/Info and encoder delay metadata to trim padding.
- Fitting uses 24 kHz mono. Frequencies above 12 kHz are lost. Dense impacts, reverb and overlapping sweeps are difficult to recreate. Use short effects. Speech and music fall outside the scope of the synthesizer.
