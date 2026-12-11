# guitab

**guitab** is a microtonal-ready guitar, fretted instrument, and percussion tablature editor built on the W3C MNX specification, featuring a built-in physical-modeling and percussion synthesizer, real-time YAML editing, MPE and multi-timbral MIDI playback, MIDI grid controller input, custom fretboard & Just Intonation fretlet editing, offline WAV audio export, and print-ready PDF/MNX export.

![Dark Mode](<assets/gifs/Dark Mode.gif>)

*Dark Mode*

![Light Mode](<assets/gifs/Light Mode.gif>)

*Light Mode*


---

## How to Install

### Homebrew (macOS & Linux)
```bash
brew install johnmichaelplatter/tap/guitab
```

### Prebuilt Binaries (macOS, Windows, Linux)
Download the latest prebuilt archive for your platform from the [GitHub Releases page](https://github.com/johnmichaelplatter/guitab/releases), extract the archive, and run `guitab`.

### From Source (Cargo)
```bash
cargo install --git https://github.com/johnmichaelplatter/guitab
```

---

## Instrument Setup & Multi-Instrument Scores

`guitab` supports single-instrument tabs as well as full multi-instrument arrangements combining pitched fretted instruments and drum/percussion kits.

- **Setup Mode & Instrument Configuration**: Switch to **Setup** mode to add, rename, reorder, remove, or configure each instrument in the score. For stringed instruments, configure the number of strings, Equal Divisions of the Octave (EDO), custom fretboard, and open string tuning. You can leverage [Kite's "ups and downs"](https://en.xen.wiki/w/Kite%27s_ups_and_downs_notation) notation for naming string notes in microtonal instruments, or use numerical EDO steps from C.
- **Octave Conventions**: A4 = 440 Hz reference, with octave numbers incrementing at C (C4 follows B3).
- **Multi-Instrument Arrangements**:
  - Combine any mix of fretted instruments and percussion kits on synchronized staves.
  - **Ensemble & Part Views in Layout Mode**: Toggle between the full **Ensemble** score (choosing which parts to include) or individual instrument parts for isolated editing and PDF export.

---

## Note Input

`guitab` uses two cursor modes on the tablature staff: **Select Mode** and **Edit Mode**. Press `?` (`Shift+/`) at any time to open the full **Keyboard Shortcuts** reference popup.

- **Navigation & Transposition**:
  - `Left` / `Right` arrows move across rhythmic events; `Up` / `Down` arrows move across strings/lines.
  - Pressing `Right` at the end of a measure or an incomplete tuplet automatically adds a fitting blank note to complete the bar or tuplet.
  - Use `Shift` + `Left` / `Right` (or `Shift` + click) to select a range of events, and `Ctrl`/`⌘` + `Shift` + `Up` / `Down` to extend a rectangular selection across parts.
    - Events can be Cut/Copied/Pasted/Duplicated with standard hotkeys.
    - Additional hotkeys include Cut Time (`Shift+Ctrl/⌘+X`), Insert Paste (`Shift+Ctrl/⌘+V`), and Insert Duplicate (`Shift+Ctrl/⌘+D`). These operations shift the timing of all following notes.
- **Entering Notes**:
  - Press `Enter` or start typing digits (`0`–`9`) on a selected stringed note (or mapped letters on percussion) to enter **Edit Mode**.
  - Type the fret number (or `X` for a muted string) and press `Enter` or an arrow key to accept the note.
  - Press `Backspace` or `Delete` to clear a note to a rest. In an overfilled tuplet or overloaded bar, pressing `Backspace` on excess rests (or repeatedly on offending trailing notes) trims the excess duration until the tuplet or measure is back within capacity.
- **Durations & Rhythm**:
  - Set note durations with number keys outside Edit Mode:
    - `8`: Whole note
    - `7`: Half note
    - `6`: Quarter note
    - `5`: Eighth note
    - `4`: 16th note
    - `3`: 32nd note
    - `2`: 64th note
  - `.` (Period): Toggle augmentation dot.
  - `R`: Convert the selected duration to a rest.
  - `;`: Create or remove a **Tuplet** (the dialog's SMuFL base duration selector stays synced with the duration palette).
  - `G`: Insert or toggle a **Grace Note**.
  - `Ctrl` + `3`/`4`/`5`/`6`: Switch the **Current Grid** division between `16th`, `8th`, `quarter`, and `half`. This allows for nudging notes or figures along by the selected grid division.
- **Quick Edit Shortcuts**:
  - `Shift` + `Up` / `Down`: Shift fret numbers on selected notes up or down by 1 fret.
  - `Alt`/`⌥` + `Up` / `Down`: Move selected notes up or down strings/lines.
  - `Alt`/`⌥` + `Left` / `Right`: Nudge selected notes earlier or later in time by the **Current Grid** division.
  - `Shift` + `Alt`/`⌥` + `Up` / `Down`: Nudge note durations up (longer) or down (shorter) through standard rhythmic values (`64th` ↔ `32nd` ↔ `16th` ↔ `8th` ↔ `quarter` ↔ `half` ↔ `whole`).
  - `Ctrl`/`⌘` + `Up` / `Down`: In multi-instrument scores, jump the selection cursor up or down instruments while keeping your rhythmic position.
  - `Ctrl`/`⌘` + `L`: Open or toggle **Synth Lab** (Internal Synthesizer & Patch Editor).
- **Techniques & Markings**:
  - `Shift+T`: Tie to the next note on the same string
  - `S`: Hammer-on / Pull-off (slur)
  - `T`: Tap
  - `L`: Slide to the next note on the same string
  - `B`: Add or edit a bend. Opens the interactive **Bend Curve Editor** with beat/sub-beat gridlines and EDO step lines (double-click the curve to add a point; double-click an existing point to remove it).
![Bend Editor](<assets/gifs/Bend Editor.gif>)
  - `H`: Natural Harmonic (`<N.H.>`), with nearest-harmonic guidance and EDO note naming for invalid fret positions.
![Nearby harmonic suggestions will pop up if no harmonic is found at that fret](<assets/gifs/String Harmonics.gif>)
  - `>` (`Shift+.`): Toggle Accent (`>`)
  - `C` / `Shift+C`: Toggle Chord Roll (`low-to-high` / `high-to-low`)
  - `Shift+M`: Insert Time Signature
  - `Ctrl`/`⌘`+`T`: Insert or edit a Text Marking (double-click existing text markings or `rit.`/`accel.` curves to edit or remove them)
  - Additional palette tools: **Strum** (Up/Down), **Tempo / rit. & accel.**, and **Repeats / Endings**.
- **Lyrics** (`Shift+L`):
  - Type a word/syllable and press `OK`/`Enter` to add a lyric to a duration.
  - Press `Space` to automatically advance to the next duration.
  - Type `-` to split/hyphenate a syllable, or `_` to extend a word/final syllable.
  - Multi-line lyrics are supported; switch between lyric lines with `Up`/`Down`.

---
## Percussion & Drum Tablature

`guitab` includes full support for multi-line drum and percussion tablature with General MIDI note mapping and customizable tab letter symbols.
![Percussion Tab](<assets/gifs/Drumset Tab.gif>)

### Creating & Configuring a Percussion Instrument
- When starting a new tab or clicking **+ Add Instrument** in **Setup** mode, select **Drum / Percussion** as the instrument type.
- **Built-in Drum Kit Presets**: Choose from ready-to-use templates to get started immediately.
- **Customizing Staff Lines**:
  - Add, remove, or reorder staff lines (top to bottom) to match your kit layout.
  - Set each line's **Name**, short **Label** (e.g. `HH`, `SD`, `BD`), **Main Symbol** (e.g. `x`, `o`), and primary General MIDI percussion note.
  - **Tab Letter Mappings**: Click **+ Add Tab Letter Mapping** on any line to bind additional lowercase letters (`a`–`z`) to alternate articulations or GM percussion notes on that same staff line (for example, `o` for open hi-hat, `p` for pedal hi-hat, `b` for ride bell, or `r` for rimshot).
- **Saving & Sharing Drum Presets**: Save custom kit layouts to your local preset library, or import/export single kits or full drum preset libraries as YAML files.

### Entering Percussion Notes
- Navigate across lines with `Up`/`Down` and events with `Left`/`Right`.
- Enter **Edit Mode** (`Enter`) on a drum line and type any mapped tab letter (or press `Space`/`Enter` for the line's main symbol) to place a hit. Multiple lines can be combined within the same rhythmic event.
- Standard rhythmic durations, accents (`>`), tuplets, grace notes, repeats, and copy/paste operations all work identically on percussion staves.

---

## Internal Synthesizer & Synth Lab

In addition to external MIDI playback,  `guitab` includes a built-in, zero-dependency, microtonal-native audio synthesizer so you can compose and audition scores without the need for a DAW. Both the physical modeling and FM synth models require very little CPU overhead. 

Open **Synth Lab** from the top bar, press `Ctrl`/`⌘`+`L` at any time, or click an instrument's gear icon in **Setup** mode to configure audio output and shape each instrument's patch independently.

### Audio Output, Buffer Sizes & Routing
- **Audio Output Device & Buffer Size**: Select your preferred system audio output device and choose a buffer size (lower = less latency, higher = fewer pops and cracks). Includes a **Panic** button to immediately silence all voices.
- Each instrument can be routed through the **Internal Synth**, **External MIDI**, or both at once. There is a manual sync feature to line up external MIDI notes with internal audio. 

### Pitched Synthesis Engines Details
Each pitched instrument supports full microtonal frequencies (EDO, custom fretboards, Just Intonation, bends, slides, hammer-ons/pull-offs, palm mutes, and natural harmonics) across two selectable engines:
- **Physical String (Extended Karplus-Strong Waveguide)**:
  - **Instrument Body Profiles**: Choose between `Acoustic Guitar`, `Electric Clean`, `Electric Overdrive`, `Fingered Bass`, `Picked Bass`, and `Harp / Lute`.
  - **String Waveguide Controls**: Pluck position, pick hardness, transient noise mix, T60 sustain decay, loop brightness, wound-string inharmonicity dispersion, palm-mute damping, and natural harmonic node damping.
  - **Physical Modeling Realism**: Dual-polarization string detune and bridge coupling, energy-driven tension modulation pitch drop on hard plucks, fret buzz/sizzle, and passive sympathetic bridge resonance across open strings.
  - **Body Resonator & 4-Band Parametric EQ**: Shape acoustic body resonances, pickup character, and post-resonator tone.
- **2-Operator FM Synth**:
  - Harmonic ratio, modulation index, and independent **Carrier** and **Modulator** ADSR envelopes for keyboard, mallet, and melodic backing tones.

### Physical-Modeling Percussion & Cymbal Engine
![Various Percussion Physical Model Synths](<assets/gifs/Synth Lab.gif>)
Percussion tracks use dedicated physical models for drums, cymbals, bells, and various hand percussion covering the 28 General MIDI percussion roles.

The individual percussion models have a wide variety of parameters you can use to dial in sounds for any GM perucussion type sound. (Or just use the defaults, I think they sound pretty good!)

### Presets & Live Audition
- Presets are included for acoustic and electric guitars (clean and overdriven), as well as both electric and upright basses.
- **Custom Presets & Master Gain**: Save and load instrument patches as JSON presets, adjust per-instrument **Master Gain**, and double-click any slider or number box to reset it to the preset value.
- Use the built in buttons for previewing sounds as you make tweaks. Sounds also change live while playback is happening. 

---

## MIDI Settings and Playback

`guitab` sends real-time MIDI to any virtual or hardware synthesizer on your system, with full microtonal pitch-bend support and multi-instrument routing.

- **Playback Controls**:
  - Click **▶ Play** or press `P` to play all parts from the currently selected note (`Shift+P` plays all parts from the start of the score).
  - Press `Ctrl`/`⌘`+`P` to solo playback only the currently active instrument part from the selected note (`Shift`+`Ctrl`/`⌘`+`P` solos from the start).
- **Per-Instrument MIDI Configuration**:
  - Open the **Inspector → MIDI** tab (or click an instrument's keyboard icon in **Setup** mode) to configure each instrument independently:
    - **Multiple MIDI Output Ports**: Route each instrument part to its own dedicated MIDI device or virtual port (e.g. Lead Guitar to IAC Driver Bus 1, Rhythm Guitar to IAC Driver Bus 2, Drums to a drum sampler). Click `⟳` to refresh available ports.
    - **Per-Instrument PB Range & Mode**: Set pitch bend range (`±1` to `±48` semitones) and **Multi-Timbral** vs. **MPE** mode independently per instrument. Make sure this matches your synth!
      - **MPE String Limit Warning**: Since MPE synths reserve channel 1 for full instrument control, only channels 2-16 are usable for MPE synths.
    - **Per-String Channel & Percussion Note Summary**: Map String 1..N to specific MIDI channels (with one-click default reset), or inspect each percussion line's tab symbol and GM MIDI note assignments.

---

## WAV Audio Export

You can now render your complete multi-instrument score directly to an audio file using the built-in synthesizer via **File → Export → WAV...**!

## Grid Controller Input
![Adding grid controller, calibrating, and Just Play mode](<assets/gifs/Grid Controller.gif>)

`guitab` supports hardware MIDI grid controllers (such as Novation Launchpads, LinnStrument, Ableton Push, or generic multi-row pad controllers) for fast tablature entry and live auditioning.

### Multi-Controller Setup & Inspector Panel
- Open the **Inspector → Grid** tab to manage connected controllers.
- Connect up to **4 simultaneous grid controllers** independently.
- **Fret Offset** (`-` / `+`): Shift the fret range covered by each controller, enabling multiple grid controllers to span consecutive registers of the fretboard (e.g., Controller 1 for frets 0–8, Controller 2 for frets 9–17).

### Calibration
When you first use a new grid controller, calibrate its 4 corners in the Grid panel. Calibration is saved with your app configuration so you only need to do it once.

### Grid Input Mode
Striking pads on a connected, calibrated grid controller activates **Grid Input Mode**. After a brief 0.5 s chord latch, the notes are written into the tab and the cursor advances to the next event.

_Tip: change duration with the number keys before adding notes from the grid controller, and use `Ctrl/⌘+Z` to undo a chord._

### "Just Play" Audition Mode
Toggle **Just Play** in the Grid panel to bypass tab entry and freely jam, explore alternate tunings, or audition chord shapes through the internal synth or external MIDI with proper per-string voice stealing.

---

## Layout Mode & PDF Export

Switch between **Write** (continuous horizontal scrolling) and **Layout** (paginated print preview) modes from the top bar or **View** menu:

- **Continuous (Write) Mode**:
  - A single horizontal scrolling timeline designed for fast composition, note entry, and playback tracking, with toolbar zoom controls (`-` / `+`).
- **Layout Mode**:
  - A WYSIWYG paginated print preview for **Ensemble** or individual **Part** layouts.
  - **Page Setup** (**Edit → Page Setup...**): Configure **Letter** or **A4** paper size, **Portrait** or **Landscape** orientation, and independent **Top / Bottom / Left / Right** page margins (in Inches or Millimeters). Margins are respected by both staves and left-hand instrument names.
  - **Interactive Positioning & Breaks**: Click and drag individual score elements (lyrics, tempo markings, directions) to fine-tune placement. Also in Layout Mode, add system/page breaks, or lock a bar range with **Make into System**.
  - **Scale Factor**: Found in the Pallete in Layout mode, adjust page layout scaling from to fit multi-instrument scores comfortably onto each page.
  - **Ensemble Part Filter & Batch PDF Export**: Choose which instruments to include in the Ensemble layout via the **Include** dropdown. Then export the current layout (**File → Export → PDF**), or export every instrument part as its own separate PDF file into a chosen folder (**File → Export → All Parts (PDFs)...**).

---

## Instrument Setup & Custom Fretboard Editor

Configure open string tunings, pitch reference frequencies, and custom fretboards directly in **Setup** mode.

The open string tuning of a stringed instrument can be changed at any time, and when you leave **Setup** mode after changing tunings, `guitab` prompts you to refit existing music onto the new tuning. This can be used to:
- Convert music between different EDOs (Equal Divisions of the Octave)
- Play the same music with different open string tunings or capos
- Adapt standard music to microtonal or Just Intonation fretboards

If no acceptable fit can be found, `guitab` highlights "impossible" notes. `Ctrl`/`⌘`+`Z` can always undo any conversion.

### Custom Fretboard & Fretlet Editor
![Custom Fretboard Editor](<assets/gifs/Custom Fret Editor.gif>)
Click **Custom Fretboard Editor** in instrument setup to build non-EDO fretboards:
- Type a valid interval into the **Dotted Guide Grid** box:
  - a **JI ratio**, like `5/4` (contains `/`)
  - a **cents value**, like `130.0` (contains `.`)
  - an **EDO step**, like `1\12` (contains `\`, interpreted as 1 step of 12-EDO)
- **Placing Frets/Fretlets**: Click on a guide line to add a fretlet for that string, double-click to place a full fret across all strings, or right-click to remove frets/fretlets.
- **Re-Numbering Frets**: Full frets auto-increment; click any fret's number above the fretboard to override it (e.g. `3.5` for a partial fret).
- **Note Names**: Automatically inferred from the interval, with optional per-fret overrides in the fret list.

### Instrument Presets & Library Export / Import
- **Built-in Presets**: Pre-configured setups for popular EDO systems (12, 19, 22, 31, Kite fretting), Quarter-Tone guitar, and 11-Limit Just Intonation.
- **Saving, Loading, Export & Import**: Save custom instruments and fretboards to your local preset library, or export/import single presets and full preset libraries as YAML files.

---

## MNX YAML Editor

The score's underlying data structure is based on W3C's evolving MNX standard. Open the live YAML source in the right **Inspector → YAML** tab:

- **Two-Way Live Sync**: Every action in the tablature GUI updates the MNX YAML document in real time, and manual edits in the YAML inspector immediately re-validate and re-render the tablature.
- **Selection & Playhead Tracking**: Selected events/notes are highlighted in the YAML source, and a scrollbar playhead indicator helps locate the current position in long scores.
- **Rhythm & Syntax Validation**: Syntax errors, tuplet inner-duration mismatches, and overloaded measures are highlighted with detailed diagnostics in the bottom **Validation Errors** drawer.

---

## Changelog

### Current release: v0.9
- **Major UI Updates**:
  - Removed clutter, streamlined color schemes and unified dialogues more
  - Added Custom theme editor to change fonts and colors
- **Percussion & Drum Tablature**:
  - Added full **Drum / Percussion** instrument type with customizable staff line count, line names/labels, main hit symbols, GM MIDI note assignments, and per-line **Tab Letter Mappings** (`a`–`z`).
  - Added 5 built-in drum kit presets (`6-Line Standard`, `8-Line Full`, `5-Line Compact`, `4-Line Minimal / Jazz`, `Latin / Aux Percussion`) with local preset saving and YAML import/export.
- **Built-in Physical-Modeling & Percussion Synthesizer (`Synth Lab`)**:
  - Added a real-time, microtonal-native internal synthesizer with two pitched engines: **Extended Karplus-Strong Physical String** and a **2-Operator FM Synth**.
  - Added a dedicated physical-modeling **Percussion & Cymbal Synth** covering 28 General MIDI drum/percussion roles, including coupled snare wires, choke groups, and two-stage dispersion + inharmonic comb cymbals where repeated strikes compound and swell naturally onto the same modeled instrument body.
  - Added audio output device selection and expanded buffer size options (`Auto`, `64`, `128`, `256`, `512`, `1024`, `2048`, `4096` frames) with improved cross-platform audio stability.
  - Added factory presets (filtered cleanly by pitched vs. percussion instrument type), JSON preset save/load, per-instrument Master Gain, double-click slider reset, and Live Audition controls (including rolled open-string strum and `2/1` natural harmonic).
- **Offline WAV Audio Export**:
  - Added **File → Export → WAV...** to render all instrument parts offline through the internal synth with selectable sample rate (`44.1`, `48.0`, `96.0 kHz`), bit depth (`16-bit PCM`, `24-bit PCM`, `32-bit Float`), optional `-1.0 dBFS` peak normalization, automatic natural ring-out tail detection, and cancellable background progress.
- **Audio & External MIDI Sync & Playback Improvements**:
  - Added independent per-instrument **Internal Synth** and **External MIDI** routing checkboxes.
  - Added per-MIDI-port **Synth Sync** latency compensation (ms offset saved per machine) and a **♪ Sync Test** pulse to align internal audio with external MIDI synths/DAWs.
- **PDF & Layout (Engrave) Mode Improvements**:
  - Added **Edit → Page Setup...** with **Letter/A4** size, **Portrait/Landscape** orientation, and independent **Top/Bottom/Left/Right** page margins (in inches or millimeters) respected by instrument names and staves.
  - Added Layout **Scale Factor** (`40%`–`150%`).
  - Improved per-page vertical system spacing to calculate gaps only for elements actually present on each page (such as lyrics).
  - Added **File → Export → All Parts (PDFs)...** batch export and an Ensemble **Include** instrument filter dropdown, plus double-click title/subtitle/composer editing in Layout mode.
- **Notation, Rhythm & Workflow Improvements**:
  - Added **64th notes**!
  - Improved tuplet and measure rhythm validation & editing: overfilled/incomplete tuplets are now validated accurately, `Backspace` trims excess rests in overfilled tuplets and overloaded bars, `Right Arrow` completes incomplete tuplets, tuplet ratios display `inner:outer` when outer ≠ 2, and the Create Tuplet dialog features a palette-synced SMuFL duration dropdown.
  - Added new shortcuts: `Ctrl+3/4/5/6` (Grid step), `G` (Grace note), `;` (Tuplet), `C` / `Shift+C` (Roll chord), `>` (`Shift+.`) (Accent), `Shift+M` (Time Signature), `Ctrl`/`⌘`+`T` (Text Marking), and `?` (Keyboard Shortcuts popup).
  - Enhanced curve & marking UX: beat/sub-beat gridlines in the Bend editor, double-click to add/remove points in Bend and Tempo curves, double-click to edit `rit.`/`accel.` and text markings, and EDO-aware nearest-harmonic suggestions in the Natural Harmonic dialog.
  - Reduced MNX/YAML verbosity by assigning event and note IDs only when required by ties, slurs, beams, or arpeggios.
  - Improved **Just Play** grid controller auditioning and per-string voice stealing

### v0.8.3 – v0.8.5
- Configured Windows `wgpu` DirectX 12 backend and release distribution packaging fixes.

### v0.8.2
- **Multi-Instrument Arrangements**:
  - Full support for adding, editing, reordering, and deleting multiple instrument tabs in a single score.
  - **Stacked Continuous View**: All instrument staves are rendered vertically stacked with synchronized measure widths and common beat lines.
  - **Ensemble vs. Part Views**: Layout Mode provides both full "Ensemble" view (with system brackets and instrument labels) and isolated individual instrument tabs for printing and PDF export.
  - **Per-Instrument MIDI Routing & Multi-Port Output**:
    - Assign distinct MIDI output devices per instrument (enabling multi-port routing to different hardware synths or virtual buses simultaneously).
    - Independent pitch bend range (`±1` to `±48` st) and operating mode (Multi-Timbral vs. MPE) per instrument.
  - New solo playback shortcuts (`Ctrl`/`⌘`+`P` to play from selected note, `Shift`+`Ctrl`/`⌘`+`P` to play from start).
- **Navigation & Workflow Shortcuts**:
  - **Jump Between Parts** (`Ctrl`/`⌘` + `Up` / `Down`): Instantly jump between adjacent instrument staves while retaining your exact rhythmic position in the timeline.
  - **Duration Nudge** (`Shift` + `Alt`/`⌥` + `Up` / `Down`): Step note durations up or down through standard rhythmic values (whole, half, quarter, 8th, 16th, 32nd) in both Select Mode and Edit Mode.
- **Bug fixes**:
  - Bug fixes re: slur/tie behavior
  - "Let ring" ties render correctly in MIDI without premature note-offs
  - Tempo markings can now be deleted/edited
  - Special barlines (repeats, 1st/2nd endings) behavior when copy/pasting fixed
  - Fixed EDO tuning on custom fretboards
  - Moved lyric extenders to standard MNX spec; corrected visual rendering for extenders
  - Grid controller calibration preserved with app data

### v0.8.0
- **Custom Fretboard & Just Intonation Fretlet Editor**:
  - Visual interactive neck editor supporting JI ratios, cents, and EDO intervals.
  - Partial fretlet placement, double-click full frets, right-click removal, custom fret renumbering (e.g. 3.5), and auto note naming.
- **Hardware MIDI Grid Controller Integration**:
  - Connect up to 4 simultaneous MIDI grid controllers (Novation Launchpads, LinnStrument, Push, etc.).
  - 4-corner calibration, per-controller fret offsets, 0.5s chord latching, and "Just Play" audition mode.
- **Instrument Presets & Library**:
  - Pre-configured instrument setups for popular EDO systems (12, 19, 22, 31, Kite guitar) and JI tunings.
  - Preset export and import via YAML files.
- **Score Information**: Added title, subtitle, and composer metadata fields in Layout Mode.
- **Stability & Performance**: CoreMIDI sleep recovery fixes and rendering optimizations.

### v0.7.1
- **Cold Start Open Dialogue**: Graceful open/new tab dialogue on launch when default files are not found, avoiding crash or error screens.
- **Documentation**: Initial comprehensive README guide and installation documentation.

### v0.7.0
- **Initial Public Beta Release**:
  - Microtonal guitar tablature editor built on W3C MNX specification with real-time two-way YAML editing.
  - Graphical tablature UI built with `egui` featuring Select Mode (blue) and Edit Mode (orange).
  - Real-time MIDI playback with Multi-Timbral (channel per string) and MPE microtonal pitch bends.
  - Full tablature notation: bends (interactive curve editor), slides, taps, hammer-ons/pull-offs, ties, natural harmonics, accents, strums, arpeggio rolls, muted notes, tuplets, grace notes, repeat barlines, and 1st/2nd endings.
  - Multi-line lyrics entry with hyphens and extenders.
  - Continuous editing mode and paginated WYSIWYG Layout Mode with drag-and-drop offset adjustments.
  - Print-ready PDF and MNX export.
