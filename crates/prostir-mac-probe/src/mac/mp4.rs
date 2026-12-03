//! The saved video as an MP4 file that QuickTime Player opens with a double click: the
//! HEVC frames as VideoToolbox gives them (each NAL unit after its length), one track,
//! one chunk, every frame the same length.

/// The encoded frames, kept in order.
#[derive(Default)]
pub struct Video {
    /// The `hvcC` box's content (the parameter sets), from the first frame's format.
    pub hvcc: Option<Vec<u8>>,
    /// Every frame's bytes, one after another.
    pub data: Vec<u8>,
    /// Each frame's size in bytes.
    pub sizes: Vec<u32>,
    /// The numbers (from 1) of the frames a player can start at.
    pub sync: Vec<u32>,
}

/// A box: its size, its type, its content.
fn bx(kind: [u8; 4], body: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(body.len() + 8);
    out.extend_from_slice(
        &u32::try_from(body.len() + 8)
            .unwrap_or(u32::MAX)
            .to_be_bytes(),
    );
    out.extend_from_slice(&kind);
    out.extend_from_slice(body);
    out
}

/// A full box: a box whose content starts with a version and flags.
fn full(kind: [u8; 4], flags: u32, body: &[u8]) -> Vec<u8> {
    let mut content = flags.to_be_bytes().to_vec();
    content.extend_from_slice(body);
    bx(kind, &content)
}

/// Big-endian words, one after another.
fn words(values: &[u32]) -> Vec<u8> {
    values.iter().flat_map(|v| v.to_be_bytes()).collect()
}

/// The identity matrix of `mvhd` and `tkhd`.
const MATRIX: [u32; 9] = [0x0001_0000, 0, 0, 0, 0x0001_0000, 0, 0, 0, 0x4000_0000];

/// The whole file; `None` without frames or parameter sets.
pub fn file(video: &Video, (w, h): (usize, usize), fps: u32) -> Option<Vec<u8>> {
    let hvcc = video.hvcc.as_ref()?;
    if video.sizes.is_empty() {
        return None;
    }
    let count = u32::try_from(video.sizes.len()).ok()?;
    let (w16, h16) = (u16::try_from(w).ok()?, u16::try_from(h).ok()?);

    let ftyp = bx(
        *b"ftyp",
        &[b"isom".as_slice(), &words(&[0x200]), b"isomiso2mp41"].concat(),
    );
    // The frames start right after the `mdat` box's 8-byte header.
    let offset = u32::try_from(ftyp.len() + 8).ok()?;

    let mvhd = full(
        *b"mvhd",
        0,
        &[
            words(&[0, 0, fps, count, 0x0001_0000]),
            // Volume 1.0, then reserved.
            vec![0x01, 0x00, 0, 0],
            words(&[0, 0]),
            words(&MATRIX),
            words(&[0; 6]),
            // The next track's ID.
            words(&[2]),
        ]
        .concat(),
    );
    let tkhd = full(
        *b"tkhd",
        // Enabled, in the movie.
        3,
        &[
            words(&[0, 0, 1, 0, count, 0, 0]),
            // Layer, alternate group, volume, reserved.
            vec![0; 8],
            words(&MATRIX),
            words(&[u32::from(w16) << 16, u32::from(h16) << 16]),
        ]
        .concat(),
    );
    let mdhd = full(
        *b"mdhd",
        0,
        // Language "und", packed.
        &[words(&[0, 0, fps, count]), vec![0x55, 0xC4, 0, 0]].concat(),
    );
    let hdlr = full(
        *b"hdlr",
        0,
        &[
            words(&[0]),
            b"vide".to_vec(),
            words(&[0; 3]),
            b"VideoHandler\0".to_vec(),
        ]
        .concat(),
    );
    let vmhd = full(*b"vmhd", 1, &[0; 8]);
    let dinf = bx(
        *b"dinf",
        &full(*b"dref", 0, &[words(&[1]), full(*b"url ", 1, &[])].concat()),
    );

    let entry = [
        // Reserved, then the data reference index.
        vec![0, 0, 0, 0, 0, 0, 0, 1],
        // Pre-defined and reserved.
        vec![0; 16],
        [w16.to_be_bytes(), h16.to_be_bytes()].concat(),
        // 72 dpi both ways, reserved, one frame per sample.
        words(&[0x0048_0000, 0x0048_0000, 0]),
        vec![0, 1],
        // No compressor name.
        vec![0; 32],
        // Depth 24, pre-defined -1.
        vec![0x00, 0x18, 0xFF, 0xFF],
        bx(*b"hvcC", hvcc),
    ]
    .concat();
    let stsd = full(*b"stsd", 0, &[words(&[1]), bx(*b"hvc1", &entry)].concat());
    let stts = full(*b"stts", 0, &words(&[1, count, 1]));
    let mut sync = vec![u32::try_from(video.sync.len()).ok()?];
    sync.extend_from_slice(&video.sync);
    let stss = full(*b"stss", 0, &words(&sync));
    let stsc = full(*b"stsc", 0, &words(&[1, 1, count, 1]));
    let mut sizes = vec![0, count];
    sizes.extend_from_slice(&video.sizes);
    let stsz = full(*b"stsz", 0, &words(&sizes));
    let stco = full(*b"stco", 0, &words(&[1, offset]));

    let stbl = bx(*b"stbl", &[stsd, stts, stss, stsc, stsz, stco].concat());
    let minf = bx(*b"minf", &[vmhd, dinf, stbl].concat());
    let mdia = bx(*b"mdia", &[mdhd, hdlr, minf].concat());
    let trak = bx(*b"trak", &[tkhd, mdia].concat());
    let moov = bx(*b"moov", &[mvhd, trak].concat());

    Some([ftyp, bx(*b"mdat", &video.data), moov].concat())
}
