//! Title-memory loads by address (`Lower::memory_flat`): a synthetic
//! compute program whose threads load the dwords of one record through one
//! address with several `global_load_*`, lowered to DXIL, validated by
//! `dxil.dll` when present, run on the host GPU and WARP, and compared with
//! the bytes. Title memory is the tests' stand-in
//! (`lower::intersect::TEST_MEMORY`), in one copy or with even and odd
//! 64 KiB pages in two (each view holding junk where the other's pages
//! are), as the host keeps copies by page: a record that runs into the next
//! page is read from both. One test goes through the directory itself, for
//! the notes of pages without a copy.

use super::host::{Dispatch, Host, Root, Stride, View};
use super::lower::intersect::TEST_MEMORY;
use crate::native::{
    ComputeIo, HwStage, NativeProgram, ResourceType, RootParam, RootType, StageIo, UsedResource,
};

const THREADS: u32 = 32;
/// Bytes of a thread's record: the address (two dwords) and whether the
/// thread runs the masked loads.
const RECORD: u32 = 16;
/// Bytes of title memory in the buffer: three 64 KiB pages, the records at
/// the start of the first.
const BYTES: u32 = 3 << 16;
/// Where the tests' title memory puts the buffer: past 4 GiB, on a page.
const BASE: u64 = 0x12_3456_0000;
/// Dwords of a thread's results.
const OUT: u32 = 16;

/// `global_load_dword*` of `dwords` into v`dst` from the address in v[16:17]
/// plus `offset`; with `scalar_base`, from s[0:1] (root constants) plus the
/// dword offset in v22 (`saddr`).
fn global_load(dwords: u32, dst: u32, offset: u32, scalar_base: bool) -> [u32; 2] {
    // Opcodes 12-15: one, two, four and three dwords.
    let op = [12, 13, 15, 14][dwords as usize - 1];
    let (saddr, vaddr) = if scalar_base { (0, 22) } else { (0x7D, 0x10) };
    [0xDC00_8000 | op << 18 | offset, dst << 24 | saddr << 16 | vaddr]
}

/// The program: the record in v[16:19]; loads at bytes 0 (three dwords),
/// 12, 16 (four), then under the lane mask v18 40 (two) and 100, then 104
/// into v16 (the address's own register); v3-v13 and v16 stored at 64 bytes
/// a thread. With `scalar_base` every load takes the buffer's address from
/// s[0:1] (root constants, as a title passes a base) and the thread's offset
/// from it in v22.
fn program(scalar_base: bool) -> Vec<u32> {
    let mut w = vec![
        0xBE85_0380, // s_mov_b32 s5, 0
        0xF408_0202,
        0xFA00_0000, // s_load_dwordx4 s[8:11], s[4:5], 0x0
        0xF408_0302,
        0xFA00_0020, // s_load_dwordx4 s[12:15], s[4:5], 0x20
        0x3428_0084, // v_lshlrev_b32 v20, 4, v0
        0xE038_1000,
        0x8002_1014, // buffer_load_dwordx4 v[16:19], v20, s[8:11], 0 offen
    ];
    if scalar_base {
        w.extend([
            0xBF8C_3F70, // s_waitcnt vmcnt(0)
            0x4E2C_2000, // v_subrev_nc_u32 v22, s0, v16
        ]);
    }
    for k in 0..3u32 {
        // v_mov_b32 v11+k, 1+k: what masked threads keep
        w.push(0x7E00_0200 | (11 + k) << 17 | (0x81 + k));
    }
    w.extend(global_load(3, 3, 0, scalar_base));
    w.extend(global_load(1, 6, 12, scalar_base));
    w.push(0x7E2E_0287); // v_mov_b32 v23, 7: between the loads
    w.extend(global_load(4, 7, 16, scalar_base));
    w.extend([
        0xBE94_037E, // s_mov_b32 s20, exec_lo
        0x7DAA_2480, // v_cmpx_ne_u32 exec_lo, 0, v18
    ]);
    w.extend(global_load(2, 11, 40, scalar_base));
    w.extend(global_load(1, 13, 100, scalar_base));
    w.push(0xBEFE_0314); // s_mov_b32 exec_lo, s20
    w.extend(global_load(1, 16, 104, scalar_base));
    w.extend([
        0x342A_0086, // v_lshlrev_b32 v21, 6, v0
        0xE078_1000,
        0x8003_0315, // buffer_store_dwordx4 v[3:6], v21, s[12:15], 0 offen
        0xE078_1010,
        0x8003_0715, // buffer_store_dwordx4 v[7:10], v21, s[12:15], 0 offen offset:16
        0xE07C_1020,
        0x8003_0B15, // buffer_store_dwordx3 v[11:13], v21, s[12:15], 0 offen offset:32
        0xE070_102C,
        0x8003_1015, // buffer_store_dword v16, v21, s[12:15], 0 offen offset:44
        0xBF81_0000, // s_endpgm
    ]);
    w
}

fn native(words: &[u32]) -> NativeProgram {
    let table = |kind, at| UsedResource {
        kind,
        root: RootType::Table,
        table_offset_dwords: at,
        lower_bound: 0,
        stride: 4,
        dwords: 4,
        user_data: 4,
        slot: 1,
    };
    NativeProgram {
        stage: HwStage::Cs,
        wave64: false,
        vgprs: 24,
        layout: vec![
            RootParam {
                root: RootType::Constants,
                table_offset_dwords: 0,
                sgprs: 4,
                base_register: 0,
                user_data: 0,
                slot: 0,
            },
            RootParam {
                root: RootType::Table,
                table_offset_dwords: 0,
                sgprs: 1,
                base_register: 0,
                user_data: 4,
                slot: 1,
            },
        ],
        used: vec![table(ResourceType::Srv, 0), table(ResourceType::Uav, 8)],
        io: StageIo::Cs(ComputeIo {
            rsrc2: 5 << 1,
            threads: [THREADS, 1, 1],
        }),
        code: words.iter().flat_map(|w| w.to_le_bytes()).collect(),
    }
}

/// Where each thread's record is, in bytes from the buffer's start: by a
/// page's end (all of it in the page, and running into the next by 4, 12
/// and 64 bytes), at a page's start, by the buffer's end and past it, and
/// spread. No single load crosses a page.
fn offsets() -> Vec<u32> {
    let mut at = vec![
        512,
        1028,
        0x1_0000 - 108,
        0x1_0000 - 104,
        0x1_0000 - 100,
        0x1_0000 - 12,
        0x1_0000,
        0x1_0000 + 300,
        0x2_0000 - 40,
        0x2_0000 + 4,
        BYTES - 108,
        BYTES - 60,
    ];
    let mut seed = 0x9E37_79B9u32;
    while at.len() < THREADS as usize {
        seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        let o = (512 + (seed >> 8) % (BYTES - 512 - 112)) & !3;
        let crosses = [(0, 3), (12, 1), (16, 4), (40, 2), (100, 1), (104, 1)]
            .iter()
            .any(|&(k, n)| (o + k) % 0x1_0000 + 4 * n > 0x1_0000);
        if !crosses {
            at.push(o);
        }
    }
    at
}

/// The buffer: the records, then a dword pattern of its byte.
fn buffer(at: &[u32]) -> Vec<u32> {
    let mut data: Vec<u32> = (0..BYTES / 4)
        .map(|k| 0x1000_0000 ^ k.wrapping_mul(2_654_435_761))
        .collect();
    for (t, &o) in at.iter().enumerate() {
        let address = BASE + u64::from(o);
        let r = &mut data[t * (RECORD / 4) as usize..][..4];
        r.copy_from_slice(&[address as u32, (address >> 32) as u32, u32::from(!t.is_multiple_of(3)), 0]);
    }
    data
}

fn expected(data: &[u32], o: u32, t: usize) -> [u32; OUT as usize] {
    let d = |k: u32| data.get(((o + k) / 4) as usize).copied().unwrap_or(0);
    let on = !t.is_multiple_of(3);
    let mut out = [0; OUT as usize];
    for (n, k) in [0, 4, 8, 12, 16, 20, 24, 28].into_iter().enumerate() {
        out[n] = d(k);
    }
    (out[8], out[9], out[10]) = if on { (d(40), d(44), d(100)) } else { (1, 2, 3) };
    out[11] = d(104);
    out
}

fn run(split: bool, scalar_base: bool) {
    TEST_MEMORY.set(Some((0, BASE, split.then_some((2, 16)))));
    let built = super::intersect_tests::build_compute_shader(&native(&program(scalar_base)));
    TEST_MEMORY.set(None);
    let (shader, _) = built.expect("the program lowers");
    let at = offsets();
    let data = buffer(&at);
    let (mut even, mut odd) = (data.clone(), data.clone());
    if split {
        for (page, (e, o)) in even.chunks_mut(1 << 14).zip(odd.chunks_mut(1 << 14)).enumerate() {
            if page % 2 == 1 {
                e.fill(0x5a5a_5a5a);
            } else {
                o.fill(0x3c3c_3c3c);
            }
        }
        // The records are read through the table's view, the first.
        even[..(THREADS * RECORD / 4) as usize].copy_from_slice(&data[..(THREADS * RECORD / 4) as usize]);
    }
    let _one = super::valu_tests::ONE_AT_A_TIME
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    let mut ran = 0;
    for (label, warp) in [("hardware", false), ("warp", true)] {
        let Ok(host) = Host::new(warp) else {
            eprintln!("no SM 6.6 {label} device; skipped");
            continue;
        };
        let (root, pso) = host
            .compute_pipeline(&shader)
            .unwrap_or_else(|e| panic!("{label}: compute_pipeline failed: {e}"));
        let out = host
            .dispatch(
                &root,
                &pso,
                &Dispatch {
                    roots: vec![(
                        0,
                        Root::Constants(if scalar_base {
                            vec![BASE as u32, (BASE >> 32) as u32, 0, 0, 0]
                        } else {
                            vec![0; 5]
                        }),
                    )],
                    views: &[
                        View::Buffer {
                            data: &even,
                            stride: Stride::Raw,
                        },
                        View::RawUav(OUT * THREADS),
                        View::Buffer {
                            data: &odd,
                            stride: Stride::Raw,
                        },
                    ],
                    samplers: &[],
                    groups: [1, 1, 1],
                },
            )
            .unwrap_or_else(|e| panic!("{label}: dispatch failed: {e}"));
        for (t, &o) in at.iter().enumerate() {
            let got = &out[0][OUT as usize * t..][..OUT as usize];
            let want = expected(&data, o, t);
            assert_eq!(
                got, want,
                "{label}, split {split}, scalar base {scalar_base}, thread {t} at byte {o:#x}: got {got:x?}\nwant {want:x?}"
            );
        }
        ran += 1;
    }
    assert!(ran > 0, "no SM 6.6 device available");
}

#[test]
fn loads_through_one_address_read_their_own_bytes_in_one_copy() {
    run(false, false);
}

#[test]
fn loads_through_one_address_read_their_own_bytes_across_copies_by_page() {
    // Lanes in two copies, and records that run into the next page, whose
    // last loads are in the other copy.
    run(true, false);
}

/// The same loads with a scalar base (`saddr`): the buffer's address in
/// s[0:1], each thread's offset from it in one VGPR. These stopped 18
/// run-time compute programs ("a global address with a scalar base").
#[test]
fn loads_from_a_scalar_base_and_a_lane_offset_read_their_own_bytes() {
    run(false, true);
    run(true, true);
}

/// The same loads through the loop over the lanes' copies
/// ([`super::SWITCH_FLAT_COPY`]), a turn a copy for all of a load's dwords;
/// with [`super::SWITCH_COPY_PEEL`] too, a wave in one copy reads it without
/// the loop. Off, as before (the tests above).
#[test]
fn loads_through_the_loop_over_copies_read_their_own_bytes() {
    for word in [
        0,
        super::SWITCH_FLAT_COPY,
        super::SWITCH_FLAT_COPY | super::SWITCH_COPY_PEEL,
    ] {
        let _switches = super::intersect_tests::Switches::set(word);
        for (split, scalar_base) in [(false, false), (true, false), (false, true), (true, true)] {
            run(split, scalar_base);
        }
    }
}

/// The notes' program: v3 = 1 (what a thread that does not load keeps),
/// then under the lane mask v18 one dword from the address in v[16:17]
/// into v3, stored at 4 bytes a thread.
fn noting_program() -> Vec<u32> {
    let mut w = vec![
        0xBE85_0380, // s_mov_b32 s5, 0
        0xF408_0202,
        0xFA00_0000, // s_load_dwordx4 s[8:11], s[4:5], 0x0
        0xF408_0302,
        0xFA00_0020, // s_load_dwordx4 s[12:15], s[4:5], 0x20
        0x3428_0084, // v_lshlrev_b32 v20, 4, v0
        0xE038_1000,
        0x8002_1014, // buffer_load_dwordx4 v[16:19], v20, s[8:11], 0 offen
        0x7E06_0281, // v_mov_b32 v3, 1
        0xBE94_037E, // s_mov_b32 s20, exec_lo
        0x7DAA_2480, // v_cmpx_ne_u32 exec_lo, 0, v18
    ];
    w.extend(global_load(1, 3, 0, false));
    w.extend([
        0xBEFE_0314, // s_mov_b32 exec_lo, s20
        0x342A_0082, // v_lshlrev_b32 v21, 2, v0
        0xE070_1000,
        0x8003_0315, // buffer_store_dword v3, v21, s[12:15], 0 offen
        0xBF81_0000, // s_endpgm
    ]);
    w
}

/// What a load from a page without a copy leaves for the host
/// ([`super::SLOT_FAULTS`]: the page's number at a place by the number),
/// through the directory itself, without the tests' stand-in. A page from
/// 4 GiB on is noted; one below, where the host never gives a page a copy
/// (`memory.rs`, `possible`), is not, nor one only a thread that does not
/// load names, nor one with a copy.
#[test]
fn pages_without_a_copy_are_noted_from_4_gib_on() {
    use super::{
        MEMORY_COUNTERS, MEMORY_FAULTS, MEMORY_NOTES, MEMORY_PAGES, SLOT_FAULTS, SLOT_MEMORY,
        USER_MEMORY_BASE,
    };
    // By thread in turn: the address, and whether the thread loads.
    let cases: [(u64, bool); 6] = [
        (0x1_0000, true),
        // The last page below 4 GiB, and the first from there on.
        (0xFFFF_0000, true),
        (0x1_0000_0000, true),
        (0x1_0001_0000, true),
        (0x1_0002_0000, false),
        // In the page with a copy.
        (0x1_0003_0040, true),
    ];
    let with_copy = 0x1_0003;
    let (shader, _) = super::intersect_tests::build_compute_shader(&native(&noting_program()))
        .expect("the program lowers");
    assert!(shader.root_cbvs.is_empty());
    assert_eq!(shader.root_srvs, [SLOT_MEMORY]);
    assert_eq!(shader.root_uavs, [SLOT_FAULTS]);
    // Copy n's view is at heap slot `base + n`; slot `base` reads zeros.
    let base = 2;
    let mut user = vec![0; shader.user_data_dwords() as usize];
    let at = shader
        .user_data
        .iter()
        .find(|u| u.root == RootType::Other(USER_MEMORY_BASE))
        .expect("the copies' first slot is read")
        .index;
    user[at as usize] = base;
    let records: Vec<u32> = (0..THREADS as usize)
        .flat_map(|t| {
            let (address, loads) = cases[t % cases.len()];
            [address as u32, (address >> 32) as u32, u32::from(loads), 0]
        })
        .collect();
    // Copy 1 holds the page with a copy, from its byte 0.
    let mut directory = vec![0u32; 2 * MEMORY_PAGES as usize];
    directory[2 * with_copy] = 1;
    let faults = MEMORY_FAULTS + MEMORY_COUNTERS + MEMORY_NOTES;
    let want: Vec<(usize, u32)> = [0x1_0000u32, 0x1_0001]
        .into_iter()
        .map(|page| ((page % (MEMORY_FAULTS - 1) + 1) as usize, page))
        .collect();
    // Both copies are zeros: a thread that loads reads 0.
    let read: Vec<u32> = (0..THREADS as usize)
        .map(|t| u32::from(!cases[t % cases.len()].1))
        .collect();
    let _one = super::valu_tests::ONE_AT_A_TIME
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    let mut ran = 0;
    for (label, warp) in [("hardware", false), ("warp", true)] {
        let Ok(host) = Host::new(warp) else {
            eprintln!("no SM 6.6 {label} device; skipped");
            continue;
        };
        let (root, pso) = host
            .compute_pipeline(&shader)
            .unwrap_or_else(|e| panic!("{label}: compute_pipeline failed: {e}"));
        let out = host
            .dispatch(
                &root,
                &pso,
                &Dispatch {
                    // (Root views by slot: the faults' u253, the directory's t254.)
                    roots: vec![
                        (0, Root::Constants(user.clone())),
                        (1, Root::Uav(faults)),
                        (
                            2,
                            Root::View {
                                srv: true,
                                data: directory.clone(),
                            },
                        ),
                    ],
                    views: &[
                        View::Buffer {
                            data: &records,
                            stride: Stride::Raw,
                        },
                        View::RawUav(THREADS),
                        View::RawUav(4),
                        View::RawUav(1 << 14),
                    ],
                    samplers: &[],
                    groups: [1, 1, 1],
                },
            )
            .unwrap_or_else(|e| panic!("{label}: dispatch failed: {e}"));
        assert_eq!(out[0], read, "{label}: what the threads read");
        assert_eq!(out[3].len(), faults as usize);
        let noted: Vec<(usize, u32)> = out[3]
            .iter()
            .copied()
            .enumerate()
            .filter(|&(_, page)| page != 0)
            .collect();
        assert_eq!(noted, want, "{label}: the pages noted (place, page)");
        ran += 1;
    }
    assert!(ran > 0, "no SM 6.6 device available");
}

/// `global_store_dword` of v`data` to the address in v[16:17].
fn global_store(data: u32) -> [u32; 2] {
    [0xDC00_8000 | 0x1C << 18, data << 8 | 0x7D << 16 | 0x10]
}

/// The stores' program: v3 = 1, then under the lane mask v18 one dword
/// from the address in v[16:17] into v3 and v19 stored there; v3 stored at
/// 4 bytes a thread.
fn storing_program() -> Vec<u32> {
    let mut w = noting_program();
    // (Before what stores v3 for the thread: exec back, the offset, the
    // store and the end.)
    let tail = w.split_off(w.len() - 5);
    w.extend(global_store(19));
    w.extend(tail);
    w
}

/// A page whose entry is read-only ([`super::MEMORY_READ_ONLY`]), as the
/// host's zero pages are (`victory-gpu` `memory.rs`, `zero_page`): a load
/// there reads its copy at the entry's offset (zeros in the place of zeros)
/// and leaves no note, and a store goes to the null view and is dropped,
/// at a page's start and end alike; a store through an entry that is not
/// read-only lands in its copy.
#[test]
fn a_read_only_page_reads_its_copy_and_drops_stores() {
    use super::{
        MEMORY_COUNTERS, MEMORY_FAULTS, MEMORY_NOTES, MEMORY_PAGES, MEMORY_READ_ONLY, SLOT_FAULTS,
        SLOT_MEMORY, USER_MEMORY_BASE,
    };
    let (read_only, written) = (0x1_0004u64, 0x1_0005u64);
    // By thread in turn: the address (each thread a dword of its own),
    // and whether the thread loads and stores; it stores a value of its own.
    let case = |t: usize| -> (u64, bool) {
        let own = 4 * t as u64;
        match t % 4 {
            0 => ((read_only << 16) | (0x40 + own), true),
            1 => ((read_only << 16) | (0xFFFC - own), true),
            2 => ((written << 16) | (0x80 + own), true),
            _ => ((read_only << 16) | own, false),
        }
    };
    let value = |t: usize| 0xA5A5_0000 | t as u32;
    let (shader, _) = super::intersect_tests::build_compute_shader(&native(&storing_program()))
        .expect("the program lowers");
    assert_eq!(shader.root_srvs, [SLOT_MEMORY]);
    assert_eq!(shader.root_uavs, [SLOT_FAULTS]);
    let base = 2;
    let mut user = vec![0; shader.user_data_dwords() as usize];
    let at = shader
        .user_data
        .iter()
        .find(|u| u.root == RootType::Other(USER_MEMORY_BASE))
        .expect("the copies' first slot is read")
        .index;
    user[at as usize] = base;
    let records: Vec<u32> = (0..THREADS as usize)
        .flat_map(|t| {
            let (address, runs) = case(t);
            [address as u32, (address >> 32) as u32, u32::from(runs), value(t)]
        })
        .collect();
    // Copy 1 holds the written page from its byte 0; copy 2 (two pages) the
    // read-only one from its second page, as a place in an arena.
    let mut directory = vec![0u32; 2 * MEMORY_PAGES as usize];
    directory[2 * written as usize] = 1;
    directory[2 * read_only as usize] = 2 | MEMORY_READ_ONLY;
    directory[2 * read_only as usize + 1] = 0x1_0000;
    let faults = MEMORY_FAULTS + MEMORY_COUNTERS + MEMORY_NOTES;
    let read: Vec<u32> = (0..THREADS as usize).map(|t| u32::from(!case(t).1)).collect();
    let mut want_written = vec![0u32; 1 << 14];
    for t in (2..THREADS as usize).step_by(4) {
        want_written[(case(t).0 & 0xFFFF) as usize / 4] = value(t);
    }
    let _one = super::valu_tests::ONE_AT_A_TIME
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    let mut ran = 0;
    for (label, warp) in [("hardware", false), ("warp", true)] {
        let Ok(host) = Host::new(warp) else {
            eprintln!("no SM 6.6 {label} device; skipped");
            continue;
        };
        let (root, pso) = host
            .compute_pipeline(&shader)
            .unwrap_or_else(|e| panic!("{label}: compute_pipeline failed: {e}"));
        let out = host
            .dispatch(
                &root,
                &pso,
                &Dispatch {
                    roots: vec![
                        (0, Root::Constants(user.clone())),
                        (1, Root::Uav(faults)),
                        (
                            2,
                            Root::View {
                                srv: true,
                                data: directory.clone(),
                            },
                        ),
                    ],
                    views: &[
                        View::Buffer {
                            data: &records,
                            stride: Stride::Raw,
                        },
                        View::RawUav(THREADS),
                        View::RawUav(4),
                        View::RawUav(1 << 14),
                        View::RawUav(1 << 15),
                    ],
                    samplers: &[],
                    groups: [1, 1, 1],
                },
            )
            .unwrap_or_else(|e| panic!("{label}: dispatch failed: {e}"));
        assert_eq!(out[0], read, "{label}: what the threads read");
        assert!(out[1].iter().all(|&w| w == 0), "{label}: the null view's slot");
        assert_eq!(out[2], want_written, "{label}: the written page's copy");
        assert!(
            out[3].iter().all(|&w| w == 0),
            "{label}: the read-only page's copy took a store"
        );
        assert!(
            out[4][1..MEMORY_FAULTS as usize].iter().all(|&p| p == 0),
            "{label}: a page with a copy was noted"
        );
        ran += 1;
    }
    assert!(ran > 0, "no SM 6.6 device available");
}
