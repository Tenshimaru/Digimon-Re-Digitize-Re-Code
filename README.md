<a id="top"></a>

<p align="center">
  <img src="docs/screenshots/readme_assets/hero_banner.png" alt="Digimon Re:Digitize Re:Code" width="100%">
</p>

<p align="center">
  <a href="https://digimonrevival.com/recode"><img src="docs/screenshots/readme_assets/cta_website.png" alt="Official Page: digimonrevival.com/recode" width="275"></a>
  &nbsp;&nbsp;
  <a href="https://discord.gg/6qE8mrtNgE"><img src="docs/screenshots/readme_assets/cta_discord.png" alt="Join Discord Server" width="275"></a>
  &nbsp;&nbsp;
  <a href="#quick-start"><img src="docs/screenshots/readme_assets/cta_release.png" alt="Quick Start: Optional launcher or CLI" width="275"></a>
</p>

<p align="center">
  <sub>Standalone native Windows x86_64 edition of <i>Digimon World Re:Digitize Decode</i> (<code>CTR-P-ADJJ</code>, Title ID <code>00040000000AFC00</code>) powered by pure ahead-of-time static recompilation, hardware Vulkan rendering, true Hor+ widescreen, native <code>60 FPS</code>, a fresh <code>EN</code>, <code>PT-BR</code>, and <code>ES</code> localization faithful to the Japanese original, online Colosseum networking, and optional Modern 3D Models.</sub>
</p>

<a id="gallery"></a>
<p align="center">
  <img src="docs/screenshots/readme_assets/divider_gallery.png" alt="Showcase Gallery" width="100%">
</p>

<p align="center">
  <sub>Captured offscreen on Windows x86_64 via hardware Vulkan rasterization (<code>1280x720</code> <code>16:9</code> and <code>1680x720</code> <code>21:9</code> Hor+).</sub>
</p>

| Title screen (`16:9` + `4x` HD English UI) | Intro anime cutscene (`16:9` widescreen) |
| :---: | :---: |
| <img src="docs/screenshots/01_title_screen.png" alt="Title screen" width="100%"> | <img src="docs/screenshots/02_intro_anime_fmv.png" alt="Intro anime FMV" width="100%"> |
| **Railroad Plains 3D field (`16:9`, English minimap)** | **Story dialogue (`16:9` widescreen, English)** |
| <img src="docs/screenshots/03_field_railroad_plains.png" alt="Railroad Plains 3D field" width="100%"> | <img src="docs/screenshots/04_story_dialogue.png" alt="Story dialogue scene" width="100%"> |
| **Localized `4x` HD Attack Gauge (`1280x720`)** | **Real-time combat VFX (`1280x720`, English HUD)** |
| <img src="docs/screenshots/05_battle_combat_vfx.png" alt="Real-time battle VFX" width="100%"> | <img src="docs/screenshots/06_battle_agumon_vs_betamon.png" alt="Agumon vs Greymon battle" width="100%"> |

<a id="widescreen"></a>
<p align="center">
  <img src="docs/screenshots/readme_assets/divider_features.png" alt="Widescreen and Single-Screen" width="100%">
</p>

| Hor+ `16:9` widescreen (`1280x720`, File City) | Hor+ `21:9` ultrawide (`1680x720`, expanded 3D FOV) |
| :---: | :---: |
| <img src="docs/screenshots/07_qol_aspect_5x3_vanilla.png" alt="Hor+ 16:9 File City" width="100%"> | <img src="docs/screenshots/08_qol_aspect_21x9_horplus.png" alt="Hor+ 21:9 File City" width="100%"> |
| **Free-roam 3D camera orbit (`16:9`)** | **File City courtyard & dynamic minimap (`16:9`)** |
| <img src="docs/screenshots/09_qol_camera_orbit.png" alt="3D camera orbit in Railroad Plains" width="100%"> | <img src="docs/screenshots/12_qol_widescreen_16x9_dual.png" alt="File City courtyard 16:9 widescreen" width="100%"> |
| **English dialogue (`Railroad Plains`)** | **English dialogue + `4x` 3D `ELDER` sign (`File City`)** |
| <img src="docs/screenshots/10_qol_dialogue_en_railroad.png" alt="English dialogue in Railroad Plains" width="100%"> | <img src="docs/screenshots/11_qol_dialogue_en_file_city.png" alt="English dialogue in File City" width="100%"> |

### Context-aware single-screen mode (`--layout single`, default)

Automatically adapts between full-screen cinema, field minimap, tactical battle PiP, and the split Digivice deck with zero window resizing:

| `CinematicFull` (dialogue & cutscenes, 100% view) | `FieldMinimap` (3D field + dynamic `ReCodeUI` minimap) |
| :---: | :---: |
| <img src="docs/screenshots/13_single_screen_cinematic_en.png" alt="CinematicFull single-screen dialogue" width="100%"> | <img src="docs/screenshots/14_single_screen_field_minimap.png" alt="FieldMinimap single-screen exploration" width="100%"> |
| **`BattleHud` (3D arena + tactical battle PiP)** | **`InteractiveDeck` (Digivice split in `1280x720`)** |
| <img src="docs/screenshots/15_single_screen_battle_pip.png" alt="BattleHud single-screen combat" width="100%"> | <img src="docs/screenshots/16_single_screen_digivice_deck.png" alt="InteractiveDeck Digivice menu" width="100%"> |

<a id="localization"></a>
<p align="center">
  <img src="docs/screenshots/readme_assets/divider_localization.png" alt="Localization and ReCodeUI Font" width="100%">
</p>

- **New Faithful Localization (100.0% Script Coverage)**: A fresh English, Brazilian Portuguese, and Spanish localization covering all `25,159 / 25,159` unique strings (`73,365 / 73,365` occurrences), written directly from the original Japanese 3DS script to stay faithful to the tone, dialogue, and official Japanese Digimon terminology, paired with proportional word-wrap and native Latin-1 accented and punctuation glyphs (`á..ú`, `ñ`, `ç`, `¡`, `¿`).
- **Original-Style TrueType Font & Dynamic Sprites**: Generates `ReCodeUI.ttf` (`349` glyphs covering ASCII, `57` Latin-1 accents and punctuation, symbols, and Kana) directly from the game's original sprite glyph sheets and renders `15` flat UI-font atlases dynamically in memory (all `56` area-map nameplates, care menu strip, error banners, and voice-cast credits) for `EN`, `PT-BR`, and `ES`.
- **Dynamic Button Prompts & Cinema Subtitles**: Automatically adapts control labels for `PlayStation`, `Xbox`, `Keyboard/Mouse`, and `3DS`, paired with borderless synchronized subtitles across all `6/6` cutscenes.

| Live PT-BR dialogue (`DECODE_LANG=pt`, accented text) | Cutscene subtitles (`EN`) |
| :---: | :---: |
| <img src="docs/screenshots/17_dialogue_pt_br.png" alt="Brazilian Portuguese dialogue" width="100%"> | <img src="docs/screenshots/18_cutscene_subtitles_en.png" alt="Cutscene subtitles in English" width="100%"> |
| **Cutscene subtitles (`PT-BR`)** | **Localized `4x` HD Boot Caution screen (`1280x720`)** |
| <img src="docs/screenshots/19_cutscene_subtitles_pt.png" alt="Cutscene subtitles in Brazilian Portuguese" width="100%"> | <img src="docs/screenshots/30_ui_en_boot_caution_widescreen.png" alt="Localized Boot Caution screen" width="100%"> |

<p align="center">
  <img src="docs/screenshots/27_ui_hd_texture_pack_en.png" alt="4x HD 2D UI and 3D world texture pack overview" width="94%"><br>
  <sub><code>4x</code> HD localized 2D UI &amp; 3D world signage atlas overview</sub>
</p>

<a id="campaign"></a>
<p align="center">
  <img src="docs/screenshots/readme_assets/divider_bosses.png" alt="Campaign and Boss Battles" width="100%">
</p>

<p align="center">
  <sub>Captured across all three story arcs (<i>Subspecies Digimon</i>, <i>Lament of the X-Antibody</i>, and <i>Scheme of the Demon Lords</i>) in <code>1280x720</code> <code>16:9</code> widescreen.</sub>
</p>

### Recorded `1280x720` boss battle videos

Click any animated preview below to watch the full `1280x720` `30 FPS` H.264 recording:

| Arc 1: Signpost Forest (`Greymon`) | Arc 1: Memorial Stela Cavern (`BlackWarGreymon`) |
| :---: | :---: |
| <a href="docs/videos/boss_01_signpost_forest_greymon.mp4"><img src="docs/videos/previews/boss_01_signpost_forest_greymon.webp" alt="Greymon boss battle preview" width="100%"></a><br><sub><a href="docs/videos/boss_01_signpost_forest_greymon.mp4">Watch full MP4 (<code>1280x720</code>, <code>30 FPS</code>)</a></sub> | <a href="docs/videos/boss_02_memorial_cavern_blackwargreymon.mp4"><img src="docs/videos/previews/boss_02_memorial_cavern_blackwargreymon.webp" alt="BlackWarGreymon boss battle preview" width="100%"></a><br><sub><a href="docs/videos/boss_02_memorial_cavern_blackwargreymon.mp4">Watch full MP4 (<code>1280x720</code>, <code>30 FPS</code>)</a></sub> |
| **Arc 2: Powdery Cliff (`Omegamon X-Antibody`)** | **Arc 2: Subspecies Forest (`Death-X-mon`)** |
| <a href="docs/videos/boss_03_royal_knight_omegamon_x.mp4"><img src="docs/videos/previews/boss_03_royal_knight_omegamon_x.webp" alt="Omegamon X-Antibody boss battle preview" width="100%"></a><br><sub><a href="docs/videos/boss_03_royal_knight_omegamon_x.mp4">Watch full MP4 (<code>1280x720</code>, <code>30 FPS</code>)</a></sub> | <a href="docs/videos/boss_04_x_program_death_x_mon.mp4"><img src="docs/videos/previews/boss_04_x_program_death_x_mon.webp" alt="Death-X-mon boss battle preview" width="100%"></a><br><sub><a href="docs/videos/boss_04_x_program_death_x_mon.mp4">Watch full MP4 (<code>1280x720</code>, <code>30 FPS</code>)</a></sub> |
| **Arc 3: Fluorescent Cave (`Lucemon: Falldown Mode`)** | **Arc 1 Finale: Kernel Sphere (`Vitium`)** |
| <a href="docs/videos/boss_05_demon_lord_lucemon_fm.mp4"><img src="docs/videos/previews/boss_05_demon_lord_lucemon_fm.webp" alt="Lucemon Falldown Mode boss battle preview" width="100%"></a><br><sub><a href="docs/videos/boss_05_demon_lord_lucemon_fm.mp4">Watch full MP4 (<code>1280x720</code>, <code>30 FPS</code>)</a></sub> | <a href="docs/videos/boss_06_final_boss_vitium.mp4"><img src="docs/videos/previews/boss_06_final_boss_vitium.webp" alt="Vitium final boss battle preview" width="100%"></a><br><sub><a href="docs/videos/boss_06_final_boss_vitium.mp4">Watch full MP4 (<code>1280x720</code>, <code>30 FPS</code>)</a></sub> |

### Full-campaign `16:9` widescreen gallery

| Opening cinema title emblem (`Arc 1`) | Railroad Plains sunrise with Agumon (`Arc 1`) |
| :---: | :---: |
| <img src="docs/screenshots/31_arc1_prologue_gigo_incident_anime.png" alt="Opening cinema title emblem" width="100%"> | <img src="docs/screenshots/32_arc1_railroad_plains_agumon_sunrise.png" alt="Railroad Plains sunrise with Agumon" width="100%"> |
| **File City market plaza with GeoGreymon** | **Colosseum reception with Lilimon** |
| <img src="docs/screenshots/33_arc1_file_city_market_geogreymon.png" alt="File City market with GeoGreymon" width="100%"> | <img src="docs/screenshots/34_arc1_colosseum_lilimon_reception.png" alt="Colosseum reception in 16:9 widescreen" width="100%"> |
| **Signpost Forest event with Guardromon** | **Submerged Ruins with RizeGreymon** |
| <img src="docs/screenshots/35_arc1_signpost_forest_guardromon_event.png" alt="Signpost Forest Guardromon event" width="100%"> | <img src="docs/screenshots/36_arc1_submerged_ruins_rizegreymon.png" alt="Submerged Ruins with RizeGreymon" width="100%"> |
| **Ancient Bone Swamp with MetalGreymon** | **Gravel Wasteland with ShineGreymon** |
| <img src="docs/screenshots/37_arc1_ancient_bone_swamp_metalgreymon.png" alt="Ancient Bone Swamp with MetalGreymon" width="100%"> | <img src="docs/screenshots/38_arc1_gravel_wasteland_shinegreymon.png" alt="Gravel Wasteland with ShineGreymon" width="100%"> |
| **Fluorescent Cave with Dukemon** | **Powdery Cliff with MetalGarurumon** |
| <img src="docs/screenshots/39_arc1_fluorescent_cave_dukemon.png" alt="Fluorescent Cave with Dukemon" width="100%"> | <img src="docs/screenshots/40_arc1_powdery_cliff_metalgarurumon.png" alt="Powdery Cliff with MetalGarurumon" width="100%"> |
| **Bonkeno Volcano with WarGreymon** | **Binary Castle with Omegamon** |
| <img src="docs/screenshots/41_arc1_bonkeno_volcano_wargreymon.png" alt="Bonkeno Volcano with WarGreymon" width="100%"> | <img src="docs/screenshots/42_arc1_binary_castle_omegamon.png" alt="Binary Castle with Omegamon" width="100%"> |
| **Dimensional breach climax against Vitium (`Arc 1` finale)** | **Infinity Mountain with Alphamon (`Arc 2`)** |
| <img src="docs/screenshots/43_arc1_dimension_breach_vitium_climax.png" alt="Dimensional breach Vitium climax" width="100%"> | <img src="docs/screenshots/44_arc2_infinity_mountain_alphamon.png" alt="Infinity Mountain with Alphamon" width="100%"> |
| **Death-X-mon showdown (`Arc 2` finale)** | **Dark Area with Dukemon (X-Antibody) (`Arc 3`)** |
| <img src="docs/screenshots/45_arc2_lament_death_x_mon_showdown.png" alt="Lament of the X-Antibody Death-X-mon showdown" width="100%"> | <img src="docs/screenshots/46_arc3_dark_area_demon_lords_dukemon_x.png" alt="Dark Area Demon Lords with Dukemon X-Antibody" width="100%"> |

<a id="modern-models"></a>
<p align="center">
  <img src="docs/screenshots/readme_assets/divider_modern_models.png" alt="Modern 3D Models" width="100%">
</p>

<p align="center">
  <sub>Optional integration with <b>Modern Digimon Models</b> (<code>182</code> species, <code>83.5%</code> roster coverage) featuring <code>4x</code> HD textures and retargeted combat animations to replace the original base models. Toggle it on or off anytime without affecting the vanilla experience.</sub>
</p>

| Modern 3D Agumon close-up (`1280x720`) | Modern 3D combat (`1280x720`) |
| :---: | :---: |
| <img src="docs/screenshots/49_modern_3d_agumon_closeup_widescreen.png" alt="Modern 3D Agumon close-up in widescreen" width="100%"> | <img src="docs/screenshots/50_modern_3d_battle_widescreen.png" alt="Modern 3D battle in widescreen" width="100%"> |

Bonus Modern 3D boss recordings: [boss_01_signpost_forest_greymon_modern.mp4](docs/videos/boss_01_signpost_forest_greymon_modern.mp4) | [boss_03_royal_knight_omegamon_x_modern.mp4](docs/videos/boss_03_royal_knight_omegamon_x_modern.mp4)

<a id="online"></a>
<p align="center">
  <img src="docs/screenshots/readme_assets/divider_online.png" alt="Online Colosseum and Peripherals" width="100%">
</p>

| Feature | Endpoint / Interface | Description |
| :--- | :--- | :--- |
| **Online Colosseum** | `https://api.digimonrevival.com` | Global rankings, downloadable AI tamers, and live health telemetry at `/status`. |
| **Wireless & Internet Rooms** | `wss://colosseum.digimonrevival.com/ws/uds` | Automatic local LAN discovery or global TLS WebSocket relay via `--room`. |
| **Cloud StreetPass** | Automatic background sync | Exchanges DigiStorage boxes automatically on boot and between sessions. |
| **QR Code Scanner** | Drag-and-drop or `--qr <image>` | Reads `.png`, `.jpg`, or `.bmp` QR cards directly. Eight verified cards ship in `port/data/qr/`. |

<a id="launcher"></a>
<p align="center">
  <img src="docs/screenshots/readme_assets/divider_launcher.png" alt="Optional Launcher" width="100%">
</p>

<p align="center">
  <sub>The <code>Digimon Revival</code> launcher is an <b>optional</b> convenience utility designed for effortless automatic updates, ROM setup, and profile management. Every feature of <code>Digimon Re-Digitize Re-Code.exe</code> can be configured and launched directly from the CLI or in-game menu without it.</sub>
</p>

<p align="center">
  <img src="docs/screenshots/51_digimon_revival_launcher_main.png" alt="Digimon Revival launcher main view" width="92%"><br>
  <sub>Optional launcher home (<code>EN</code>, <code>PT-BR</code>, and <code>JP</code>; <code>ES</code> coming soon)</sub>
</p>

| Optional Settings & Mod Toggle | Game Library View |
| :---: | :---: |
| <img src="docs/screenshots/52_digimon_revival_launcher_settings.png" alt="Digimon Revival settings and mod toggles" width="100%"> | <img src="docs/screenshots/53_digimon_revival_launcher_hub.png" alt="Digimon Revival game library view" width="100%"> |

<a id="status"></a>
<a id="overview"></a>
<p align="center">
  <img src="docs/screenshots/readme_assets/divider_overview.png" alt="Engineering Status" width="100%">
</p>

<p align="center">
  <img src="docs/screenshots/00_status_dashboard.png" alt="Digimon Re:Digitize Re:Code Status Dashboard" width="96%">
</p>

| Core Engineering | Visuals & Display | Localization & Community |
| :--- | :--- | :--- |
| **`100.00%` Native AOT x86_64**<br>`0.00%` CPU interpretation and `0` interpreted shader draws. | **True Hor+ Widescreen**<br>Expanded `16:9` and `21:9` 3D camera frustums with zero stretched 2D UI. | **New Faithful `EN` + `PT-BR` + `ES` Localization**<br>All `25,159 / 25,159` unique strings translated directly from the Japanese original with consistent terminology and word-wrap. |
| **Delta-Scaled `60 FPS`**<br>Smooth `1.0x` game speed with instant `F3` toggle back to `30 FPS`. | **Context-Aware Single Screen**<br>Auto-adapts between cinema view, field minimap, battle PiP, and Digivice deck. | **`ReCodeUI.ttf` + Dynamic Sprites**<br>Native TrueType font traced from original sheets plus live in-memory atlas rendering. |
| **Optional Companion Launcher**<br>Easy automatic updates and settings via the optional `Digimon Revival` launcher. Everything works without it. | **Optional Modern 3D Models**<br>Swap the original base models for `182` Modern Digimon Models (`83.5%` roster) with `4x` HD textures. | **Online Colosseum & Rooms**<br>Rankings, LAN/internet `nwm::UDS` rooms, Cloud StreetPass, and QR scanning. |

<a id="quick-start"></a>
<p align="center">
  <img src="docs/screenshots/readme_assets/divider_quickstart.png" alt="Install, Controls and Build" width="100%">
</p>

### Quick start (CLI or optional Launcher)

On the [Releases](https://github.com/Tenshimaru/Digimon-Re-Digitize-Re-Code/releases/latest) page, download **`Digimon-Re-Digitize-Re-Code-v1.0.1-win-x64.zip`**. Extract the ZIP and run `Digimon Re-Digitize Re-Code.exe`, then follow the setup prompts to select your decrypted `.3ds`/`.cci`/`.cxi` image. The executable includes the runtime data and localized HD UI textures. The ZIP also contains launcher metadata and legal notices.

If you prefer an optional companion launcher for automatic updates and incremental per-species Modern 3D Models downloads, **`Digimon-Revival-v1.0.0-win-x64.exe`** is available separately on the [official website](https://digimonrevival.com/recode). Everything works standalone from the open-source CLI and repository without it.

Direct CLI flags (skipping the TUI):

```powershell
# Launch with an explicit configuration profile
& ".\port\bin\Digimon Re-Digitize Re-Code.exe" --config ".\port\data\recode_config.json"

# Validate and register your decrypted .3ds ROM (en/pt/es/ja)
& ".\port\bin\Digimon Re-Digitize Re-Code.exe" --install "Digimon World Re-Digitize Decode (Japan).3ds" --lang pt

# Optional: pass a Colosseum QR card and join the online relay room
& ".\port\bin\Digimon Re-Digitize Re-Code.exe" --qr ".\port\data\qr\qr_06_storage_omegamon.png" --room "wss://colosseum.digimonrevival.com/ws/uds"
```

### Finding your saves

Press **Win + R** and open `%LOCALAPPDATA%\Digimon Re-Digitize Re-Code\data`. Re:Code keeps progress here across updates and moves.

- In-game saves are in `user\savedata\00040000000AFC00`. Slots 1, 2 and 3 use `d00.bin`, `d01.bin` and `d02.bin`. Back up the entire `savedata` folder, including the format file.
- Quick saves are in `states\00040000000AFC00`. Press F7 to load the selected slot. F5 writes a quick save.

Re:Code looks for previous saves in the installation's data folder and earlier profile locations. It copies progress without replacing existing files or deleting the originals. If your old installation is elsewhere, close the game, back up both folders and run the updated executable alongside the old `data` folder before starting a new campaign.

If you use `--data <dir>`, that folder holds a separate profile and skips automatic import. Launchers that supply this option manage their own backups. Use the launcher's **Saves** action to find those files.

### Controls & hotkeys

In **Single Screen** with the HUD set to **Auto**, exploration shows the minimap. Activating the Digivice reveals the full touch controls. Press **3** to open the Digivice or tap **L3** to toggle the split view.

| Input | Action |
| :--- | :--- |
| **Right-Click + Drag** | Rotate 3D field camera (smooth analog mouse-look) |
| **`F2`** | Lock / unlock cursor for hands-free 3D mouse-look |
| **Left-Click (PiP / Bottom Screen)** | Touch Digivice / inventory buttons directly |
| **`3` / `4` / `5` / `6` / `7` / `8` / `9`** | Digivice, Items, Praise, Scold, Sleep, Area Map, Submenu Back |
| **Controller `L3` (Tap / Hold + D-Pad, Y, X, B)** | Tap toggles Digivice split; hold `L3` + chord triggers touch actions |
| **`F3`** | Switch gameplay between 60 and 30 FPS. Movies use 30 FPS and restore the selected rate when playback ends. |
| **`F4`** | Cycle single-screen PiP corner |
| **`F6`** | Cycle HUD mode (`Auto` -> `Minimap` -> `PiP` -> `Deck` -> `Hidden`) |
| **`F8`** | Toggle `InteractiveDeck` split |
| **`F9`** | Cycle screen layout (`SingleScreen` -> `LargeTop` -> `SideBySide` -> `Stacked` -> `TopOnly` -> `BottomOnly`) |
| **`F10`** | Cycle Hor+ aspect ratio (`5:3` -> `16:9` -> `21:9`) |
| **`F11`** | Toggle borderless fullscreen |
| **`F5` / `F7`** | Quick-save / Quick-load active state slot |
| **`Tab` (Hold)** | Unthrottled fast-forward |
| **`Esc`** | Open pause, graphics, audio, controller, and save-state overlay |

<sub>Default keyboard bindings (remappable in <code>Esc</code> -&gt; Settings): <code>X</code> = A, <code>Z</code> = B, <code>S</code> = X, <code>A</code> = Y, <code>Q</code> = L, <code>W</code> = R, <code>1</code> = ZL, <code>2</code> = ZR, <code>Enter</code> = Start, <code>Backspace</code> = Select, <code>I/K/J/L</code> = Circle Pad, <code>T/G/F/H</code> = C-Stick, <code>Arrows</code> = D-Pad. XInput/SDL controllers map natively.</sub>

### Building from source

Prerequisites: Rust (`>= 1.95`), LLVM Clang (`clang.exe` + `llvm-rc.exe`), Python `>= 3.11`, and your own decrypted `Digimon World Re-Digitize Decode (Japan).3ds` ROM.

```powershell
# 1. Build standalone port/bin/Digimon Re-Digitize Re-Code.exe directly from source + your ROM
.\scripts\build_standalone.ps1 -RomPath ".\Digimon World Re-Digitize Decode (Japan).3ds"

# 2. Generate the native TrueType UI font (ReCodeUI.ttf) for dynamic UI-font sprites
python -B tools/build_ui_font_ttf.py --rom ".\Digimon World Re-Digitize Decode (Japan).3ds"

# 3. Register your ROM and choose default language (en, pt, es, ja)
.\scripts\install_decode.ps1 -RomPath ".\Digimon World Re-Digitize Decode (Japan).3ds" -Lang en

# 4. Launch directly from CLI
.\scripts\run_decode.ps1 -Lang en -Widescreen 16:9 -Layout single
```

<sub>Optional flags: <code>--tui</code> / <code>--no-tui</code>, <code>--fps &lt;60|30&gt;</code>, <code>--widescreen &lt;off|16:9|21:9&gt;</code>, <code>--layout &lt;single|...&gt;</code>, <code>--button-prompts &lt;auto|3ds|xbox|ps|kb&gt;</code>, <code>--no-subtitles</code>, <code>--vanilla</code> (1:1 original console parity), and <code>--strict-recomp</code> (zero-interpreter verification).</sub>

<p align="center">
  <img src="docs/screenshots/readme_assets/divider_plain.png" alt="Footer divider" width="100%">
</p>

<p align="center">
  <sub><b>Legal Notice:</b> This repository contains no copyrighted game assets, ROM images, or extracted executables. Supply your own legally obtained, decrypted Japanese <code>.3ds</code> image (<code>Digimon World Re-Digitize Decode (Japan).3ds</code>, <code>1,073,741,824</code> bytes, CRC32 <code>eba2ce46</code>). See <a href="THIRD_PARTY_NOTICES.md">THIRD_PARTY_NOTICES.md</a> for open-source component licenses.</sub><br><br>
  <sub><a href="#top">Back to top</a> &nbsp;|&nbsp; <a href="https://digimonrevival.com/recode">Official Page</a> &nbsp;|&nbsp; <a href="https://discord.gg/6qE8mrtNgE">Discord Community</a></sub>
</p>
