//! What a `.ufw` must pass before it goes to the watch: the watch's own integrity checks
//! (CRC-16 everywhere) plus chip, chip key and model. Same rules as the app's `UfwFile`.

use jlufw::Firmware;

pub const CHIP: &str = "JL701N";
pub const CHIP_KEY: u16 = 0xB165;
/// This model's mark in its device information (built from app.bin at `0x605478C`). The
/// Kronos 2's firmware passes every other check and carries "AM18_KRONOS_2".
pub const THUNDER: &str = "G6_NEW_Kronos_Thunder";

/// Ok(app.bin length) or why not.
pub fn check(raw: &[u8], product: Option<&str>) -> Result<usize, String> {
    if raw.len() < 0x40 + 0x50 {
        return Err("no es un .ufw".into());
    }
    let fw = Firmware::parse(raw.to_vec());
    if !fw.header_crc_ok() {
        return Err("la cabecera está dañada".into());
    }
    if fw.count == 0 || 0x40 + fw.count as usize * 0x50 > raw.len() || !fw.list_crc_ok() {
        return Err("el índice está dañado".into());
    }
    if fw.chip != CHIP {
        return Err(format!("es para el chip {}, no para el {CHIP}", fw.chip));
    }
    if fw.total as usize != raw.len() {
        return Err("el tamaño no coincide con la cabecera".into());
    }
    for e in &fw.entries {
        if e.off as usize + e.len as usize > raw.len() {
            return Err(format!("la parte {} sale del fichero", e.name));
        }
        if jlufw::crc::crc16(&fw.member_data(e, CHIP_KEY), 0) != e.dcrc {
            return Err(format!("la parte {} está dañada", e.name));
        }
    }
    for need in ["flash.bin", "ota.bin"] {
        if fw.entry(need).is_none() {
            return Err(format!("le falta {need}"));
        }
    }
    match fw.detect_app_and_key() {
        Some((_, k)) if k == CHIP_KEY => {}
        Some((_, k)) => return Err(format!("está cifrado con la clave {k:#06x}: es de otro reloj")),
        None => return Err("la zona de la aplicación no se descifra con la clave de este chip".into()),
    }
    let app = fw.file_bytes("app", "app.bin", CHIP_KEY).ok_or("le falta app.bin o está dañado")?;
    let flash = fw.flash_bytes().ok_or("le falta flash.bin")?;
    let (base, _) = fw.detect_app_and_key().unwrap();
    let ok = jlufw::parse_dir(&flash, base, Some(CHIP_KEY))
        .iter()
        .find(|d| d.name == "app.bin" && d.attr == 0x82)
        .is_some_and(|d| jlufw::crc::crc16(&app, 0) == d.dcrc);
    if !ok {
        return Err("el programa (app.bin) está dañado".into());
    }
    if let Some(p) = product.filter(|p| !p.is_empty()) {
        let mut needle = p.as_bytes().to_vec();
        needle.push(0);
        if !app.windows(needle.len()).any(|w| w == needle) {
            return Err(format!("es de otro modelo: no lleva la marca «{p}» de este reloj"));
        }
    }
    Ok(app.len())
}

#[cfg(test)]
mod tests {
    use super::*;

    const DIR: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../..");

    fn file(sub: &str, part: &str) -> Option<Vec<u8>> {
        let d = std::fs::read_dir(format!("{DIR}/{sub}")).ok()?;
        let p = d.flatten().map(|e| e.path()).find(|p| p.to_string_lossy().contains(part) && p.extension().is_some_and(|x| x == "ufw"))?;
        std::fs::read(p).ok()
    }

    #[test]
    fn the_original_passes_and_damage_does_not() {
        let Some(raw) = file("", "Thunder_V006") else { return };
        assert_eq!(check(&raw, Some(THUNDER)), Ok(1_612_596));
        let mut a = raw.clone();
        a[0x3000] ^= 1;
        assert!(check(&a, Some(THUNDER)).unwrap_err().contains("flash.bin"));
        let mut b = raw.clone();
        b[10] ^= 1;
        assert!(check(&b, None).unwrap_err().contains("cabecera"));
    }

    #[test]
    fn another_model_is_refused() {
        let Some(raw) = file("siblings", "KRONOS_2") else { return };
        assert!(check(&raw, None).is_ok());
        assert!(check(&raw, Some(THUNDER)).unwrap_err().contains("otro modelo"));
    }
}
