//! End-to-end: needs the OEM firmware and the pi32v2 toolchain; skipped when either is missing.

use std::path::{Path, PathBuf};

use jlufw::Firmware;
use jlufw_mods::{build, build_ufw, find_toolchain, Mod, Target};

const FW: &str = "../../../1719889918330_Kronos_Thunder_V006_CC1165W_ota_release_2406261037.ufw";
const MODS: &str = "../../../mods";

fn setup(tag: &str) -> Option<(PathBuf, Target, PathBuf)> {
    let tc = find_toolchain(Path::new("../../../sdk-build/toolchain"));
    if tc.is_none() || !Path::new(FW).exists() {
        eprintln!("SKIPPED: no OEM firmware or toolchain");
        return None;
    }
    let work = std::env::temp_dir().join(format!("jlufw-mods-test-{tag}-{}", std::process::id()));
    let target = Target::load(&Path::new(MODS).join("targets/thunder_v006.txt")).unwrap();
    Some((tc.unwrap(), target, work))
}

fn app(path: &Path) -> Vec<u8> {
    let fw = Firmware::open(path).unwrap();
    fw.file_bytes("app", "app.bin", fw.chipkey()).unwrap()
}

#[test]
fn bundled_mods_build_into_a_valid_ufw() {
    let Some((tc, target, work)) = setup("ok") else { return };
    let mods: Vec<Mod> =
        ["second-timezone", "my-qr"].iter().map(|m| Mod::load(&Path::new(MODS).join(m)).unwrap()).collect();
    std::fs::create_dir_all(&work).unwrap();
    let out = work.join("out.ufw");
    let rep = build_ufw(Path::new(FW), &out, &target, &mods, &["ES".into()], &tc, &work).unwrap();
    assert_eq!((rep.placed.len(), rep.hooks.len()), (2, 2));
    let (oem, new) = (app(Path::new(FW)), app(&out));
    assert_eq!(oem.len(), new.len());
    for (slot, off, old, va) in &rep.hooks {
        assert_eq!(target.slots[slot], (*off, *old));
        assert_eq!(u32::from_le_bytes(new[*off..off + 4].try_into().unwrap()), *va);
    }
    // Everything the OEM image executes is untouched: code precedes the string pool.
    assert_eq!(oem[..0x0B_C000], new[..0x0B_C000]);
    // Mods refuse to go on top of an already modified firmware.
    let e = build_ufw(&out, &work.join("x.ufw"), &target, &mods, &[], &tc, &work).unwrap_err();
    assert!(e.contains("no es el OEM"), "{e}");
    let _ = std::fs::remove_dir_all(&work);
}

#[test]
fn unsafe_mods_are_rejected() {
    let Some((tc, target, work)) = setup("bad") else { return };
    let dir = work.join("m");
    std::fs::create_dir_all(&dir).unwrap();
    let try_mod = |hook: &str, src: &str| {
        std::fs::write(dir.join("mod.txt"), format!("name t\ntarget thunder_v006\nsource m.c\nhook {hook}\n")).unwrap();
        std::fs::write(dir.join("m.c"), format!("#include \"fogg.h\"\n{src}")).unwrap();
        let mut a = app(Path::new(FW));
        build(&mut a, &target, &[Mod::load(&dir).unwrap()], &[], &tc, &work).unwrap_err()
    };
    let e = try_mod("dial_draw f", "static int n; void f(fw_widget_t *w) { n++; }");
    assert!(e.contains("flash"), "{e}");
    let e = try_mod("nope f", "void f(fw_widget_t *w) {}");
    assert!(e.contains("slot desconocido"), "{e}");
    let e = try_mod("dial_draw f", "void g(fw_widget_t *w) {}");
    assert!(e.contains("no define 'f'"), "{e}");
    let e = try_mod("dial_draw f", "void f(fw_widget_t *w) { missing(); }");
    assert!(e.contains("missing"), "{e}");
    let e = try_mod("dial_draw f", "void f(fw_widget_t *w); extern void nope(void); void f(fw_widget_t *w) { nope(); }");
    assert!(e.contains("nope"), "{e}");
    let _ = std::fs::remove_dir_all(&work);
}
