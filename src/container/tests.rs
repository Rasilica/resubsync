use super::*;

/// Seconds of an AC-3 frame at 48 kHz.
const FRAME: f64 = 0.032;
const COUNT: u32 = 20_000;

/// An AC-3 frame of 256 bytes with nothing but its number inside.
fn frame(number: u32) -> Vec<u8> {
    let mut frame = vec![0x55; 256];
    frame[..8].copy_from_slice(&[0x0b, 0x77, 0, 0, 8, 8 << 3, 2 << 5, 0]);
    frame[8..12].copy_from_slice(&number.to_be_bytes());
    frame
}

/// Reads windows from everywhere in `file` and expects every frame at its time.
fn check(file: Vec<u8>) {
    let source = || Ok(Box::new(io::Cursor::new(file.clone())) as Box<dyn MediaSource>);
    let mut container = open(&source, "").unwrap();
    assert_eq!(container.tracks().len(), 1);
    assert_eq!(container.tracks()[0].codec, CODEC_ID_AC3);
    let length = f64::from(COUNT) * FRAME;
    assert!((container.seconds().unwrap() - length).abs() < 1., "{:?}", container.seconds());
    for from in [0., 340., 98., 600., 18., 620.] {
        let to = from + 22.;
        let packets = container.read(0, from, to);
        let numbers: Vec<_> = packets
            .iter()
            .map(|(time, packet)| {
                let number = u32::from_be_bytes(packet.data[8..12].try_into().unwrap());
                assert_eq!(packet.data[..], frame(number)[..]);
                assert!((time - f64::from(number) * FRAME).abs() < 0.002, "{number} at {time}");
                number
            })
            .collect();
        let first = (from / FRAME).ceil() as u32;
        let last = ((to / FRAME).ceil() as u32).min(COUNT) - 1;
        assert!(numbers[0] <= first + 1, "{} at {from}", numbers[0]);
        assert!(numbers[numbers.len() - 1].abs_diff(last) <= 1, "until {to}");
        assert!(numbers.windows(2).all(|n| n[1] == n[0] + 1), "gap after {from}");
    }
}

/// A packet of an elementary stream that is `time` seconds after a start just before the
/// timestamps wrap around.
fn pes(id: u8, time: f64, data: &[u8]) -> Vec<u8> {
    let stamp = (WRAP - 9_000_000 + (time * 90_000.).round() as i64).rem_euclid(WRAP);
    let part = |shift: i64| (stamp >> shift) as u8;
    let stamp = [part(30) << 1 | 0x21, part(22), part(15) << 1 | 1, part(7), part(0) << 1 | 1];
    let length = ((data.len() + 8) as u16).to_be_bytes();
    [&[0, 0, 1, id, length[0], length[1], 0x80, 0x80, 5], &stamp[..], data].concat()
}

/// Audio and video packets as they come in a film: the second half of the video takes much
/// more space, and the sound comes half a second behind the picture.
fn packets(frames_each: u32, audio: impl Fn(&[u8]) -> Vec<u8>) -> Vec<(u16, Vec<u8>)> {
    let mut packets = Vec::new();
    for i in (0..COUNT).step_by(frames_each as usize) {
        let time = f64::from(i) * FRAME;
        let size = if i < COUNT / 2 { 500 } else { 1900 + i as usize % 97 };
        packets.push((time, 0x100, pes(0xe0, time, &vec![0x33; size])));
        let frames: Vec<u8> = (i..i + frames_each).flat_map(frame).collect();
        packets.push((time + 0.5, 0x101, pes(0xbd, time, &audio(&frames))));
    }
    packets.sort_by(|a, b| a.0.total_cmp(&b.0));
    packets.into_iter().map(|(_, pid, packet)| (pid, packet)).collect()
}

fn transport_stream(streams: &[u8], packets: Vec<(u16, Vec<u8>)>) -> Vec<u8> {
    let table = |id: u8, body: &[u8]| {
        let length = body.len() as u8 + 9;
        let mut table = [&[id, 0xb0, length, 0, 1, 0xc1, 0, 0], body].concat();
        let crc = table.iter().fold(!0u32, |crc, &byte| {
            (0..8).fold(crc ^ u32::from(byte) << 24, |crc, _| {
                crc << 1 ^ if crc >> 31 == 1 { 0x04c1_1db7 } else { 0 }
            })
        });
        table.extend(crc.to_be_bytes());
        [&[0][..], &table].concat()
    };
    let programs = table(0, &[0, 1, 0xf0, 0]);
    let streams = table(2, &[&[0xe1, 0], streams].concat());
    let mut file = Vec::new();
    let mut counters = [0u8; 0x1001];
    let mut write = |pid: u16, data: &[u8]| {
        for (i, part) in data.chunks(184).enumerate() {
            let counter = &mut counters[usize::from(pid)];
            let start = if i == 0 { 0x40 } else { 0 };
            let padding = 184 - part.len();
            let control = if padding > 0 { 0x30 } else { 0x10 } | *counter & 15;
            *counter = counter.wrapping_add(1);
            file.extend([0x47, start | (pid >> 8) as u8, pid as u8, control]);
            if padding > 0 {
                file.push(padding as u8 - 1);
                file.extend([0].iter().chain(&[0xff; 184]).take(padding - 1));
            }
            file.extend(part);
        }
    };
    for (i, (pid, packet)) in packets.into_iter().enumerate() {
        if i % 8 == 0 {
            write(0, &programs);
            write(0x1000, &streams);
        }
        write(pid, &packet);
    }
    file
}

#[test]
fn finds_times_in_a_transport_stream() {
    let streams = [0xf0, 0, 0x1b, 0xe1, 0, 0xf0, 0, 0x81, 0xe1, 1, 0xf0, 0];
    check(transport_stream(&streams, packets(4, <[u8]>::to_vec)));
}

#[test]
fn finds_the_ac3_beside_the_truehd_of_a_blu_ray() {
    let blu_ray = [0xf0, 6, 5, 4, b'H', b'D', b'M', b'V'];
    let streams = [&blu_ray[..], &[0x1b, 0xe1, 0, 0xf0, 0, 0x83, 0xe1, 1, 0xf0, 0]].concat();
    let lossless = |(pid, packet): (u16, Vec<u8>)| {
        let beside = (pid == 0x101).then(|| (pid, [&packet[..14], &[0x55; 700]].concat()));
        [Some((pid, packet)), beside].into_iter().flatten()
    };
    let packets = packets(1, <[u8]>::to_vec).into_iter().flat_map(lossless).collect();
    check(transport_stream(&streams, packets));
}

#[test]
fn finds_times_in_a_program_stream() {
    let pack = [0, 0, 1, 0xba, 0x44, 0, 4, 0, 4, 1, 0, 0, 3, 0xf8];
    let packets = packets(4, |frames| [&[0x80, 4, 0, 1], frames].concat());
    check(packets.into_iter().flat_map(|(_, packet)| [&pack, &packet[..]].concat()).collect());
}

#[test]
fn finds_frames_across_the_chunks_of_an_avi() {
    let chunk = |name: &[u8; 4], data: &[u8]| {
        let length = (data.len() as u32).to_le_bytes();
        [&name[..], &length, data, &[0; 1][..data.len() % 2]].concat()
    };
    let sound: Vec<u8> = (0..COUNT).flat_map(frame).collect();
    let numbers = |numbers: &[u32]| numbers.iter().flat_map(|n| n.to_le_bytes()).collect();
    let main: Vec<u8> = numbers(&[40_000, 0, 0, 0, 0, 0, 1, 0, 0, 0, 0, 0, 0, 0]);
    let times: Vec<u8> = numbers(&[0, 0, 0, 1, 8000, 0, sound.len() as u32, 0, 0, 1, 0, 0]);
    let header = [b"auds\0\0\0\0", &times[..]].concat();
    let format = [0x2000u16, 2, 48_000, 0, 8000, 0, 1, 0, 0].map(u16::to_le_bytes).concat();
    let stream = [b"strl", &chunk(b"strh", &header)[..], &chunk(b"strf", &format)].concat();
    let headers = [b"hdrl", &chunk(b"avih", &main)[..], &chunk(b"LIST", &stream)].concat();
    let data: Vec<u8> = sound.chunks(1001).flat_map(|c| chunk(b"00wb", c)).collect();
    let body = [b"movi", &data[..]].concat();
    let file = [b"AVI ", &chunk(b"LIST", &headers)[..], &chunk(b"LIST", &body)].concat();
    check(chunk(b"RIFF", &file));
}
