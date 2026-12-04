# 11 — Compatibility Matrix (2026-12-04)

Which watches can use Fogg mods, store apps and custom dials. Rule for mods and apps: **no `.ufw` published on the manufacturer's server means no patch is possible, so the watch is incompatible.** Dials need a finer look: the firmware, not just the screen, decides.

Evidence tags as in `AGENTS.md`. Everything here is offline (disassembly, emulator); **only the Thunder has been tried on hardware.**

## 1. Method and coverage

- **Server:** `POST api.iot-solution.net/kotlinweb/ble_firmware/list_no_verify` lists 3,230 models. For the 481 whose `flag` or name matches the families of this project (Kronos, G6, STF, F18/F25, AM01/AM18, R16, AC15K, Aura…), `ble_firmware_version/list` was queried (2026-12-04). **75 have a published firmware.**
- A full scan of the other ~2,750 models was attempted (6 parallel requests) and the server stopped answering (empty replies, HTTP 000) after about 290 queries, so it **was not completed**. Retry slowly (1 request/s) before relying on the count. The other ~2,750 models were **not queried**: the table is a lower bound, not the whole catalogue. A full scan is about 3,000 read-only requests.
- 27 of the 75 firmwares (all JL701N, 2022–26) were downloaded earlier and analysed locally. The rest are marked *not analysed*.
- 3 of the 75 are not JieLi `.ufw` files (`F3CNewHr1662` `.bin`, `SF04_AURAFIT_V2` `.zip`, `AI_Note` `.rbl`): no JieLi patch applies.
- The filter missed some families: querying the Kronos Trek's seven server entries by hand (`R23_K_T_Black`, `R23_K_T_Black_NEW`, `R23_K_T_Pink`, `R23_K_T_Pink_N`, `R23_K_T_Pink_N_V4`, `KRONOS_TREK_SQUARE`, `SF04_TERK2`/Trek 2) found none with a version, an upgrade package, a UI pack or a font — none is in the 75. Its board code (`R23_`/`SF04_`) is unrelated to the Thunder's `G6_`, so "same generation as the Thunder" is unconfirmed; other `R23_`-style flags not in the original filter may be missing the same way.

## 2. Mods and store apps

| Class | Meaning | Models |
|---|---|---|
| **Supported** `[H]` | Fogg patch built and run on the watch | Kronos Thunder `G6_NEW_Kronos_Thunder` 0.0.6 |
| **Candidate** | `.ufw` published, 2024 JL701N (PSRAM heap, `.data` `0x148040`): per-model target needed | Quantum, Element mini, `JL04_G6_NEW`, MWELL, KSIX, SmartX (closest to Thunder) |
| **Candidate, hard** | 2025–26 G6 group: other OTA loader, other drivers (`NV3002C`, `STK8336`, `VC9213A`) | DAM, FOXBOX ZEON, `G6_NEW_3` V6/V7, IT-070, Ultimate OB06 |
| **mem-read only** `[E]` | 2022–23 JL701N: other RAM map, no PSRAM heap, so no app memory | X4, STF/Evolution/Optimum, Prime, Ultimate |
| **Incompatible** | No JieLi JL701N `.ufw`: other chip (`AC15K_*` = AC707N) or other package type | AC15K models, F3C, G12, AuraNote |
| **Incompatible (no firmware)** | Not in the server's firmware list | e.g. AuraFit Explorer (`G6_AURAFIT_EXPLORER`, `_NEW`) |
| **Unknown** | `.ufw` exists but was not downloaded | see table |

- `mem-read` boots in `jlufw-emu` on all 14 JL701N firmwares of 2022–24 `[E]`; on the G6 siblings the functions and the `io_read` slot resolve (`port.py`, 2026-12-04) but the built mod is **not yet boot-tested per model** (doc 10).
- A patch is bound to the OEM SHA-256, so even a "Candidate" has no usable patch until its own target, emulator tests and an owner on hardware exist.
- Flashing one model's firmware on another is unsafe: reset pin `PB08` (Thunder) vs `PB01` (all other G6), different panels/sensors, different UI pack layout (doc 10).

## 3. Dials: what actually decides compatibility

A dial `.bin` (HK89, doc `docs/protocols/05`) carries its own images and absolute `x, y, w, h`. Whether it works depends on:

1. **Screen size** — a 466×466 dial on another panel is clipped or off-centre.
2. **The custom-dial loader** — `dial_bin_load_header` reads a 4-byte header and a table of 20-byte elements. On the Thunder it accepts the dial only if `header[3] <= 2` and `header[2] < 25` (doc 03 §3).
3. **Element semantics** — 41 element types, weather frames, animation period, weekday order. Verified only on the Thunder.
4. **Slot size** — 983,040 B on the Thunder; **not measured on any other model.**

### What was measured across 27 firmwares `[L]`

The loader was found in each `app.bin` by its instruction shape (`r1 < 25`, `r0 > 2`, `r2 = r1 * 0x14`); the Thunder function does not carry over by call-graph matching, so this is a pattern search.

| Finding | Result |
|---|---|
| Loader with the **same checks** (`<=2`, `<25`, 20 B elements) | **20 of 27**: Thunder, Quantum, Element mini, all 13 G6-family files, Ultimate V011/V012, STF BID V011 |
| Loader **not found** by that pattern | 7 of 27: Prime, STF V006, STF BID V008, Ultimate V008/V009, X4 V007/V008, STF V007 (older code, loader shape differs or is inlined) |
| **Slot address differs per model** | `0x4A4000` Thunder, `JL04_G6_NEW` V022/V024, FOXBOX ZEON, `G6_NEW_3` V6; `0x4BB000` KSIX; `0x4B3000` SmartX; `0x4CE000` MWELL; `0x4A7000` DAM; `0x4AC000` `G6_NEW_3` V7 and Ultimate OB06; `0x498000` IT-070; `0x58D000` Quantum; `0x3B3000` Element mini; `0x383000` Ultimate V011/V012; `0x435000` STF BID V011 |
| Screen (most frequent size constant, a heuristic) | 466 dominates (41–58 uses) in Thunder, Quantum and **all G6-family files**; Element mini 390×450; Ultimate 368×448; STF 412×412; X4/Prime unclear |

Consequences:

- **The phone does not need the slot address** (the firmware chooses it on `0701`), so it is not a blocker for a plain dial. It **is** one for anything that writes the slot directly (a multi-dial store, Doom) and for the slot capacity.
- **Same screen + same loader checks** (Thunder, Quantum, the G6 family): a Thunder dial is *probably* accepted. "Probably" because items 3 and 4 above are unverified, and the 2025–26 G6 group uses another panel driver (`NV3002C`) whose resolution was not confirmed (the 466 constant is still dominant).
- **Different screen** (Element mini 390×450, Ultimate 368×448, STF 412²): the dial must be re-rendered for that size; the designer needs a per-model canvas.
- **Loader not found** (7 firmwares): unknown; do not send dials until the loader is located.

## 4. Per-model table (75 models with a published firmware)

Dials column: *Probable* = same screen and same loader checks, not tried. *Reference* = verified on hardware.

| ID | Model (`bleName`) | `flag` | Published versions | Generation | Screen | Dial slot | Mods / apps | Dials |
|---|---|---|---|---|---|---|---|---|
| 1429 | G6 | JL04_G6_NEW | 0.2.4, 0.2.2 | 2024 G6 | 466x466 | 0x4A4000 (= Thunder) | Candidate (closest to Thunder) | Probable [L] |
| 1678 | Kronos Quantum | AM18_KRONOS_2 | 0.0.6 | 2024 | 466x466 | 0x58D000 | Candidate: mem-read draft [E]; no Fogg patch | Probable [L] |
| 1727 | Kronos Thunder | G6_NEW_Kronos_Thunder | 0.0.6 | 2024 G6 | 466x466 | 0x4A4000 | **Supported** [H] | Reference [H] |
| 1734 | Kronos Element mini | A9mini_KE_mini | 0.0.5 | 2024 | 390x450 | 0x3B3000 | Candidate: mem-read draft [E] | Re-render at 390x450 [L] |
| 1940 | mWellPRESTIGESPORT | JL04_G6_MWELL | 0.0.6 | 2024 G6 | 466x466 | 0x4CE000 | Candidate | Probable [L] |
| 1977 | KSIX EXPLORER | G6_KSIX_EXPLORER | 0.0.2, 0.0.2 | 2024 G6 | 466x466 | 0x4BB000 | Candidate (first port target) | Probable [L] |
| 2069 | SmartX G1 | G6_SMARTX_GI | 0.0.2 | 2024 G6 | 466x466 | 0x4B3000 | Candidate (first port target) | Probable [L] |
| 2462 | Dekkin Active Motion | JL04_G6_NEW_DAM | 0.1.1 | 2025-26 G6 | 466x466 | 0x4A7000 | Candidate, hard (other loader/drivers) | Probable, check panel [L] |
| 3060 | IT-070 | G6_NEW_IT070 | 0.0.4 | 2025-26 G6 | 466x466 | 0x498000 | Candidate, hard | Probable, check panel [L] |
| 3125 | G6 | G6_NEW_3_V6 | 5.1.0 | 2025-26 G6 | 466x466 | 0x4A4000 | Candidate, hard | Probable, check panel [L] |
| 3199 | FOXBOX | ZEON | G6_NEW_FOXBOX_ZEON | 0.0.7, 0.0.5 | 2025-26 G6 | 466x466 | 0x4A4000 | Candidate, hard | Probable, check panel [L] |
| 3275 | G6 | G6_NEW_3_V7 | 7.1.4, 7.1.3 | 2025-26 G6 | 466x466 | 0x4AC000 | Candidate, hard | Probable, check panel [L] |
| 3492 | Ultimate OB06 | G6_NEW_Ultimate_OB06 | 0.0.4 | 2025-26 G6 | 466x466 | 0x4AC000 | Candidate, hard | Probable, check panel [L] |
| 325 | Kronos X4 | SmartWatch_F18_KRonos_X4 | 0.0.8, 0.0.7 | 2022-23 | n/d | not found | mem-read only [E]; no PSRAM heap -> no apps | Unknown: header check not found [L] |
| 432 | KRONOS ULTIMATE | AM01S_KRONOS_ULTIMATE | 0.1.2, 0.1.1, 0.0.9, 0.0.8 | 2022-23 | ~368x448 (heuristic) | 0x383000 (V011/V012); not found V008/V009 | mem-read only [E] | Different screen; check present on V011/V012 [L] |
| 437 | KRONOS OPTIMUM | F18_STF | 0.0.7 | 2022-23 | n/d | not found | mem-read only [E] | Unknown: header check not found [L] |
| 445 | KRONOS EVOLUTION | SmartWatch_STF | 0.0.8, 0.0.6 | 2022-23 | ~412x412 (heuristic) | not found (V006/V008) | mem-read only [E] | Unknown: header check not found [L] |
| 482 | KRONOS PRIME | F25_KRONOS_PRIME | 0.0.5 | 2022-23 | n/d | not found | mem-read only [E] | Unknown: header check not found [L] |
| 533 | KRONOS EVOLUTION | SmartWatch_STF_BID_0623 | 0.1.1 | 2022-23 | ~412x412 (heuristic) | 0x435000 | mem-read only [E] | Different screen; check present [L] |
| 3435 | P WATCH | AC15K_P2_Aurafit | 0.0.8 | AC707N (other chip) | - | - | **Incompatible** (other chip) | Not analysed |
| 3704 | Kronos Odyssey | AC15K_P1_Kronos_Odyssey | 0.0.4 | AC707N (other chip) | - | - | **Incompatible** (other chip) | Not analysed |
| 3761 | Kronos Grand | AC15K_P4_Kronos_Grand | 1.0.2 | AC707N (other chip) | - | - | **Incompatible** (other chip) | Not analysed |
| 3794 | ALTSWAT1BLK | AC15K_P3_ALTSWAT1BLK | 0.0.4 | AC707N (other chip) | - | - | **Incompatible** (other chip) | Not analysed |
| 3801 | MAREA 49 | AC15K_P3_NEW_MAREA | 0.0.3 | AC707N (other chip) | - | - | **Incompatible** (other chip) | Not analysed |
| 3822 | RIRO WATCH W11 | AC15K_P8A_RIRO_WATCH_W11 | 0.1.0 | AC707N (other chip) | - | - | **Incompatible** (other chip) | Not analysed |
| 3866 | KRONOS ION PINK | AC15K_P8_KRONOS_ION_PINK | 0.0.9 | AC707N (other chip) | - | - | **Incompatible** (other chip) | Not analysed |
| 3867 | KRONOS ION BLACK | AC15K_P8_KRONOS_ION_BLACK | 0.0.8 | AC707N (other chip) | - | - | **Incompatible** (other chip) | Not analysed |
| 38 | F3C | F3CNewHr1662 | 0.0.3 | not JieLi .ufw (bin) | - | - | **Incompatible** (no .ufw) | Not analysed |
| 331 | MetaNebulas | AM01J_MetaNebulas | 0.0.9 | .ufw not downloaded | ? | ? | Unknown (not analysed) | Unknown |
| 348 | AM01J | AM01J | 0.1.8 | .ufw not downloaded | ? | ? | Unknown (not analysed) | Unknown |
| 370 | ProWatch-M18 | AM01J_ProWatch | 0.1.3, 0.0.8, 0.0.6 | .ufw not downloaded | ? | ? | Unknown (not analysed) | Unknown |
| 399 | SEEKEN GRAVITY N | F18_GRAVITY | 0.0.2 | .ufw not downloaded | ? | ? | Unknown (not analysed) | Unknown |
| 401 | HK27 | AM01J_HK27 | 0.1.7, 0.0.9, 0.0.7 | .ufw not downloaded | ? | ? | Unknown (not analysed) | Unknown |
| 428 | alt GOAT_ Phone | AM01S_ALT_GOAT | 0.1.5, 0.0.4 | .ufw not downloaded | ? | ? | Unknown (not analysed) | Unknown |
| 457 | myPhone Watch LS | F18_myPhone_Watch_LS | 0.1.3, 0.1.2, 0.1.1, 0.0.8 | .ufw not downloaded | ? | ? | Unknown (not analysed) | Unknown |
| 484 | GRC_CLASSIC | AM01J_GRC_CLASSIC | 0.0.7 | .ufw not downloaded | ? | ? | Unknown (not analysed) | Unknown |
| 505 | HK26 | AM01J_HK26<>HK26 | 0.0.7 | .ufw not downloaded | ? | ? | Unknown (not analysed) | Unknown |
| 511 | beatXP Unbound Neo | AM01S_BEAT_2D | 0.1.1, 0.0.8, 0.0.5 | .ufw not downloaded | ? | ? | Unknown (not analysed) | Unknown |
| 530 | X-Level X-WearSmart | F25_X_LEVEL | 0.0.8 | .ufw not downloaded | ? | ? | Unknown (not analysed) | Unknown |
| 540 | DSMART R16 | R16_Daniel_Klein | 0.0.4 | .ufw not downloaded | ? | ? | Unknown (not analysed) | Unknown |
| 630 | SSW002 | AM18_SSW002 | 0.0.2 | .ufw not downloaded | ? | ? | Unknown (not analysed) | Unknown |
| 636 | AM18 | AM18 | 0.1.1 | .ufw not downloaded | ? | ? | Unknown (not analysed) | Unknown |
| 678 | beatXP Marv Aura | F28_Marv_Aura | 0.0.9 | .ufw not downloaded | ? | ? | Unknown (not analysed) | Unknown |
| 696 | BeatXP Marv Ultra | F25_Marv_Ultra | 0.0.7, 0.0.5 | .ufw not downloaded | ? | ? | Unknown (not analysed) | Unknown |
| 1254 | BC-1 | SmartWatch_R16_BC | 0.1.0, 0.0.9, 0.0.8, 0.0.7, 0.0.6 | .ufw not downloaded | ? | ? | Unknown (not analysed) | Unknown |
| 1286 | TOP-HAINO TOP-6 | AM18_TOP_HAINO_6_105 | 0.1.2 | .ufw not downloaded | ? | ? | Unknown (not analysed) | Unknown |
| 1320 | Forever R16 | SmartWatch_R16_For | 0.0.4 | .ufw not downloaded | ? | ? | Unknown (not analysed) | Unknown |
| 1332 | G5 | AM18_NEW_G5 | 0.1.6, 0.1.5, 0.1.4, 0.1.3, 0.1.2, 0.1.1, 0.0.9, 0.0.8, 0.0.6 | .ufw not downloaded | ? | ? | Unknown (not analysed) | Unknown |
| 1491 | T-ULTRA | F25_T_ULTRA | 0.0.7 | .ufw not downloaded | ? | ? | Unknown (not analysed) | Unknown |
| 1573 | Grand 2 SW-710 | R16_GRAND | 0.2.1, 0.1.8, 0.1.2, 0.1.1, 0.0.8, 0.0.7, 0.0.6 | .ufw not downloaded | ? | ? | Unknown (not analysed) | Unknown |
| 1594 | Aventador V12 GT | AM13_AM18_AVENTADOR | 0.0.7 | .ufw not downloaded | ? | ? | Unknown (not analysed) | Unknown |
| 1600 | CGWatch Force | AM18P_CG | 1.0.3, 0.1.5, 0.1.2, 0.0.9, 0.0.6 | .ufw not downloaded | ? | ? | Unknown (not analysed) | Unknown |
| 1890 | Parlent | HK39_R16_Parlent | 0.0.9 | .ufw not downloaded | ? | ? | Unknown (not analysed) | Unknown |
| 1978 | AF25 | AM25_AF25 | 0.1.0 | .ufw not downloaded | ? | ? | Unknown (not analysed) | Unknown |
| 2086 | SmartX 10MAX | A9MINI_AM28_A10Pro | 0.1.0, 0.0.9 | .ufw not downloaded | ? | ? | Unknown (not analysed) | Unknown |
| 2170 | A10PRO | AM28_A10Pro_AURAFIT | 0.0.7, 0.0.6 | .ufw not downloaded | ? | ? | Unknown (not analysed) | Unknown |
| 2295 | MS2001 | AM25_AF25_MS | 0.1.6 | .ufw not downloaded | ? | ? | Unknown (not analysed) | Unknown |
| 2459 | CGWatch Force | AM18P_CG_NEW | 1.0.5, 1.0.3 | .ufw not downloaded | ? | ? | Unknown (not analysed) | Unknown |
| 2612 | X6 | SmartWatch_X6_Aurafit | 0.2.5, 0.2.0 | .ufw not downloaded | ? | ? | Unknown (not analysed) | Unknown |
| 2613 | FTXA10PRO | A9MINI_AM28_FTXA10Pro | 0.0.4 | .ufw not downloaded | ? | ? | Unknown (not analysed) | Unknown |
| 2712 | G12 | SF04_AURAFIT_V2 | 0.0.5 | not JieLi .ufw (zip) | - | - | **Incompatible** (no .ufw) | Not analysed |
| 2974 | A10Tmini | JL09_AURAFIT_V2 | 2.0.5 | .ufw not downloaded | ? | ? | Unknown (not analysed) | Unknown |
| 2975 | A10PRO | A10Pro_AURA_V3 | 2.0.4 | .ufw not downloaded | ? | ? | Unknown (not analysed) | Unknown |
| 3209 | C61 | R16_C61_NEW_V2 | 2.1.0 | .ufw not downloaded | ? | ? | Unknown (not analysed) | Unknown |
| 3258 | UB6 Mini | UB6Mini_Aurafit | 0.1.0 | .ufw not downloaded | ? | ? | Unknown (not analysed) | Unknown |
| 3276 | AM28 | AM18P_AM28_AURAFIT_V4 | 4.0.7 | .ufw not downloaded | ? | ? | Unknown (not analysed) | Unknown |
| 3285 | UB6 Pro | UB6Pro_Aurafit | 0.0.8 | .ufw not downloaded | ? | ? | Unknown (not analysed) | Unknown |
| 3379 | TSCO-TSW9promax | A10Pro_AURAFIT_TSCO | 0.0.8 | .ufw not downloaded | ? | ? | Unknown (not analysed) | Unknown |
| 3402 | AM18 | JL13_AM18_AM18_WA | 6.0.6 | .ufw not downloaded | ? | ? | Unknown (not analysed) | Unknown |
| 3561 | DOM 6 | AM18P_DOM_6 | 1.0.6 | .ufw not downloaded | ? | ? | Unknown (not analysed) | Unknown |
| 3563 | AM28 | AM18P_AM28_AURAFIT_V5_WA | 6.0.5 | .ufw not downloaded | ? | ? | Unknown (not analysed) | Unknown |
| 3910 | AuraNote-N1 | AI_Note | 3.0.3, 1.9.1 | not JieLi .ufw (rbl) | - | - | **Incompatible** (no .ufw) | Not analysed |
| 3911 | aigo G60 | AC05W_C033_G60_V3 | 3.0.4 | .ufw not downloaded | ? | ? | Unknown (not analysed) | Unknown |
| 4001 | AM12-Talk | AM22_SMARTX_Aurafit | 0.0.8 | .ufw not downloaded | ? | ? | Unknown (not analysed) | Unknown |
| 4123 | T-ULTRA | F25_T_ULTRA_V1 | 1.0.2 | .ufw not downloaded | ? | ? | Unknown (not analysed) | Unknown |

## 5. Gaps (not measured)

- Slot size and element limit on every model but the Thunder.
- Element-type semantics on every model but the Thunder (the custom-dial draw function was not compared).
- Exact panel resolution of the 2025–26 G6 group and of the 2022–23 models (size constants are a heuristic).
- The 45 *Unknown* models: `.ufw` not downloaded, chip not checked. Prefix `AC15K_` is taken as AC707N; only Grand, Odyssey and Ion were disassembled (doc 10).
- The ~2,750 models whose firmware list was not queried.
- Nothing except the Thunder has run on a real watch.

## 6. Next steps (in order of value)

1. Download and classify the 45 unknown `.ufw` files (chip, generation, screen).
2. Locate the dial loader in the 7 firmwares where the pattern failed.
3. Boot-test `mem-read` per G6 model in `jlufw-emu` (doc 10, universal recipe).
4. Ask an owner of a KSIX / SmartX to dump their flash with `mem-read`, then measure the slot size and test a Thunder dial.
