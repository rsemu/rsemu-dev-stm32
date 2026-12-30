//! What the camera interface latches, packs and flags, against a sensor whose
//! every sample is known — and, with `st.dma`, that a frame lands in memory
//! on the request line alone.

use super::*;

use alloc::vec;
use alloc::vec::Vec;

use rsemu_core::space::RegionKind;
use rsemu_core::state::{MachineShape, Migrations, StateReader, StateWriter};
use rsemu_core::sync::AtomicU32;
use rsemu_core::wire::{Wire, WireSink};
use rsemu_dev_periph::camera::dvp::{CameraSensor, DvpTiming};

/// A sensor that sends what it is told to.
#[derive(Debug, Default)]
struct Fake(Mutex<Option<Arc<DvpFrame>>>);

impl CameraSensor for Fake {
    fn frame(&self) -> Option<Arc<DvpFrame>> {
        self.0.lock().clone()
    }
}

/// Four lines of eight samples, `line * 16 + column`, four `PIXCLK`s of
/// horizontal blanking and two lines of vertical: a line is 12 ticks and a
/// frame 72.
fn frame_of(timing: DvpTiming) -> DvpFrame {
    let lines = (0..4u16)
        .map(|y| (0..8u16).map(|x| y * 16 + x).collect())
        .collect();
    DvpFrame::new(timing, 8, lines, false)
}

/// `ENABLE`, with `VSPOL` saying what the fake sensor does: `VSYNC` high in
/// the blanking.
const ON: u32 = CR_ENABLE | CR_VSPOL;

const L: u64 = 12;
const FRAME: u64 = 72;

fn rig_with(timing: DvpTiming, variant: Variant) -> (Dcmi, Arc<Fake>) {
    let port = Arc::new(DvpPort::new());
    let fake = Arc::new(Fake::default());
    *fake.0.lock() = Some(Arc::new(frame_of(timing)));
    port.plug(Arc::clone(&fake) as Arc<dyn CameraSensor>);
    (Dcmi::with_port(variant, port), fake)
}

fn rig() -> (Dcmi, Arc<Fake>) {
    rig_with(DvpTiming::new(4, 2), Variant::F4)
}

fn ops(dev: &Dcmi) -> Arc<dyn MemOps> {
    match dev.region("").expect("a register block").kind() {
        RegionKind::Io(o) => Arc::clone(o),
        other => panic!("expected an io region, got {other:?}"),
    }
}

fn poke(dev: &Dcmi, offset: u64, value: u32) {
    ops(dev)
        .write(offset, &value.to_le_bytes(), MemAttrs::DEFAULT)
        .expect("a word write");
}

fn peek_with(dev: &Dcmi, offset: u64, attrs: MemAttrs) -> u32 {
    let mut buf = [0u8; 4];
    ops(dev).read(offset, &mut buf, attrs).expect("a word read");
    u32::from_le_bytes(buf)
}

fn peek(dev: &Dcmi, offset: u64) -> u32 {
    peek_with(dev, offset, MemAttrs::DEFAULT)
}

/// The words an 8-bit interface packs from `bytes`.
fn words(bytes: &[u8]) -> Vec<u32> {
    bytes
        .chunks(4)
        .map(|c| {
            let mut w = [0u8; 4];
            w[..c.len()].copy_from_slice(c);
            u32::from_le_bytes(w)
        })
        .collect()
}

fn whole_frame() -> Vec<u8> {
    (0..4u8)
        .flat_map(|y| (0..8u8).map(move |x| y * 16 + x))
        .collect()
}

/// Run to `tick`, draining `DR` like a CPU polling `FNE`, one tick at a time.
fn poll_until(dev: &Dcmi, tick: u64) -> Vec<u32> {
    let mut got = Vec::new();
    let mut t = dev.current_tick();
    while t < tick {
        t += 1;
        dev.advance_to(t);
        while peek(dev, R_SR) & SR_FNE != 0 {
            got.push(peek(dev, R_DR));
        }
    }
    got
}

#[test]
fn a_snapshot_by_cpu_reads_the_frame_word_by_word_and_clears_capture() {
    let (d, _) = rig();
    poke(&d, R_CR, ON | CR_CAPTURE | CR_CM);
    // The first frame starts after the vertical blanking ENABLE lands in.
    let start = 2 * L;
    assert_eq!(d.next_event_tick(), Some(start));
    let got = poll_until(&d, start + FRAME);
    assert_eq!(got, words(&whole_frame()));
    let ris = peek(&d, R_RIS);
    assert_ne!(ris & IT_FRAME, 0);
    assert_ne!(ris & IT_VSYNC, 0);
    assert_ne!(ris & IT_LINE, 0);
    assert_eq!(ris & (IT_OVR | IT_ERR), 0);
    assert_eq!(
        peek(&d, R_CR) & CR_CAPTURE,
        0,
        "one frame, then CAPTURE clears"
    );
    // And no second frame.
    assert!(poll_until(&d, start + 3 * FRAME).is_empty());
}

#[test]
fn clearing_capture_waits_for_an_armed_or_running_snapshot() {
    let end = 2 * L + 4 * L; // JPEG ends at VSYNC.
    for stop in [1, 3 * L] {
        let (d, _) = rig_with(DvpTiming::new(4, 2), Variant::F7);
        let cr = ON | CR_CM | CR_JPEG;
        poke(&d, R_CR, cr | CR_CAPTURE);
        let mut got = poll_until(&d, stop);
        poke(&d, R_CR, cr);
        assert_eq!(peek(&d, R_CR), cr | CR_CAPTURE);
        got.extend(poll_until(&d, end - 1));
        assert_eq!(peek(&d, R_CR), cr | CR_CAPTURE);
        assert_eq!(peek(&d, R_RIS) & IT_FRAME, 0);
        d.advance_to(end);
        assert_eq!(peek(&d, R_CR), cr);
        assert_ne!(peek(&d, R_RIS) & IT_FRAME, 0);
        assert_eq!(got, words(&whole_frame()));
        assert!(poll_until(&d, end + FRAME).is_empty());
    }
}

#[test]
fn the_ninth_word_on_a_full_fifo_is_an_overrun_and_the_frame_is_dropped() {
    let (d, _) = rig();
    poke(&d, R_IER, IT_OVR);
    // Ten bits a sample: sixteen words a frame, two samples each, so word k
    // completes on line k/4 after its sample 2*(k%4)+1.
    poke(&d, R_CR, ON | CR_CAPTURE | CR_CM | (0b01 << CR_EDM_SHIFT));
    let start = 2 * L;
    let ninth = start + 2 * L + 2;
    assert_eq!(d.next_event_tick(), Some(start));
    d.advance_to(start);
    assert_eq!(d.next_event_tick(), Some(ninth), "the overrun is an event");
    d.advance_to(ninth - 1);
    assert_eq!(d.fifo_level(), FIFO_WORDS);
    d.advance_to(ninth);
    assert_ne!(peek(&d, R_RIS) & IT_OVR, 0);
    assert_eq!(peek(&d, R_SR) & SR_FNE, 0, "flushed");
    assert_eq!(peek(&d, R_MIS), IT_OVR);
    d.advance_to(start + FRAME);
    assert_eq!(peek(&d, R_RIS) & IT_FRAME, 0, "no FRAME for a lost frame");
    assert_eq!(peek(&d, R_CR) & CR_CAPTURE, 0);
    poke(&d, R_ICR, IT_OVR);
    assert_eq!(peek(&d, R_RIS) & IT_OVR, 0);
}

#[test]
fn the_crop_window_and_ten_bit_packing() {
    let (d, _) = rig();
    // Lines 1 and 2, columns 2..5.
    poke(&d, R_CWSTRT, (1 << 16) | 2);
    poke(&d, R_CWSIZE, (1 << 16) | 3);
    poke(&d, R_CR, ON | CR_CAPTURE | CR_CM | CR_CROP);
    let got = poll_until(&d, 2 * L + FRAME);
    assert_eq!(got, words(&[18, 19, 20, 21, 34, 35, 36, 37]));

    let (d, _) = rig();
    poke(&d, R_CR, ON | CR_CAPTURE | CR_CM | (0b01 << CR_EDM_SHIFT));
    let got = poll_until(&d, 2 * L + FRAME);
    assert_eq!(got.len(), 16, "two samples a word");
    assert_eq!(got[0], 1 << 16, "the earlier sample low");
    assert_eq!(got[4], (17 << 16) | 16);
}

#[test]
fn a_polarity_that_disagrees_captures_the_blanking() {
    // The sensor's HREF is high for valid data; HSPOL = 1 says the opposite.
    let (d, _) = rig();
    poke(&d, R_CR, ON | CR_CAPTURE | CR_CM | CR_HSPOL);
    let got = poll_until(&d, 2 * L + FRAME);
    assert_eq!(got, vec![0; 4], "four lines of four blanking PIXCLKs");
    // VSPOL disagreeing: the two blanking lines.
    let (d, _) = rig();
    poke(&d, R_CR, ON | CR_CAPTURE | CR_CM);
    let (d2, _) = rig();
    poke(&d2, R_CR, CR_ENABLE | CR_CAPTURE | CR_CM);
    assert_eq!(poll_until(&d, 2 * L + FRAME).len(), 8);
    let got = poll_until(&d2, 2 * L + FRAME + 3 * L);
    assert_eq!(got, vec![0; 4], "two blanking lines of eight");
}

#[test]
fn embedded_codes_are_recognised_ignored_or_an_error() {
    let embedded = DvpTiming::new(4, 2).with_embedded(true);
    // FSC = 0xFF, LSC = 0x80, LEC = 0x9D, FEC = 0xFF: BT.656's active codes,
    // with frame boundaries taken from the blanking ones.
    let good = 0xff9d_80ff;
    let (d, _) = rig_with(embedded, Variant::F4);
    poke(&d, R_ESCR, good);
    poke(&d, R_ESUR, 0xffff_ffff);
    poke(&d, R_CR, ON | CR_CAPTURE | CR_CM | CR_ESS);
    assert_eq!(poll_until(&d, 2 * L + FRAME), words(&whole_frame()));

    // Codes the sensor never sends: nothing is seen, nothing flagged.
    let (d, _) = rig_with(embedded, Variant::F4);
    poke(&d, R_ESCR, 0xff11_22ff);
    poke(&d, R_ESUR, 0xffff_ffff);
    poke(&d, R_CR, ON | CR_CAPTURE | CR_CM | CR_ESS);
    assert!(poll_until(&d, 2 * L + FRAME).is_empty());
    assert_eq!(peek(&d, R_RIS), 0, "no VSYNC or LINE for an unseen frame");

    // A line start where the line end should be: out of order.
    let (d, _) = rig_with(embedded, Variant::F4);
    poke(&d, R_ESCR, 0xff00_9dff);
    poke(&d, R_ESUR, 0xffff_ffff);
    poke(&d, R_CR, ON | CR_CAPTURE | CR_CM | CR_ESS);
    d.advance_to(2 * L + 1);
    assert_ne!(peek(&d, R_RIS) & IT_ERR, 0);

    // A sensor not sending codes is silence to an ESS interface.
    let (d, _) = rig();
    poke(&d, R_ESCR, good);
    poke(&d, R_ESUR, 0xffff_ffff);
    poke(&d, R_CR, ON | CR_CAPTURE | CR_CM | CR_ESS);
    assert!(poll_until(&d, 2 * L + FRAME).is_empty());
}

#[test]
fn continuous_capture_honours_fcrc_and_a_late_stop() {
    let (d, _) = rig();
    // One frame in two.
    poke(&d, R_CR, ON | CR_CAPTURE | (0b01 << CR_FCRC_SHIFT));
    let got = poll_until(&d, 2 * L + 4 * FRAME);
    assert_eq!(got.len(), 2 * 8, "frames 0 and 2 of four");

    // Clearing CAPTURE mid-frame lets the frame finish.
    let (d, _) = rig();
    poke(&d, R_CR, ON | CR_CAPTURE);
    let mut got = poll_until(&d, 2 * L + 2 * L);
    poke(&d, R_CR, ON);
    assert_ne!(
        peek(&d, R_CR) & CR_CAPTURE,
        0,
        "still set until the frame ends"
    );
    got.extend(poll_until(&d, 2 * L + 3 * FRAME));
    assert_eq!(got, words(&whole_frame()));
    assert_eq!(peek(&d, R_CR) & CR_CAPTURE, 0);
}

#[test]
fn jpeg_mode_takes_every_valid_byte_and_flags_frame_at_vsync() {
    let port = Arc::new(DvpPort::new());
    let fake = Arc::new(Fake::default());
    let lines = vec![(0..8u16).collect::<Vec<_>>(), vec![100, 101, 102]];
    *fake.0.lock() = Some(Arc::new(
        DvpFrame::new(DvpTiming::new(4, 2), 8, lines, true).with_line_samples(8),
    ));
    port.plug(Arc::clone(&fake) as Arc<dyn CameraSensor>);
    let d = Dcmi::with_port(Variant::F4, port);
    poke(&d, R_CR, ON | CR_CAPTURE | CR_CM | CR_JPEG | CR_CROP);
    let start = 2 * L;
    let got = poll_until(&d, start + 2 * L - 1);
    assert_eq!(got, words(&[0, 1, 2, 3, 4, 5, 6, 7, 100, 101, 102]));
    assert_eq!(peek(&d, R_RIS) & IT_FRAME, 0, "not before VSYNC");
    d.advance_to(start + 2 * L);
    assert_ne!(peek(&d, R_RIS) & IT_FRAME, 0);
}

#[test]
fn f7_byte_and_line_select() {
    let (d, _) = rig_with(DvpTiming::new(4, 2), Variant::F7);
    // Every other line from the second, one byte in two from the second.
    poke(
        &d,
        R_CR,
        ON | CR_CAPTURE | CR_CM | CR_LSM | CR_OELS | (0b01 << CR_BSM_SHIFT) | CR_OEBS,
    );
    let got = poll_until(&d, 2 * L + FRAME);
    assert_eq!(got, words(&[17, 19, 21, 23, 49, 51, 53, 55]));
    // The F4 has no such bits.
    let (d, _) = rig();
    poke(&d, R_CR, ON | CR_LSM);
    assert_eq!(peek(&d, R_CR), ON);
}

/// Counts rising edges on a line.
#[derive(Debug, Default)]
struct Edges {
    rises: AtomicU32,
    high: AtomicBool,
}

impl WireSink for Edges {
    fn set_level(&self, _src: WireId, _line: u32, level: Level) {
        let was = self.high.swap(level.is_high(), Ordering::Relaxed);
        if !was && level.is_high() {
            self.rises.fetch_add(1, Ordering::Relaxed);
        }
    }
}

#[test]
fn line_and_vsync_interrupts_reach_the_irq_line() {
    let (d, _) = rig();
    let edges = Arc::new(Edges::default());
    let id = WireId(7);
    let wire = Wire::builder()
        .source(id)
        .sink(Arc::clone(&edges) as Arc<dyn WireSink>, 0)
        .build_shared();
    d.connect(pin::IRQ, WireSource::new(wire, id)).unwrap();
    poke(&d, R_IER, IT_LINE);
    poke(&d, R_CR, ON);
    let first_line_end = 2 * L + 8;
    assert_eq!(d.next_event_tick(), Some(2 * L), "the frame boundary");
    d.advance_to(2 * L);
    assert_eq!(
        d.next_event_tick(),
        Some(first_line_end),
        "LINE is enabled and clear"
    );
    d.advance_to(first_line_end);
    assert!(edges.high.load(Ordering::Relaxed));
    assert_eq!(peek(&d, R_MIS), IT_LINE);
    poke(&d, R_ICR, IT_LINE);
    assert!(!edges.high.load(Ordering::Relaxed));
    assert_eq!(d.next_event_tick(), Some(first_line_end + L));
    // SR follows the sync: between lines, then between frames.
    d.advance_to(2 * L + L - 1);
    assert_eq!(peek(&d, R_SR) & (SR_HSYNC | SR_VSYNC), SR_HSYNC);
    d.advance_to(2 * L + 4 * L + 1);
    assert_ne!(peek(&d, R_SR) & SR_VSYNC, 0);
    assert_eq!(edges.rises.load(Ordering::Relaxed), 2);
}

#[test]
fn a_debug_read_pops_nothing_and_a_silent_sensor_is_waited_for() {
    let (d, _) = rig();
    poke(&d, R_CR, ON | CR_CAPTURE | CR_CM);
    d.advance_to(2 * L + 5);
    let first = peek_with(&d, R_DR, MemAttrs::DEBUG);
    assert_eq!(peek_with(&d, R_DR, MemAttrs::DEBUG), first);
    assert_eq!(peek(&d, R_DR), first);
    assert_eq!(d.fifo_level(), 0);

    let (silent, sfake) = rig();
    *sfake.0.lock() = None;
    poke(&silent, R_CR, ON | CR_CAPTURE | CR_CM);
    poke(&silent, R_CR, ON | CR_CM);
    silent.advance_to(10 * SILENT_RETRY);
    assert_eq!(peek(&silent, R_RIS), 0);
    assert_ne!(peek(&silent, R_CR) & CR_CAPTURE, 0, "still waiting");
    poke(&silent, R_CR, 0);
    assert_eq!(peek(&silent, R_CR), 0, "disabling the interface cancels");
}

fn save(d: &Dcmi) -> Vec<u8> {
    let mut shape = MachineShape::new();
    shape.add_device("dcmi", CLASS.name).unwrap();
    let mut wr = StateWriter::new(shape);
    {
        let mut chunk = wr.chunk("dcmi", CLASS.name, CLASS.version).unwrap();
        d.save(&mut chunk).unwrap();
    }
    wr.to_vec().unwrap()
}

#[test]
fn a_snapshot_mid_capture_round_trips_and_goes_on_the_same() {
    let (d, _) = rig();
    poke(&d, R_IER, IT_FRAME);
    poke(&d, R_CR, ON | CR_CAPTURE | CR_CM);
    let mut got = poll_until(&d, 2 * L + 2 * L + 3);
    let bytes = save(&d);
    let (back, _) = rig();
    let reader = StateReader::new(&bytes).unwrap();
    let chunk = reader
        .load("dcmi", CLASS.name, CLASS.version, &Migrations::new())
        .unwrap();
    back.load(&mut chunk.reader()).unwrap();
    assert_eq!(save(&back), bytes);
    assert_eq!(back.next_event_tick(), d.next_event_tick());
    let rest_a = poll_until(&d, 2 * L + FRAME);
    let rest_b = poll_until(&back, 2 * L + FRAME);
    assert_eq!(rest_a, rest_b);
    got.extend(rest_a);
    assert_eq!(got, words(&whole_frame()));
    assert_eq!(save(&back), save(&d));
}

/// With `st.dma`: a stream on the request line moves the frame, served on
/// demand at each line end.
#[cfg(feature = "dev-stm32-dma")]
mod with_dma2 {
    use super::*;

    use crate::dma::{Dma, Variant as DmaVariant};
    use rsemu_core::space::{
        AddressSpace, RamStore, Region as MemRegion, RequesterId, UnassignedPolicy,
    };
    use rsemu_core::wire::WireIdAllocator;

    const RAM_BASE: u64 = 0x2000_0000;
    const DCMI_BASE: u64 = 0x5005_0000;

    const fn s_cr(s: u64) -> u64 {
        0x10 + 0x18 * s
    }

    fn pair() -> (Dcmi, Dma, Arc<AddressSpace>) {
        let (d, _) = rig();
        let space =
            Arc::new(AddressSpace::new("dmabus", 32).with_unassigned(UnassignedPolicy::FAULT));
        {
            let mut topo = space.topology();
            topo.map(
                Arc::new(MemRegion::ram("ram", Arc::new(RamStore::new(0x1000)))),
                RAM_BASE,
            )
            .unwrap();
            topo.map(d.region("").unwrap(), DCMI_BASE).unwrap();
        }
        let dma = Dma::with_variant(DmaVariant::Stream);
        dma.attach_bus(&space, RequesterId::ANONYMOUS);
        let ids = WireIdAllocator::new();
        let id = ids.alloc();
        let req = Device::sink(&dma, "req1c1", &[id]).unwrap();
        let wire = Arc::new(Wire::builder().source(id).sink(req.sink, req.line).build());
        d.connect(pin::DMA, WireSource::new(wire, id)).unwrap();
        d.announce(pin::DMA);
        (d, dma, space)
    }

    fn poke_dma(dma: &Dma, offset: u64, value: u32) {
        let ops = match Device::region(dma, "").unwrap().kind() {
            RegionKind::Io(o) => Arc::clone(o),
            _ => unreachable!(),
        };
        ops.write(offset, &value.to_le_bytes(), MemAttrs::DEFAULT)
            .unwrap();
    }

    #[test]
    fn a_frame_lands_in_memory_at_the_line_ends_on_the_request_alone() {
        let (d, dma, space) = pair();
        assert!(d.shared.on_demand(), "st.dma took the claim");
        // Stream 1, channel 1, peripheral to memory, words, MINC.
        poke_dma(&dma, s_cr(1) + 8, (DCMI_BASE + R_DR) as u32);
        poke_dma(&dma, s_cr(1) + 0x0c, RAM_BASE as u32);
        poke_dma(&dma, s_cr(1) + 4, 8);
        poke_dma(
            &dma,
            s_cr(1),
            (1 << 25) | (0b10 << 11) | (0b10 << 13) | (1 << 10) | 1,
        );
        poke(&d, R_CR, ON | CR_CAPTURE | CR_CM);
        let start = 2 * L;
        d.advance_to(start);
        assert_eq!(d.next_event_tick(), Some(start + 8), "the first line end");
        d.advance_to(start + 8);
        assert_eq!(dma.remaining(1), 6, "a line's two words, at its end");
        d.advance_to(start + FRAME);
        let mut buf = vec![0u8; 32];
        space
            .read_bytes(RAM_BASE, &mut buf, MemAttrs::DEBUG)
            .unwrap();
        assert_eq!(buf, whole_frame());
        assert_eq!(peek(&d, R_RIS) & (IT_FRAME | IT_OVR), IT_FRAME);
    }

    #[test]
    fn a_snapshot_unpacks_dcmi_words_into_a_byte_buffer() {
        let (d, dma, space) = pair();
        // DMA2 stream 1, PSIZE = word, MSIZE = byte, FIFO enabled.
        poke_dma(&dma, s_cr(1) + 8, (DCMI_BASE + R_DR) as u32);
        poke_dma(&dma, s_cr(1) + 0x0c, RAM_BASE as u32);
        poke_dma(&dma, s_cr(1) + 4, 8);
        poke_dma(&dma, s_cr(1) + 0x14, 7);
        poke_dma(&dma, s_cr(1), (1 << 25) | (2 << 11) | (1 << 10) | 1);
        let cr = ON | CR_CM | CR_JPEG;
        poke(&d, R_CR, cr | CR_CAPTURE);
        poke(&d, R_CR, cr);
        d.advance_to(2 * L + FRAME);
        let mut buf = [0u8; 32];
        space
            .read_bytes(RAM_BASE, &mut buf, MemAttrs::DEBUG)
            .unwrap();
        assert_eq!(dma.remaining(1), 0);
        assert_eq!(buf.as_slice(), whole_frame());
        assert_eq!(peek(&d, R_RIS) & (IT_FRAME | IT_OVR), IT_FRAME);
    }

    #[test]
    fn an_unarmed_stream_leaves_the_fifo_to_overflow_at_a_line_end() {
        let (d, _dma, _space) = pair();
        // Sixteen words: more than the FIFO holds.
        poke(&d, R_CR, ON | CR_CAPTURE | CR_CM | (0b01 << CR_EDM_SHIFT));
        d.advance_to(2 * L + FRAME);
        assert_ne!(peek(&d, R_RIS) & IT_OVR, 0);
        assert_eq!(peek(&d, R_RIS) & IT_FRAME, 0);
    }
}

/// A short VSYNC pulse, positive by default, and one short HREF. The
/// STM32H7 setup of rsemu/rsemu#314 leaves both polarity bits clear.
#[test]
fn ov2640_jpeg_uses_href_between_selected_vsync_edges() {
    use rsemu_bus::i2c::{Ack, Address, Direction};
    use rsemu_dev_periph::camera::{Image, Sensor};

    let bytes = [0xff, 0xd8, 0x11, 0x22, 0x33, 0xff, 0xd9];
    for (com10, polarity, offset) in [
        (0, 0, 4),
        (0, CR_VSPOL, 0),
        (2, 0, 0),
        (2, CR_VSPOL, 4),
        (0, CR_HSPOL, 4),
    ] {
        let sensor = Sensor::new(&Props::new().with("model", "ov2640")).unwrap();
        let target = sensor.slave();
        for (reg, byte) in [(0x15, com10), (0xff, 0), (0x05, 0), (0xda, 0x10)] {
            assert_eq!(
                target.address(Address::Seven(0x30), Direction::Write),
                Ack::Ack
            );
            assert_eq!(target.write(reg), Ack::Ack);
            assert_eq!(target.write(byte), Ack::Ack);
            target.stop();
        }
        sensor
            .core()
            .scene()
            .show(Some(Image::jpeg(4, 4, bytes.to_vec())));
        let frame = sensor.core().frame().unwrap();
        assert!(frame.jpeg);
        let line = frame.line_period();
        let blank = u64::from(frame.timing.v_blank) * line;
        let pulse = blank + line;
        let edge = pulse + offset * line;
        let port = Arc::new(DvpPort::new());
        port.plug(sensor.core().clone());
        let d = Dcmi::with_port(Variant::F7, port);
        poke(
            &d,
            R_CR,
            CR_ENABLE | CR_CM | CR_JPEG | CR_CAPTURE | polarity,
        );
        d.advance_to(blank);
        let got = poll_until(
            &d,
            if polarity & CR_HSPOL == 0 {
                pulse - 1
            } else {
                pulse
            },
        );
        if polarity & CR_HSPOL == 0 {
            assert_eq!(got, words(&bytes));
        } else {
            assert_eq!(got, words(&vec![0; frame.timing.h_blank as usize]));
        }
        d.advance_to(edge - 1);
        assert_eq!(peek(&d, R_RIS) & (IT_FRAME | IT_VSYNC | IT_OVR), 0);
        let saved = save(&d);
        let back = Dcmi::with_port(Variant::F7, Arc::new(DvpPort::new()));
        let reader = StateReader::new(&saved).unwrap();
        let chunk = reader
            .load("dcmi", CLASS.name, CLASS.version, &Migrations::new())
            .unwrap();
        back.load(&mut chunk.reader()).unwrap();
        assert_eq!(save(&back), saved);
        for dev in [&d, &back] {
            dev.advance_to(edge);
            assert_eq!(
                peek(dev, R_RIS) & (IT_FRAME | IT_VSYNC | IT_OVR),
                IT_FRAME | IT_VSYNC
            );
            assert_eq!(peek(dev, R_CR) & CR_CAPTURE, 0);
        }
    }
}

#[test]
fn a_level_sync_snapshot_keeps_its_original_boundary() {
    let (d, _) = rig();
    poke(&d, R_CR, ON | CR_CAPTURE | CR_CM);
    d.advance_to(2 * L + 1);
    let current = save(&d);
    let reader = StateReader::new(&current).unwrap();
    let (_, _, bytes) = reader.load_raw("dcmi").unwrap();
    let mut shape = MachineShape::new();
    shape.add_device("dcmi", CLASS.name).unwrap();
    let mut wr = StateWriter::new(shape);
    wr.raw_chunk("dcmi", CLASS.name, 1, &bytes[..bytes.len() - 5])
        .unwrap();
    let previous = wr.to_vec().unwrap();
    let mut steps = Migrations::new();
    migrations(&mut steps).unwrap();
    let old = StateReader::new(&previous).unwrap();
    let chunk = old.load("dcmi", CLASS.name, CLASS.version, &steps).unwrap();
    assert!(chunk.migrated());
    let (back, _) = rig();
    back.load(&mut chunk.reader()).unwrap();
    assert_eq!(save(&back), current);
}

#[test]
fn mixed_rows_keep_their_word_arrival_ticks_and_partial_words() {
    // A single word, four aligned words, and one split over two lines.
    // The split leaves a whole word at the tail. A 16-sample maximum
    // with four blank clocks puts each line 20 ticks after the previous.
    let timing = DvpTiming::new(4, 2);
    let (dev, _) = rig_with(timing, Variant::F7);
    let lines = [4, 16, 2, 6]
        .into_iter()
        .zip([0, 4, 20, 22])
        .map(|(count, start)| (start..start + count).map(|v| 0x300 | v).collect())
        .collect();
    let frame = DvpFrame::new(timing, 10, lines, false);
    let mut state = State::reset();
    state.regs.cr = ON | CR_CAPTURE;
    dev.shared.begin_frame(&mut state, Some(Arc::new(frame)));
    let cap = state.capture.unwrap();
    assert_eq!(cap.words, words(&(0..28u8).collect::<Vec<_>>()));
    for (i, tick) in [4, 24, 28, 32, 36, 62, 66].into_iter().enumerate() {
        assert_eq!(cap.arrival(i as u32), Some(tick));
        assert_eq!(cap.released(tick - 1), i as u32);
        assert_eq!(cap.released(tick), i as u32 + 1);
    }
    assert_eq!(cap.done, 66);
}

/// Selected bytes keep their original pixel clocks. In particular the last
/// byte of a word is sometimes halfway through the final selection group.
#[test]
fn byte_selection_preserves_pixel_clocks() {
    for (bsm, odd, positions) in [
        (1, false, &[0, 2, 4, 6][..]),
        (1, true, &[1, 3, 5, 7]),
        (2, false, &[0, 4]),
        (2, true, &[0, 4]),
        (3, false, &[0, 1, 4, 5]),
        (3, true, &[2, 3, 6, 7]),
    ] {
        // Exercise aligned runs, a crop origin, a partial last word and
        // words split over the blanking between rows.
        for (x, width) in [(0, 64), (3, 48), (2, 7), (5, 19), (1, 1)] {
            let timing = DvpTiming::new(4, 2);
            let (dev, _) = rig_with(timing, Variant::F7);
            let lines = (0..3u16)
                .map(|row| (0..64).map(|col| row * 64 + col).collect())
                .collect();
            let frame = DvpFrame::new(timing, 8, lines, false);
            let mut state = State::reset();
            state.regs.cr = ON | CR_CAPTURE | CR_CROP | (bsm << CR_BSM_SHIFT);
            if odd {
                state.regs.cr |= CR_OEBS;
            }
            state.regs.cwstrt = x;
            state.regs.cwsize = (2 << 16) | (width - 1);
            dev.shared.begin_frame(&mut state, Some(Arc::new(frame)));
            let cap = state.capture.unwrap();
            let mut data = Vec::new();
            let mut ticks = Vec::new();
            for y in 0..3 {
                for j in 0..width {
                    if positions.contains(&(j % 8)) {
                        data.push((y * 64 + x + j) as u8);
                        ticks.push(u64::from(y * 68 + x + j + 1));
                    }
                }
            }
            assert_eq!(cap.words, words(&data));
            for (i, group) in ticks.chunks(4).enumerate() {
                let tick = *group.last().unwrap();
                assert_eq!(
                    cap.arrival(i as u32),
                    Some(tick),
                    "BSM={bsm}, OEBS={odd}, x={x}, width={width}"
                );
                assert_eq!(cap.released(tick - 1), i as u32);
                assert_eq!(cap.released(tick), i as u32 + 1);
            }
            if let Some(&tick) = ticks.last() {
                assert_eq!(cap.done, tick);
            }
        }
    }
}

#[test]
fn crop_precedes_byte_and_line_selection_and_clips_short_rows() {
    let (dev, _) = rig_with(DvpTiming::new(4, 2), Variant::F7);
    poke(&dev, R_CWSTRT, (1 << 16) | 1);
    poke(&dev, R_CWSIZE, (7 << 16) | 12);
    // Even lines and the first pair in each four bytes of the crop.
    poke(
        &dev,
        R_CR,
        ON | CR_CAPTURE | CR_CM | CR_CROP | CR_LSM | (3 << CR_BSM_SHIFT),
    );
    assert_eq!(
        poll_until(&dev, 2 * L + FRAME),
        words(&[17, 18, 21, 22, 49, 50, 53, 54])
    );
}

/// Time the DCMI latch/pack step only, independent of sensor synthesis
/// and CPU/DMA scheduling. Use a release build and --ignored --nocapture.
#[cfg(feature = "std")]
#[test]
#[ignore = "DCMI throughput measurement"]
fn h573_vga_capture_throughput() {
    use std::hint::black_box;
    use std::time::Instant;

    let timing = DvpTiming::new(160, 45);
    let (dev, _) = rig_with(timing, Variant::F7);
    let lines = (0..480u16)
        .map(|y| (0..640u16).map(|x| (x + y) & 255).collect())
        .collect();
    let frame = Arc::new(DvpFrame::new(timing, 8, lines, false));
    for (width, height, bsm, divisor) in [
        (640, 480, 0, 1),
        (320, 240, 0, 1),
        (64, 2, 0, 1),
        (640, 480, 1, 2),
        (640, 480, 2, 4),
        (640, 480, 3, 2),
    ] {
        let mut state = State::reset();
        state.regs.cr = ON | CR_CAPTURE | (bsm << CR_BSM_SHIFT);
        if width < 640 {
            state.regs.cr |= CR_CROP;
            state.regs.cwstrt = (((480 - height) / 2) << 16) | ((640 - width) / 2);
            state.regs.cwsize = ((height - 1) << 16) | (width - 1);
        }
        let mut sample = || {
            dev.shared.begin_frame(&mut state, Some(Arc::clone(&frame)));
            let capture = black_box(state.capture.take().unwrap());
            assert_eq!(capture.words.len(), (width * height / 4 / divisor) as usize);
        };
        sample();
        let mut ns = [0; 9];
        for n in &mut ns {
            let start = Instant::now();
            for _ in 0..100 {
                sample();
            }
            *n = start.elapsed().as_nanos() / 100;
        }
        ns.sort_unstable();
        println!("{width}x{height} BSM={bsm} median {} ns/frame", ns[4]);
    }
}
