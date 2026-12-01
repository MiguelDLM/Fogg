//! Reclaim code space by dropping UI languages.
//!
//! `app.bin` fills its flash slot completely, but ~160 KB of it are translations. Every UI text is
//! an 18-entry table of pointers to UTF-16LE strings; dropping a language means pointing its
//! entries at the English string, which leaves the old strings unreferenced.

use std::collections::{BTreeMap, BTreeSet};

use jlufw::fw_ui::{va_to_off, APP_CODE_BASE, LANG_COUNT};

/// Where the string pool and its tables live (file offsets) in the Thunder V006.
const POOL: std::ops::Range<usize> = 0x0B_C000..0x0E_E000;
const TABLES: std::ops::Range<usize> = 0x0B_C000..0x0F_E000;

/// Where one firmware keeps its UI strings and their 18-language tables (file offsets in `app.bin`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Pool {
    pub strings: std::ops::Range<usize>,
    pub tables: std::ops::Range<usize>,
}

impl Default for Pool {
    /// The Kronos Thunder V006.
    fn default() -> Pool {
        Pool { strings: POOL, tables: TABLES }
    }
}

/// Short codes, in table order. Index 0 (English) is the fallback and is never dropped.
pub const LANG_CODES: [&str; LANG_COUNT] = [
    "EN", "RU", "ES", "JP", "DE", "FR", "IT", "PT", "PL", "TR", "NL", "EL", "CS", "AR", "TH", "VI",
    "ID", "ZH",
];

/// A free, 4-byte-aligned byte range of `app.bin`.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Cave {
    pub off: usize,
    pub len: usize,
}

#[derive(Clone, Debug, Default)]
pub struct TrimReport {
    pub tables: usize,
    pub strings_freed: usize,
    pub bytes_freed: usize,
    /// Strings kept because something else in the image may reference them.
    pub kept_for_safety: usize,
    /// Largest first.
    pub caves: Vec<Cave>,
}

fn u32le(b: &[u8], o: usize) -> u32 {
    u32::from_le_bytes([b[o], b[o + 1], b[o + 2], b[o + 3]])
}

/// End offset (past the NUL) of the UTF-16LE string at `o`, if it looks like one.
fn utf16_end(app: &[u8], o: usize) -> Option<usize> {
    if o % 2 != 0 {
        return None;
    }
    let mut e = o;
    loop {
        let u = u16::from_le_bytes([*app.get(e)?, *app.get(e + 1)?]);
        match u {
            0 => return (e > o).then_some(e + 2),
            0xFFFF | 0xD800..=0xDFFF => return None,
            1..=31 if !matches!(u, 9 | 10 | 13) => return None,
            _ => e += 2,
        }
        if e - o > 600 {
            return None;
        }
    }
}

/// Offsets of every 18-language pointer table.
pub fn find_tables(app: &[u8]) -> Vec<usize> {
    find_tables_in(app, &Pool::default())
}

/// Offsets of every 18-language pointer table of a firmware whose strings are in `pool`.
pub fn find_tables_in(app: &[u8], pool: &Pool) -> Vec<usize> {
    let mut out = Vec::new();
    let mut o = pool.tables.start;
    while o + LANG_COUNT * 4 <= pool.tables.end.min(app.len()) {
        let ok = (0..LANG_COUNT).all(|i| {
            va_to_off(u32le(app, o + i * 4), app.len())
                .filter(|s| pool.strings.contains(s))
                .and_then(|s| utf16_end(app, s))
                .is_some()
        });
        if ok {
            out.push(o);
            o += LANG_COUNT * 4;
        } else {
            o += 4;
        }
    }
    // Menu lists are arrays of pointers *to tables*, and pointers can pass for UTF-16: a real
    // table never points into another one.
    let span = LANG_COUNT * 4;
    let all = out.clone();
    let in_table = |s: usize| {
        let i = all.partition_point(|&t| t <= s);
        i > 0 && s < all[i - 1] + span
    };
    out.retain(|&t| {
        (0..LANG_COUNT).all(|i| !in_table((u32le(app, t + i * 4) - APP_CODE_BASE) as usize))
    });
    out
}

/// Language indices to drop so that only `keep` (codes such as `ES`) and English remain.
pub fn drop_list(keep: &[String]) -> Result<Vec<usize>, String> {
    let mut kept = vec![0];
    for k in keep {
        let i = LANG_CODES
            .iter()
            .position(|c| c.eq_ignore_ascii_case(k))
            .ok_or_else(|| format!("idioma desconocido '{k}' (válidos: {})", LANG_CODES.join(" ")))?;
        kept.push(i);
    }
    Ok((1..LANG_COUNT).filter(|i| !kept.contains(i)).collect())
}

/// Drop languages and return the space gained. Freed bytes are zeroed.
///
/// Freed strings are interleaved with the kept ones, so the kept strings inside the largest runs
/// are then moved into the small holes left elsewhere, yielding a few large caves.
pub fn trim(app: &mut [u8], drop: &[usize]) -> TrimReport {
    trim_in(app, drop, &Pool::default())
}

/// [`trim`] for a firmware whose strings are in `pool`.
pub fn trim_in(app: &mut [u8], drop: &[usize], pool: &Pool) -> TrimReport {
    let tables = find_tables_in(app, pool);
    // String start → (end, table slots that point at it).
    let mut strings: BTreeMap<usize, (usize, Vec<usize>)> = BTreeMap::new();
    for &t in &tables {
        for i in 0..LANG_COUNT {
            let s = (u32le(app, t + i * 4) - APP_CODE_BASE) as usize;
            if let Some(e) = utf16_end(app, s) {
                strings.entry(s).or_insert((e, Vec::new()));
            }
        }
    }
    for &t in &tables {
        let en = u32le(app, t);
        for &i in drop {
            app[t + i * 4..t + i * 4 + 4].copy_from_slice(&en.to_le_bytes());
        }
        for i in 0..LANG_COUNT {
            let s = (u32le(app, t + i * 4) - APP_CODE_BASE) as usize;
            if let Some(x) = strings.get_mut(&s) {
                x.1.push(t + i * 4);
            }
        }
    }
    // Pin whatever is (or might be) referenced by anything other than a table slot: an aligned
    // data word, or the operand of a pi32v2 32-bit immediate (`.. FF imm32`, 2-byte aligned), that
    // reads as an address inside the string. Pool text itself is skipped, it is not code.
    let slots: BTreeSet<usize> = strings.values().flat_map(|x| x.1.iter().copied()).collect();
    let inside = |p: usize| strings.range(..=p).next_back().filter(|(_, x)| p < x.0).map(|(&s, _)| s);
    let mut pinned = BTreeSet::new();
    for p in 0..app.len().saturating_sub(3) {
        let v = u32le(app, p).wrapping_sub(APP_CODE_BASE) as usize;
        let shape = p % 4 == 0 || (p % 2 == 0 && app[p - 1] == 0xFF);
        if shape && pool.strings.contains(&v) && !slots.contains(&p) && inside(p).is_none() {
            pinned.extend(inside(v));
        }
    }
    let mut rep = TrimReport { tables: tables.len(), ..Default::default() };
    for (s, (e, refs)) in &strings {
        if refs.is_empty() && pinned.contains(s) {
            rep.kept_for_safety += 1;
        } else if refs.is_empty() {
            rep.strings_freed += 1;
            rep.bytes_freed += e - s;
            app[*s..*e].fill(0);
        }
    }

    // Runs of adjacent strings that are free or can move, largest free amount first.
    struct Run {
        start: usize,
        end: usize,
        kept: Vec<usize>,
    }
    let mut runs: Vec<Run> = Vec::new();
    for (&s, (e, refs)) in &strings {
        if pinned.contains(&s) {
            continue;
        }
        match runs.last_mut() {
            Some(r) if r.end == s => r.end = *e,
            _ => runs.push(Run { start: s, end: *e, kept: Vec::new() }),
        }
        if !refs.is_empty() {
            runs.last_mut().unwrap().kept.push(s);
        }
    }
    runs.sort_by_key(|r| std::cmp::Reverse(r.end - r.start));
    let holes_of = |r: &Run| -> Vec<(usize, usize)> {
        let (mut h, mut at) = (Vec::new(), r.start);
        for &k in &r.kept {
            h.push((at, k));
            at = strings[&k].0;
        }
        h.push((at, r.end));
        h.retain(|h| h.1 > h.0);
        h
    };
    // Receive moved strings in the smallest runs; empty the largest ones.
    let mut lo = runs.len();
    let mut holes: Vec<(usize, usize)> = Vec::new();
    let mut free: Vec<(usize, usize)> = Vec::new();
    for hi in 0..runs.len() {
        if hi >= lo {
            break;
        }
        let need: usize = runs[hi].kept.iter().map(|k| strings[k].0 - k).sum();
        while lo > hi + 1 && holes.iter().map(|h| h.1 - h.0).sum::<usize>() < need * 2 {
            lo -= 1;
            holes.extend(holes_of(&runs[lo]));
        }
        // Plan first: move all of this run's strings, or none.
        let mut plan_holes = holes.clone();
        let mut plan = Vec::new();
        let mut kept = runs[hi].kept.clone();
        kept.sort_by_key(|k| std::cmp::Reverse(strings[k].0 - k));
        for k in kept {
            let len = strings[&k].0 - k;
            let fit = plan_holes.iter_mut().filter(|h| h.1 - h.0 >= len).min_by_key(|h| h.1 - h.0);
            let Some(h) = fit else { break };
            plan.push((k, h.0, len));
            h.0 += len;
        }
        if plan.len() < runs[hi].kept.len() {
            free.extend(holes_of(&runs[hi]));
            continue;
        }
        for (from, to, len) in plan {
            app.copy_within(from..from + len, to);
            app[from..from + len].fill(0);
            for &slot in &strings[&from].1 {
                app[slot..slot + 4].copy_from_slice(&(to as u32 + APP_CODE_BASE).to_le_bytes());
            }
        }
        holes = plan_holes;
        free.push((runs[hi].start, runs[hi].end));
    }
    free.extend(holes);
    for (s, e) in free {
        let (s, e) = ((s + 3) & !3, e & !3);
        if e > s + 16 {
            rep.caves.push(Cave { off: s, len: e - s });
        }
    }
    rep.caves.sort_by_key(|c| std::cmp::Reverse(c.len));
    rep
}

#[cfg(test)]
mod tests {
    use super::*;
    use jlufw::fw_ui::read_utf16le_slot;

    /// Against the real OEM firmware when present: kept languages read exactly as before, dropped
    /// ones read as English, and caves are all zero.
    #[test]
    fn trim_preserves_texts() {
        let p = "../../../1719889918330_Kronos_Thunder_V006_CC1165W_ota_release_2406261037.ufw";
        let Ok(fw) = jlufw::Firmware::open(p) else { return };
        let oem = fw.file_bytes("app", "app.bin", fw.chipkey()).unwrap();
        let mut app = oem.clone();
        let drop = drop_list(&["ES".into()]).unwrap();
        let tables = find_tables(&oem);
        let rep = trim(&mut app, &drop);
        assert!(rep.caves[0].len > 15_000, "{:?}", &rep.caves[..4]);
        let text = |a: &[u8], slot: usize| {
            let o = (u32le(a, slot) - APP_CODE_BASE) as usize;
            read_utf16le_slot(a, o).map(|s| s.text)
        };
        for t in tables {
            for i in 0..LANG_COUNT {
                let src = if drop.contains(&i) { 0 } else { i };
                assert_eq!(text(&app, t + i * 4), text(&oem, t + src * 4), "{t:#x}[{i}]");
            }
        }
        for c in &rep.caves {
            assert!(app[c.off..c.off + c.len].iter().all(|&b| b == 0));
        }
        // Outside the pool and the table slots nothing changes.
        for (i, (a, b)) in app.iter().zip(&oem).enumerate() {
            assert!(a == b || POOL.contains(&i) || TABLES.contains(&i), "{i:#x}");
        }
    }
}
