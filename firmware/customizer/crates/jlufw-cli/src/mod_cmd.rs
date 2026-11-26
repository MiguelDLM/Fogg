//! `jlufw mod …`: compile C mods and inject them into an OEM firmware.

use std::path::{Path, PathBuf};

use jlufw_mods::{build_ufw, find_toolchain, list_mods, Mod, Target};

use crate::{fail, usage};

/// Default locations, so the command works from the repo root, `firmware/` or `customizer/`.
fn locate(opt: Option<&str>, rel: &str, what: &str) -> PathBuf {
    if let Some(o) = opt {
        return o.into();
    }
    ["firmware", ".", "..", "../.."]
        .iter()
        .map(|b| Path::new(b).join(rel))
        .find(|p| p.is_dir())
        .unwrap_or_else(|| fail(format!("{rel} not found; pass {what}")))
}

pub fn run(args: &[String]) {
    let (mut pos, mut sets, mut mods_dir, mut tc, mut keep) = (vec![], vec![], None, None, "EN,ES");
    let mut it = args.iter().map(String::as_str);
    while let Some(a) = it.next() {
        let mut val = || it.next().unwrap_or_else(|| usage());
        match a {
            "--set" => sets.push(val().split_once('=').unwrap_or_else(|| usage())),
            "--mods" => mods_dir = Some(val()),
            "--toolchain" => tc = Some(val()),
            "--keep" => keep = val(),
            _ => pos.push(a),
        }
    }
    let root = locate(mods_dir, "mods", "--mods DIR");
    match pos[..] {
        ["list"] => list(&root),
        ["build", ufw, out, ref names @ ..] if !names.is_empty() => {
            let mut mods: Vec<Mod> = names
                .iter()
                .map(|n| Mod::load(&root.join(n)).unwrap_or_else(|e| fail(e)))
                .collect();
            for (k, v) in sets {
                let hits = mods.iter_mut().filter_map(|m| m.set(k, v).ok()).count();
                if hits == 0 {
                    fail(format!("no selected mod has an option '{k}'"));
                }
            }
            let target = Target::load(&root.join(format!("targets/{}.txt", mods[0].target)))
                .unwrap_or_else(|e| fail(e));
            let hint = locate(tc, "sdk-build/toolchain", "--toolchain DIR");
            let tc = find_toolchain(&hint).unwrap_or_else(|| {
                fail(format!("no pi32v2 toolchain under {}; run sdk-build/setup-toolchain.sh", hint.display()))
            });
            let keep: Vec<String> = keep.split(',').map(|s| s.trim().to_string()).collect();
            let work = std::env::temp_dir().join(format!("jlufw-mod-{}", std::process::id()));
            let r = build_ufw(Path::new(ufw), Path::new(out), &target, &mods, &keep, &tc, &work);
            let _ = std::fs::remove_dir_all(&work);
            let r = r.unwrap_or_else(|e| fail(e));
            print!("{}", r.log);
            println!(
                "languages kept: {}; freed {} B in {} strings ({} kept for safety), largest cave {} B",
                keep.join(" "), r.trim.bytes_freed, r.trim.strings_freed, r.trim.kept_for_safety,
                r.trim.caves.first().map_or(0, |c| c.len)
            );
            for (n, off, len) in &r.placed {
                println!("  {n}: {len} B at app.bin+{off:#x}");
            }
            for (slot, off, old, new) in &r.hooks {
                println!("  hook {slot} @ {off:#x}: {old:#010x} -> {new:#010x}");
            }
            println!("wrote {out}; all CRCs verified. NOT tested on hardware: have a recovery path before flashing.");
        }
        _ => usage(),
    }
}

fn list(root: &Path) {
    for m in list_mods(root) {
        match m {
            Err(e) => println!("! {e}"),
            Ok(m) => {
                let dir = m.dir.file_name().unwrap_or_default().to_string_lossy();
                println!("{dir}: {} ({})", m.name, m.target);
                for (k, v) in m.defines.iter().chain(&m.qrs) {
                    println!("    {k} = {v}");
                }
            }
        }
    }
}
