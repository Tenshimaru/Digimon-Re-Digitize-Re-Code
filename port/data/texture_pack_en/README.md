# Digimon Re:Digitize Re:Code: 15-Texture 4x HD Pack (2D UI + 3D World)

This directory mirrors the verified `15`-texture `4x` HD English pack (`9` 2D UI sprites and cards + `6` 3D world signboards and multi-sign architectural atlases) installed in `port/data/mods/00040000000AFC00/textures/en/` (alongside the matching `15`-texture Brazilian Portuguese pack in `textures/pt/` and controller button-prompt layers in `prompts_kb/`, `prompts_ps/`, and `prompts_xbox/`).

Passing `--vanilla` (`DECODE_VANILLA=1`) automatically bypasses texture packs in the `Re:Code` runtime so 1:1 original Japanese console regression runs require no file moves.

## Reusable Multilingual Pipeline (`EN` / `PT-BR` / `ES`)

All invariant-locked `text-localization` prompts, UV crop/letterbox geometries, alpha-extraction modes, and canonical Japanese Digimon Reference Book translations for **English (`en`)**, **Brazilian Portuguese (`pt`)**, and **Spanish (`es`)** are stored in `port/data/textures/localization_prompts.json` and driven by `tools/localize_textures.py`:

```bash
# List all 15 registered 2D UI and 3D world textures for en, pt, or es
python -B tools/localize_textures.py list --lang pt
python -B tools/localize_textures.py list --lang es

# Render the invariant-locked prompt for any texture in en, pt, or es
python -B tools/localize_textures.py render-prompt --id 33_battle_hud --lang pt
python -B tools/localize_textures.py render-prompt --id 56_city_arch --lang es

# Prepare aspect-locked 16:9 / 1:1 input plates + prompt files for PT-BR or ES
python -B tools/localize_textures.py prep --dump-dir <dumped_1x_dir> --out-dir <prep_dir> --lang pt

# Post-process raw generated PNGs into 4x UV/alpha-safe game textures
python -B tools/localize_textures.py postprocess --dump-dir <dumped_1x_dir> --raw-dir <raw_dir> --out-dir <pack_textures_dir>
```

## Included 15 Textures (`00040000000AFC00/textures/`)

| ID | Category | File | Native -> 4x | Localized Content (`EN`) |
| :--- | :--- | :--- | :--- | :--- |
| `33_battle_hud` | `2D UI` | `tex1_512x256_7F15E9A7803274F4_0_mip0.png` | `512x256 -> 2048x1024` | 17 tactical/element icons (`ITEMS`, `RUN`, `FREE`, `ALL OUT`, `STEADY`, `EVADE`, `DEFEND`, `FOCUS`, `MOVE`, `SKILL` x8) + 3 cards (`SPECIAL`, `SUMMON`, `GOSPEL CORE`) |
| `140_digivice_labels` | `2D UI` | `tex1_256x64_89B523326483925F_5_mip0.png` | `256x64 -> 1024x256` | `SKILL`, `ACCESSORY`, `DIGIMEMORY`, `DIGIMON`, `TAMER`, `MAIL`, `MAP`, `LIBRARY`, `SYSTEM` |
| `77_caution` | `2D UI` | `tex1_512x256_E668C38615E475C1_1_mip0.png` | `512x256 -> 2048x1024` | Boot `CAUTION` header + 6-line English legal notice |
| `161_title_subtitle` | `2D UI` | `tex1_512x128_E15F5454B4FDE1F8_0_mip0.png` | `512x128 -> 2048x512` | `RE:DIGITIZE DECODE` red micro-subtitle |
| `166_title_copyright` | `2D UI` | `tex1_512x32_8630CD78AF609AD4_4_mip0.png` | `512x32 -> 2048x128` | `©Akiyoshi Hongo, Toei Animation, TV Asahi, Dentsu  ©2013 NBGI` |
| `137_digivice_active` | `2D UI` | `tex1_256x32_1086116786E14E01_0_mip0.png` | `256x32 -> 1024x128` | `DIGIVICE ACTIVE` glowing cyan status banner |
| `73_attack_gauge` | `2D UI` | `tex1_512x256_53EAA40D587AFF12_0_mip0.png` | `512x256 -> 2048x1024` | `ATTACK GAUGE` + `SUCCESS ZONE` battle popup card |
| `75_defense_gauge` | `2D UI` | `tex1_512x256_70AE1F6C26194A23_0_mip0.png` | `512x256 -> 2048x1024` | `DEFENSE GAUGE` + `SUCCESS ZONE` battle popup card |
| `77b_battle_cmd_tutorial` | `2D UI` | `tex1_512x256_D15FBC53DFE3CA08_0_mip0.png` | `512x256 -> 2048x1024` | `COMMAND`, `X CAMERA`, `SPECIAL`, `FREE`, `ITEMS`, `RUN`, footer caption |
| `56_city_arch` | `3D World` | `tex1_128x64_A09D6A7AD569FF4C_12_mip0.png` | `128x64 -> 512x256` | 4-plaque wooden entrance arch (`C \| I \| T \| Y`; `V \| I \| L \| A` in PT; `H \| O \| L \| A` in ES) |
| `108_elder` | `3D World` | `tex1_128x64_17E7B4FCB5081764_12_mip0.png` | `128x64 -> 512x256` | Jijimon's House sumi-ink wooden signboard (`ELDER`) |
| `107_depot` | `3D World` | `tex1_128x128_A76C18FDB3F5467E_12_mip0.png` | `128x128 -> 512x512` | File City warehouse exterior wall stencil (`DEPOT`) |
| `03_shop_signs_1` | `3D World` | `tex1_128x128_0E6583D581A123D8_13_mip0.png` | `128x128 -> 512x512` | File City shop signs #1 (`CLOSED`, `PINE CO.`, `ANNEX`, `METTA`, `SWEET YAM`, `NARA CAFE`, `56 MUSIC`) |
| `09_market_signs_2` | `3D World` | `tex1_128x128_8EECC198678657F8_13_mip0.png` | `128x128 -> 512x512` | File City market signs #2 (`FRESH FISH`, `FISH`, `SEAFOOD`, `FRESH`, `GRILL`, `MARKET`; Digimoji preserved) |
| `13_alley_signs_3` | `3D World` | `tex1_128x128_EEB0697A2D60596C_13_mip0.png` | `128x128 -> 512x512` | File City alley banners #3 (`GATE`, `GOODS`, `BOOKS`, `STAR☆`, `NEPON S`; `Yasya` preserved) |
