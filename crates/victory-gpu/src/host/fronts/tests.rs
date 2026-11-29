use super::*;
use windows::Win32::Graphics::Direct3D12::*;

thread_local! {
    /// The switch as this test wants it.
    pub(crate) static FORCED: std::cell::Cell<Option<bool>> = const { std::cell::Cell::new(None) };
    /// Where the runs' lists of the thread's last submission start, and how
    /// many lists there are.
    pub(crate) static LAID: std::cell::Cell<Option<(Vec<usize>, usize)>> = const { std::cell::Cell::new(None) };
}

/// A command: of a run's prelude (the run) or of its own list, on a texture.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Cmd {
    Prelude(usize, usize),
    List(usize, usize),
}

/// A run: whether it begins a part, what its prelude names (empty: none) and
/// whether that must stay, what its list names (more than the prelude).
type Run = (bool, Vec<usize>, bool, Vec<usize>);

/// The lists as [`Layer`] lays them, and where each run's start.
fn lay(merge: bool, runs: &[Run]) -> (Vec<Vec<Cmd>>, Vec<usize>) {
    let mut layer: Layer<Vec<Cmd>, Vec<Cmd>> = Layer::new(merge, runs.len());
    for (run, (part, named, stays, touches)) in runs.iter().enumerate() {
        layer.begin(run, *part, Some);
        if !named.is_empty() {
            let work: Vec<Cmd> = named.iter().map(|t| Cmd::Prelude(run, *t)).collect();
            match layer.put(named, *stays) {
                Put::Front => layer.front(|_| Vec::new()).extend(work),
                Put::Before => layer.push(Some(work)),
            }
        }
        layer.push(Some(touches.iter().map(|t| Cmd::List(run, *t)).collect()));
        layer.laid(touches.iter().copied());
    }
    layer.end(Some);
    (layer.lists.into_iter().map(Option::unwrap).collect(), layer.firsts)
}

/// A submission of several lists has one prelude list, which holds the
/// commands of all of them in the order of the lists.
#[test]
fn a_parts_preludes_are_one_list_in_order() {
    let runs: Vec<Run> = (0..4).map(|r| (r == 0, vec![2 * r, 2 * r + 1], false, vec![2 * r, 2 * r + 1])).collect();
    let (apart, _) = lay(false, &runs);
    assert_eq!(apart.len(), 8);
    let (merged, firsts) = lay(true, &runs);
    assert_eq!(merged.len(), 5);
    assert_eq!(firsts, [0, 2, 3, 4]);
    let preludes: Vec<Cmd> = apart.iter().step_by(2).flatten().copied().collect();
    assert_eq!(merged[0], preludes);
    let lists: Vec<Vec<Cmd>> = apart.iter().skip(1).step_by(2).cloned().collect();
    assert_eq!(merged[1..], lists);
}

/// A prelude on a texture a list before it names stays before its list, and
/// so does one with an aliasing barrier; a part's first is in front anyway.
#[test]
fn a_prelude_stays_behind_a_list_that_names_its_texture() {
    let runs: Vec<Run> = vec![
        (true, vec![], false, vec![1]),
        (false, vec![2], false, vec![2]),
        (false, vec![1], false, vec![1]),
        (false, vec![3], true, vec![3]),
        // Another part: what the first one named is no matter.
        (true, vec![1], true, vec![1]),
        (false, vec![2], false, vec![2]),
    ];
    let (lists, firsts) = lay(true, &runs);
    let (p, l) = (Cmd::Prelude, Cmd::List);
    assert_eq!(
        lists,
        [
            vec![p(1, 2)],
            vec![l(0, 1)],
            vec![l(1, 2)],
            vec![p(2, 1)],
            vec![l(2, 1)],
            vec![p(3, 3)],
            vec![l(3, 3)],
            vec![p(4, 1), p(5, 2)],
            vec![l(4, 1)],
            vec![l(5, 2)],
        ]
    );
    assert_eq!(firsts, [0, 2, 3, 5, 7, 9]);
}

/// Whatever the lists name: the commands on each texture stay in the order
/// they had without the switch, those of a part stay in the part, and no
/// command is lost; a prelude that must stay is where it was among all of them.
#[test]
fn each_texture_sees_the_same_commands_in_the_same_order() {
    let mut seed = 0x1234_5678_9abc_def1u64;
    let mut next = |n: u64| {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        (seed % n) as usize
    };
    let (mut fewer, mut kept) = (0, 0);
    for _ in 0..3000 {
        let textures = 2 + next(14);
        let runs: Vec<Run> = (0..1 + next(9))
            .map(|r| {
                let touches: Vec<usize> = (0..textures).filter(|_| next(5) == 0).collect();
                let named: Vec<usize> = touches.iter().copied().filter(|_| next(2) == 0).collect();
                (r == 0 || next(5) == 0, named, next(6) == 0, touches)
            })
            .collect();
        let (apart, at_apart) = lay(false, &runs);
        let (merged, at_merged) = lay(true, &runs);
        let (a, m): (Vec<Cmd>, Vec<Cmd>) = (apart.concat(), merged.concat());
        assert_eq!(a.len(), m.len());
        for t in 0..textures {
            let on = |all: &[Cmd]| -> Vec<Cmd> {
                all.iter().copied().filter(|c| matches!(c, Cmd::Prelude(_, of) | Cmd::List(_, of) if *of == t)).collect()
            };
            assert_eq!(on(&a), on(&m), "{runs:?}");
        }
        // What is sent by a call holds the same commands.
        let parts = |lists: &[Vec<Cmd>], firsts: &[usize]| -> Vec<usize> {
            let mut at: Vec<usize> = (0..runs.len()).filter(|&r| runs[r].0).map(|r| firsts[r]).collect();
            at.push(lists.len());
            at.windows(2).map(|w| lists[w[0]..w[1]].iter().map(Vec::len).sum()).collect()
        };
        assert_eq!(parts(&apart, &at_apart), parts(&merged, &at_merged), "{runs:?}");
        // All that came before a prelude that must stay and is not in front
        // still does: it is behind every list before it.
        for (r, run) in runs.iter().enumerate().filter(|(_, run)| run.2 && !run.0 && !run.1.is_empty()) {
            let own = merged.iter().position(|l| l.contains(&Cmd::Prelude(r, run.1[0]))).unwrap();
            assert_eq!(own, at_merged[r], "{runs:?}");
        }
        assert!(merged.len() <= apart.len());
        fewer += apart.len() - merged.len();
        kept += merged.len();
    }
    assert!(fewer > 0 && kept > 0);
}

/// The front of a part in `firsts` and the marks: those behind it are one
/// further on, the part's first list begins with it.
#[test]
fn a_front_moves_what_lies_behind_it() {
    let mut lists = vec![Some('a'), Some('b'), Some('c')];
    let mut firsts = vec![0, 1, 2];
    put_front(&mut lists, &mut firsts, 1, Some('F'));
    assert_eq!((lists, firsts), (vec![Some('a'), Some('F'), Some('b'), Some('c')], vec![0, 1, 3]));
    let mut marks = vec![(0, 'a'), (1, 'b'), (2, 'c')];
    mark_front(&mut marks, 1, 'F');
    assert_eq!(marks, [(0, 'a'), (1, 'F'), (2, 'b'), (3, 'c')]);
}

/// A title texture of 256x256 (BC7) in memory of its own, all bytes `fill`.
struct Title {
    at: *mut u8,
    len: usize,
    texture: crate::object::This,
}

impl Title {
    fn new(fill: u8) -> Title {
        use windows_sys::Win32::System::Memory::{MEM_COMMIT, MEM_RESERVE, PAGE_READWRITE, VirtualAlloc};
        let desc = [3u32, 0, 0, 0, 256, 0, 256, 0x1_0001, 98, 1, 0, 0x105, 0, 0];
        let len = crate::resource::placed_bytes(&desc).unwrap() as usize;
        // SAFETY: memory of our own that stays.
        let at = unsafe { VirtualAlloc(std::ptr::null(), len, MEM_RESERVE | MEM_COMMIT, PAGE_READWRITE) }.cast::<u8>();
        let texture = crate::resource::texture_at(at as u64, &desc).unwrap();
        crate::resource::want_level(texture, 0);
        let title = Title { at, len, texture };
        title.write(fill);
        title
    }

    fn write(&self, fill: u8) {
        // SAFETY: the memory above.
        unsafe { std::ptr::write_bytes(self.at, fill, self.len) };
    }

    fn copy(&self) -> std::sync::Arc<crate::resource::HostTexture> {
        crate::resource::host_copy(self.texture).unwrap()
    }

    /// Records into `list` a read of the texture's blocks, behind its upload
    /// if `upload`, in `state`; with none the list does not name the texture
    /// (it must be found readable for the copy).
    fn read(
        &self,
        host: &super::super::Host,
        list: &super::super::HostList,
        upload: bool,
        state: Option<u32>,
    ) -> ID3D12Resource {
        let copy = self.copy();
        if upload {
            crate::texture::upload(list, self.texture, &copy.texture);
        }
        if let Some(state) = state {
            crate::list::ensure_state(list, self.texture, state);
        }
        let back = host.read_back_buffer(1024 * 64).unwrap();
        let to = D3D12_TEXTURE_COPY_LOCATION {
            // SAFETY: a borrowed pointer the location never releases.
            pResource: unsafe { std::mem::transmute_copy(&back) },
            Type: D3D12_TEXTURE_COPY_TYPE_PLACED_FOOTPRINT,
            Anonymous: D3D12_TEXTURE_COPY_LOCATION_0 {
                PlacedFootprint: D3D12_PLACED_SUBRESOURCE_FOOTPRINT {
                    Offset: 0,
                    Footprint: D3D12_SUBRESOURCE_FOOTPRINT {
                        Format: windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT(98),
                        Width: 256,
                        Height: 256,
                        Depth: 1,
                        RowPitch: 1024,
                    },
                },
            },
        };
        let from = D3D12_TEXTURE_COPY_LOCATION {
            // SAFETY: as above.
            pResource: unsafe { std::mem::transmute_copy(&copy.texture) },
            Type: D3D12_TEXTURE_COPY_TYPE_SUBRESOURCE_INDEX,
            Anonymous: D3D12_TEXTURE_COPY_LOCATION_0 { SubresourceIndex: 0 },
        };
        // SAFETY: an open list, live resources.
        unsafe { list.list.CopyTextureRegion(&to, 0, 0, 0, &from, None) };
        list.keep(&back);
        back
    }
}

/// What a read put there: one byte, all of it.
fn byte(back: &ID3D12Resource) -> u8 {
    let mut data = std::ptr::null_mut();
    // SAFETY: the copy ran; the mapping spans the buffer.
    unsafe {
        back.Map(0, None, Some(&mut data)).unwrap();
        let seen = std::slice::from_raw_parts(data.cast::<u8>(), 1024 * 64).to_vec();
        back.Unmap(0, None);
        assert!(seen.iter().all(|b| *b == seen[0]));
        seen[0]
    }
}

const PIXEL: u32 = 0x80;
const NON_PIXEL: u32 = 0x40;
const COPY_SOURCE: u32 = 0x800;

/// On the card: a submission of lists on textures whose memory the title
/// wrote since they were filled, all found readable for copies. The first
/// list reads two of them without naming them, one the third list uploads and
/// one the last takes out of the state it is read in: it reads what it held,
/// as those preludes stay. Moves that widen go into the one front, but for
/// the one of a texture a list before it names. The lists read the same bytes
/// as with a prelude a list.
#[test]
fn a_submission_with_a_front_leaves_what_one_without_does() {
    let Some(host) = super::super::host() else { return };
    let run = |merge: bool| {
        FORCED.set(Some(merge));
        let _one = crate::watch::submission_in_test();
        let titles: Vec<Title> = (1..=5).map(Title::new).collect();
        let list = host.new_list().unwrap();
        let backs: Vec<_> = titles.iter().map(|t| t.read(host, &list, true, Some(COPY_SOURCE))).collect();
        list.close();
        host.execute(&[&list]);
        assert_eq!(backs.iter().map(byte).collect::<Vec<_>>(), [1, 2, 3, 4, 5]);
        for (title, fill) in titles.iter().zip(11..) {
            title.write(fill);
        }
        let lists: Vec<_> = (0..7).map(|_| host.new_list().unwrap()).collect();
        let read = |list: usize, i: usize, upload, state| titles[i].read(host, &lists[list], upload, state);
        let backs = [
            read(0, 0, false, None),
            read(0, 4, false, None),
            read(1, 1, false, Some(COPY_SOURCE | PIXEL)),
            read(2, 0, true, Some(COPY_SOURCE)),
            read(3, 2, false, Some(COPY_SOURCE | NON_PIXEL)),
            read(4, 3, true, Some(COPY_SOURCE)),
            read(5, 0, false, Some(COPY_SOURCE | NON_PIXEL)),
        ];
        crate::list::ensure_state(&lists[6], titles[4].texture, PIXEL);
        lists.iter().for_each(|list| list.close());
        LAID.set(None);
        host.execute(&lists.iter().collect::<Vec<_>>());
        FORCED.set(None);
        let states: Vec<u32> =
            titles.iter().map(|t| t.copy().state.load(std::sync::atomic::Ordering::Relaxed)).collect();
        (backs.iter().map(byte).collect::<Vec<_>>(), states, LAID.take().unwrap())
    };
    let (apart, states, at) = run(false);
    assert_eq!(apart, [1, 5, 2, 11, 3, 14, 11]);
    assert_eq!(states, [0x840, 0x880, 0x840, 0x800, 0x80]);
    assert_eq!(at, (vec![0, 1, 3, 5, 7, 9, 11], 13));
    let (merged, merged_states, at) = run(true);
    assert_eq!((&merged, merged_states), (&apart, states));
    // The front with two moves; preludes before lists 2, 4, 5 and 6.
    assert_eq!(at, (vec![0, 2, 3, 5, 6, 8, 10], 12));
}

/// A list names a texture it only samples (an upload asked for, no state
/// asked of it), and one it only moves.
#[test]
fn a_list_names_what_it_uploads_and_what_it_moves() {
    let Some(host) = super::super::host() else { return };
    let (sampled, moved) = (Title::new(1), Title::new(2));
    let list = host.new_list().unwrap();
    crate::texture::upload(&list, sampled.texture, &sampled.copy().texture);
    crate::list::ensure_state(&list, moved.texture, COPY_SOURCE);
    let touches = list.touches();
    assert!([sampled, moved].iter().all(|t| touches.contains(&key(&t.copy()))));
    list.close();
}

/// What [`Fronts`] knows a texture by.
fn key(copy: &std::sync::Arc<crate::resource::HostTexture>) -> usize {
    std::sync::Arc::as_ptr(copy) as usize
}

/// Where [`Fronts`] puts `work` behind a list that names nothing of it, and
/// behind one that names `touched`.
fn places(work: &super::super::PreludeWork, touched: usize) -> (Put, Put) {
    let mut fronts = Fronts::default();
    let mut behind = |touched| {
        fronts.part();
        fronts.laid([touched]);
        fronts.put(true, &work.named, work.stays())
    };
    (behind(0), behind(touched))
}

/// An upload of a texture no state was asked of names it (the prelude moves
/// it out of its state and back), and stays before its list.
#[test]
fn an_upload_names_its_texture_and_stays() {
    let Some(host) = super::super::host() else { return };
    let title = Title::new(1);
    let list = host.new_list().unwrap();
    crate::texture::upload(&list, title.texture, &title.copy().texture);
    let uploads = uploads(&list, false);
    let work = list.prelude_work(&uploads).unwrap();
    assert_eq!((work.to_copy.len(), work.barriers.len()), (1, 1));
    assert_eq!(work.named, [key(&title.copy())]);
    assert!(!work.pinned() && work.stays());
    assert_eq!(places(&work, work.named[0]), (Put::Before, Put::Before));
    drop(work);
    list.close();
}

/// The uploads of `list`, as a submission has them for its prelude.
fn uploads(list: &super::super::HostList, first: bool) -> Vec<(crate::texture::PreludeUpload, bool)> {
    let deferred = list.deferred();
    deferred
        .copies
        .iter()
        .filter_map(|step| match step {
            super::super::Step::Texture(upload) => Some((upload.clone(), first)),
            _ => None,
        })
        .collect()
}

/// A first upload out of a block holds an aliasing barrier, which keeps it
/// before its list.
#[test]
fn a_first_upload_out_of_a_block_is_pinned() {
    let Some(host) = super::super::host() else { return };
    if !crate::pool::on() {
        return;
    }
    let title = Title::new(1);
    let list = host.new_list().unwrap();
    crate::texture::upload(&list, title.texture, &title.copy().texture);
    let uploads = uploads(&list, true);
    let work = list.prelude_work(&uploads).unwrap();
    assert!(work.pinned());
    assert_eq!(places(&work, work.named[0]), (Put::Before, Put::Before));
    // The aliasing alone keeps it, whatever else it holds.
    let alone = super::super::PreludeWork { seen: false, ..work };
    assert_eq!(places(&alone, 0).0, Put::Before);
    list.close();
}

/// A state move goes into the front only if it takes no read away from the
/// texture and neither state is one it is written in; a prelude of such a
/// move does not go ahead of a list that names the texture.
#[test]
fn only_a_move_that_widens_may_go_ahead() {
    let Some(host) = super::super::host() else { return };
    let title = Title::new(1);
    const COPY_DEST: u32 = 0x400;
    for (from, to, front) in [
        (COPY_SOURCE, COPY_SOURCE | PIXEL, true),
        (PIXEL, NON_PIXEL | PIXEL, true),
        (NON_PIXEL | PIXEL, PIXEL, false),
        (PIXEL, COPY_SOURCE, false),
        (PIXEL, COPY_DEST, false),
        (COPY_DEST, PIXEL, false),
    ] {
        let list = host.new_list().unwrap();
        title.copy().state.store(from, std::sync::atomic::Ordering::Relaxed);
        crate::list::ensure_state(&list, title.texture, to);
        let work = list.prelude_work(&[]).unwrap();
        assert_eq!(work.named, [key(&title.copy())]);
        assert_eq!(work.stays(), !front, "{from:#x} {to:#x}");
        let ahead = if front { Put::Front } else { Put::Before };
        assert_eq!(places(&work, work.named[0]), (ahead, Put::Before));
        drop(work);
        list.close();
    }
    // One of two that does not widen keeps both.
    let other = Title::new(2);
    title.copy().state.store(PIXEL, std::sync::atomic::Ordering::Relaxed);
    other.copy().state.store(PIXEL, std::sync::atomic::Ordering::Relaxed);
    let list = host.new_list().unwrap();
    crate::list::ensure_state(&list, title.texture, NON_PIXEL | PIXEL);
    crate::list::ensure_state(&list, other.texture, NON_PIXEL);
    assert!(list.prelude_work(&[]).unwrap().stays());
    list.close();
}

/// The states themselves: target, unordered access, depth write, copy and
/// resolve destinations, and the common state are none to widen from or to.
#[test]
fn states_written_in_do_not_widen() {
    const READS: u32 = 0x1 | 0x2 | 0x20 | 0x40 | 0x80 | 0x200 | 0x800 | 0x2000;
    for read in (0..32).map(|b| 1 << b).filter(|b| READS & b != 0) {
        assert!(widens(read, READS) && widens(read, read));
        assert!(!widens(READS, read));
        assert!(!widens(0, read) && !widens(read, 0));
        for written in [0x4, 0x8, 0x10, 0x400, 0x1000] {
            assert!(!widens(written, read | written) && !widens(read, read | written) && !widens(written, written));
        }
    }
}

/// A depth texture with a twin: a list that only reads the depth texture
/// names both sides (it may have the twin copied before it), and so does its
/// prelude when it copies, which stays.
#[test]
fn a_twins_sides_are_named() {
    let Some(host) = super::super::host() else { return };
    let properties = D3D12_HEAP_PROPERTIES { Type: D3D12_HEAP_TYPE_DEFAULT, ..Default::default() };
    let desc = D3D12_RESOURCE_DESC {
        Dimension: D3D12_RESOURCE_DIMENSION_TEXTURE2D,
        Width: 4,
        Height: 4,
        DepthOrArraySize: 1,
        MipLevels: 1,
        Format: windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_D32_FLOAT,
        SampleDesc: windows::Win32::Graphics::Dxgi::Common::DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
        Flags: D3D12_RESOURCE_FLAG_ALLOW_DEPTH_STENCIL | D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS,
        ..Default::default()
    };
    let (null, mut depth) = (std::ptr::null(), std::ptr::null());
    let made = crate::resource::create_committed(
        null,
        std::ptr::from_ref(&properties).cast(),
        0,
        std::ptr::from_ref(&desc).cast(),
        0x10,
        null.cast(),
        &crate::resource::PAGEABLE_IIDS[0],
        &mut depth,
    );
    assert_eq!(made, 0);
    let Some(twin) = crate::resource::twin(depth) else {
        return; // twins are turned off
    };
    let copy = crate::resource::host_copy(depth).unwrap();
    let mut sides = [key(&copy), key(&twin.colour)];
    sides.sort();
    let list = host.new_list().unwrap();
    assert!(list.twin_use(depth, false, false));
    let mut touches = list.touches();
    touches.sort();
    assert_eq!(touches, sides);
    // The depth texture lacks what the twin was written.
    twin.behind.store(1, std::sync::atomic::Ordering::Relaxed);
    let work = list.prelude_work(&[]).unwrap();
    assert_eq!(work.syncs.len(), 1);
    let mut named = work.named.clone();
    named.sort();
    assert_eq!(named, sides);
    assert!(!work.pinned() && work.stays());
    assert_eq!(places(&work, sides[0]), (Put::Before, Put::Before));
    drop(work);
    list.close();
    // A move that would widen stays behind a list that names a side.
    let mut fronts = Fronts::default();
    fronts.part();
    fronts.laid(touches);
    for side in sides {
        assert_eq!(fronts.put(true, &[side], false), Put::Before);
    }
}
