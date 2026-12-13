# Fonts for dials

Every font here is under the SIL Open Font License 1.1 (full text in `DSEG-OFL.txt`; Barlow ships its own copy, `Barlow-OFL.txt`). The OFL lets
them be bundled and rendered into dial images. Fonts installed on your own machine may not allow
this, so add the font file here before a dial uses it.

| File | Use | Source | Copyright |
|---|---|---|---|
| `DSEG7Classic-BoldItalic.ttf` | 7-segment digits. `8` lights every segment, for "ghost" cells. | [keshikan/DSEG](https://github.com/keshikan/DSEG) v0.46 | 2017 keshikan, Reserved Font Name "DSEG" |
| `DSEG14Classic-BoldItalic.ttf` | 14-segment letters (month and weekday names). `~` lights every segment, `!` is a blank cell. | same | same |
| `DSEG7Classic-Bold.ttf` | Upright 7-segment digits (Doctor Who dial) | same | same |
| `DSEG14Classic-Bold.ttf` | Upright 14-segment letters | same | same |
| `Barlow-Black.ttf`, `Barlow-Bold.ttf`, `BarlowSemiCondensed-Bold.ttf`, `BarlowSemiCondensed-ExtraBold.ttf` | Condensed bold sans for dates and numbers (Tour Vehicle, Restricted Area) | [google/fonts `ofl/barlow*`](https://github.com/google/fonts/tree/main/ofl) | 2017 The Barlow Project Authors (`Barlow-OFL.txt`) |
| `Lato-Regular.ttf` | Round sans (Sentinel) | Debian `fonts-lato` | 2010-2011 Łukasz Dziedzic (OFL 1.1, text in `DSEG-OFL.txt`) |
| `Montserrat-Regular.ttf` | Geometric sans for the time, date and values (Kame Moon) | Google Fonts `montserrat` v14, latin subset | 2011 The Montserrat Project Authors (OFL 1.1, text in `DSEG-OFL.txt`) |
| `NotoSans-Bold.ttf` | Plain printed numbers and labels | [Noto](https://github.com/notofonts) (Debian `fonts-noto-core`) | 2010-2020 Google LLC |

DSEG ships more variants (Classic and Modern, regular or bold, italic or upright, MINI). Take a
new one from the same release and add it to the table above.
