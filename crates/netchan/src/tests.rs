use super::*;

fn msg_stream(n: usize, seed: u8) -> BitWriter {
    let mut w = BitWriter::new();
    for i in 0..n {
        w.write_ubits(4, NETMSG_TYPE_BITS);
        w.write_cstr(&format!("cmd {} {}", seed, i));
    }
    w
}

fn pump(a: &mut NetChannel, b: &mut NetChannel, loss_pct: u32, rounds: usize) -> (Vec<Received>, Vec<Received>) {
    let mut ra = Vec::new();
    let mut rb = Vec::new();
    let mut seed = 0x1234_5678u32;
    let mut lose = move || {
        seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
        (seed >> 16) % 100 < loss_pct
    };
    for _ in 0..rounds {
        let p = a.transmit(None);
        if !lose() {
            if let Ok(inc) = b.process(&p) {
                rb.extend(inc.reliable);
            }
        }
        let q = b.transmit(None);
        if !lose() {
            if let Ok(inc) = a.process(&q) {
                ra.extend(inc.reliable);
            }
        }
    }
    (ra, rb)
}

#[test]
fn reliable_small_roundtrip() {
    let mut a = NetChannel::new(77);
    let mut b = NetChannel::new(77);
    let m = msg_stream(5, 1);
    a.queue_reliable_bits(&m);
    let (_, rb) = pump(&mut a, &mut b, 0, 4);
    assert_eq!(rb.len(), 1);
    match &rb[0] {
        Received::Messages(d) => {
            let mut r = BitReader::new(d);
            assert_eq!(r.read_ubits(6).unwrap(), 4);
            assert_eq!(r.read_cstr(64).unwrap(), "cmd 1 0");
        }
        _ => panic!(),
    }
    assert!(!a.has_pending_reliable());
}

#[test]
fn large_fragmented_with_loss() {
    let mut a = NetChannel::new(5);
    let mut b = NetChannel::new(5);
    a.compress_min = usize::MAX;
    let mut w = BitWriter::new();
    let payload: Vec<u8> = (0..200_000u32).map(|i| (i.wrapping_mul(2654435761) >> 7) as u8).collect();
    w.write_bytes(&payload);
    a.queue_reliable_bits(&w);
    a.queue_file("user_custom/aa/bb.dat", payload[..50_000].to_vec());
    let (_, rb) = pump(&mut a, &mut b, 25, 600);
    let msgs: Vec<_> = rb.iter().filter_map(|r| if let Received::Messages(d) = r { Some(d) } else { None }).collect();
    let files: Vec<_> = rb.iter().filter_map(|r| if let Received::File { info, data } = r { Some((info, data)) } else { None }).collect();
    assert_eq!(msgs.len(), 1);
    assert_eq!(&msgs[0][..payload.len()], &payload[..]);
    assert_eq!(files.len(), 1);
    assert_eq!(files[0].0.name, "user_custom/aa/bb.dat");
    assert_eq!(files[0].1, &payload[..50_000]);
    assert!(!a.has_pending_reliable());
}

#[test]
fn compressed_transfer() {
    let mut a = NetChannel::new(1);
    let mut b = NetChannel::new(1);
    let mut w = BitWriter::new();
    for i in 0..5000 {
        w.write_cstr(&format!("model/props_c17/oildrum{:03}.mdl", i % 50));
    }
    let expect = w.as_bytes().to_vec();
    a.queue_reliable_bits(&w);
    let (_, rb) = pump(&mut a, &mut b, 0, 50);
    match &rb[0] {
        Received::Messages(d) => assert_eq!(&d[..expect.len()], &expect[..]),
        _ => panic!(),
    }
}

#[test]
fn padding_and_flags_match_stock_rules() {
    let mut a = NetChannel::new(0xb7dd47d2);
    let p = a.transmit(None);
    assert_eq!(p.len(), 17);
    assert_eq!(p[8] & 0x20, 0x20);
    let mut b = NetChannel::new(0xb7dd47d2);
    let inc = b.process(&p).unwrap();
    assert!(inc.unreliable_end_bit - inc.unreliable_start_bit < 8);
}

#[test]
fn rejects_wrong_challenge_and_stale() {
    let mut a = NetChannel::new(1);
    let mut b = NetChannel::new(2);
    let p = a.transmit(None);
    assert!(matches!(b.process(&p), Err(NetError::Challenge)));
    let mut c = NetChannel::new(1);
    assert!(c.process(&p).is_ok());
    assert!(matches!(c.process(&p), Err(NetError::Stale(..))));
}

/// A packet that opens a transfer of `total` bytes and carries none of it.
fn header_only(from: &mut NetChannel, total: u32) -> Vec<u8> {
    let mut pkt = from.transmit(None)[..17].to_vec();
    let mut w = BitWriter::new();
    w.write_ubits(0, SUBCHANNEL_BITS);
    w.write_bit(true);
    w.write_bit(true);
    w.write_ubits(0, START_FRAGMENT_BITS);
    w.write_ubits(1, NUM_FRAGMENT_BITS);
    w.write_bit(false);
    w.write_bit(false);
    w.write_ubits(total, SIZE_BITS);
    pkt[8] = FLAG_CHALLENGE | FLAG_RELIABLE;
    pkt.extend_from_slice(w.as_bytes());
    let sum = short_checksum(&pkt[11..]);
    pkt[9..11].copy_from_slice(&sum.to_le_bytes());
    pkt
}

#[test]
fn an_announced_size_costs_nothing_and_has_a_limit() {
    let mut a = NetChannel::new(1);
    let mut b = NetChannel::new(1);
    let t = Instant::now();
    for _ in 0..2000 {
        let p = header_only(&mut a, MAX_TRANSFER_SIZE as u32);
        assert!(matches!(b.process(&p), Err(NetError::Fragment("chunk truncated"))));
    }
    assert!(t.elapsed().as_secs() < 5, "2000 headers of 256 MB took {:?}", t.elapsed());
    b.max_incoming = 1 << 20;
    let p = header_only(&mut a, (1 << 20) + 1);
    assert!(matches!(b.process(&p), Err(NetError::Fragment("bad transfer size"))));
    // A block in one piece that decompresses to more than the limit.
    let mut c = NetChannel::new(1);
    let mut w = BitWriter::new();
    w.write_bytes(&vec![7u8; 2 << 20]);
    c.queue_reliable_bits(&w);
    let mut d = NetChannel::new(1);
    d.max_incoming = 1 << 20;
    let (_, got) = pump(&mut c, &mut d, 0, 100);
    assert!(got.is_empty());
}

#[test]
fn players_who_download_the_same_file_share_it() {
    let share = FileShare::default();
    let map: Vec<u8> = (0..300_000u32).map(|i| (i / 7) as u8).collect();
    let reads = std::sync::atomic::AtomicUsize::new(0);
    let ask = |id: u32, data: &[u8]| {
        let read = || {
            reads.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            Some(Cow::Owned(data.to_vec()))
        };
        share.prepare("maps/a.bsp", id, 1024, FRAG_SIZE, read).unwrap()
    };
    let files: Vec<PreparedFile> = std::thread::scope(|s| {
        let jobs: Vec<_> = (0..8u32).map(|id| s.spawn({ let (ask, map) = (&ask, &map); move || ask(id, map) })).collect();
        jobs.into_iter().map(|j| j.join().unwrap()).collect()
    });
    assert_eq!(reads.into_inner(), 8, "the file is compared with the disk for each player");
    assert!(files.iter().all(|f| Arc::ptr_eq(&f.0.payload, &files[0].0.payload)), "one copy for everyone");
    assert!(files[0].size() < map.len());
    let mut ids: Vec<u32> = files.iter().map(|f| f.0.file.as_ref().unwrap().transfer_id).collect();
    ids.sort();
    assert_eq!(ids, (0..8).collect::<Vec<_>>(), "each with its own transfer");

    // The file changes on disk while the players still receive the old one.
    let newer = vec![5u8; 200_000];
    let other = share.prepare("maps/a.bsp", 9, 1024, FRAG_SIZE, || Some(newer.as_slice().into())).unwrap();
    assert!(!Arc::ptr_eq(&other.0.payload, &files[0].0.payload));
    let (mut a, mut b) = (NetChannel::new(1), NetChannel::new(1));
    a.queue_prepared_file(other);
    a.queue_prepared_file(files.into_iter().next().unwrap());
    let (_, rb) = pump(&mut a, &mut b, 10, 600);
    let got: Vec<&Vec<u8>> = rb.iter().filter_map(|r| if let Received::File { data, .. } = r { Some(data) } else { None }).collect();
    assert_eq!(got.len(), 2);
    assert!(got[0] == &newer && got[1] == &map);

    // Nothing stays once everyone has it, and a file that is gone is refused.
    assert!(share.prepare("maps/b.bsp", 10, 1024, FRAG_SIZE, || None).is_none());
    drop(a);
    assert!(share.prepare("maps/c.bsp", 11, 1024, FRAG_SIZE, || None).is_none());
    assert_eq!(share.0.lock().unwrap().len(), 1, "only the last name asked");
}
