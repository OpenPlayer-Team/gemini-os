//! Intel e1000 (82540EM) NIC driver with polled legacy RX/TX descriptor rings.
//!
//! The driver maps the 128 KiB MMIO BAR into a dedicated uncached window,
//! allocates the descriptor rings and packet buffers as physical frames from
//! the PMM (reached through the HHDM) and moves packets with DMA. Interrupts
//! stay masked; the network stack polls [`E1000::receive`] and calls
//! [`E1000::transmit`].

use core::ptr;
use core::sync::atomic::{Ordering, fence};

use gemini_e1000::*;
use gemini_memory::pmm::PAGE_SIZE;
use gemini_net::eth::ETH_MIN_FRAME;

use crate::paging;
use crate::pci::PciDevice;
use crate::pmm;

/// Number of RX descriptors / buffers.
pub const RX_BUFFERS: usize = RX_RING_COUNT;
/// Number of TX descriptors / buffers.
pub const TX_BUFFERS: usize = TX_RING_COUNT;
/// MMIO pages mapped for the 128 KiB BAR.
const MMIO_PAGES: usize = MMIO_SIZE / (PAGE_SIZE as usize);
/// Dedicated virtual window for the e1000 MMIO registers.
const MMIO_VIRT_BASE: u64 = paging::HEAP_VIRT_BASE + 0x2000_0000;

/// Polled e1000 device state.
pub struct E1000 {
    mmio: u64,
    mac: [u8; 6],
    link_up: bool,
    rx_ring: *mut RxDesc,
    tx_ring: *mut TxDesc,
    rx_bufs: [u64; RX_BUFFERS],
    tx_bufs: [u64; TX_BUFFERS],
    rx_next: usize,
    tx_next: usize,
}

fn mac_from_ral_rah(ral: u32, rah: u32) -> [u8; 6] {
    let low = ral.to_le_bytes();
    let high = (rah & 0xFFFF).to_le_bytes();
    [low[0], low[1], low[2], low[3], high[0], high[1]]
}

impl E1000 {
    /// MAC address programmed in RAL/RAH.
    pub fn mac(&self) -> [u8; 6] {
        self.mac
    }

    /// True when the device reports link up (STATUS.LU).
    pub fn link_up(&self) -> bool {
        self.link_up
    }

    fn read(&self, offset: u64) -> u32 {
        // SAFETY: `offset` is a register offset inside the mapped BAR.
        unsafe { ptr::read_volatile((self.mmio + offset) as *const u32) }
    }

    fn write(&self, offset: u64, value: u32) {
        // SAFETY: see `read`; writes only target e1000 registers.
        unsafe { ptr::write_volatile((self.mmio + offset) as *mut u32, value) }
    }

    fn reset(&mut self) {
        let ctrl = self.read(REG_CTRL);
        self.write(REG_CTRL, ctrl | CTRL_RST);
        let mut spins = 0u32;
        while self.read(REG_CTRL) & CTRL_RST != 0 && spins < 1_000_000 {
            core::hint::spin_loop();
            spins += 1;
        }
        // Small post-reset delay before touching the registers again.
        for _ in 0..10_000 {
            core::hint::spin_loop();
        }
    }

    fn read_eeprom(&self, address: u32) -> Option<u16> {
        self.write(REG_EERD, EERD_START | ((address & 0xFF) << EERD_ADDR_SHIFT));
        let mut spins = 0u32;
        while spins < 100_000 {
            let value = self.read(REG_EERD);
            if value & EERD_DONE != 0 {
                return Some(((value >> EERD_DATA_SHIFT) & 0xFFFF) as u16);
            }
            core::hint::spin_loop();
            spins += 1;
        }
        None
    }

    /// Map BAR0, reset the NIC and bring up the polled RX/TX rings.
    pub fn init(device: &PciDevice) -> Option<Self> {
        let bar = device.bar0 & !(PAGE_SIZE - 1);
        if device.bar0 & 0xF != 0 {
            return None;
        }
        for page in 0..MMIO_PAGES as u64 {
            paging::map_mmio_page(MMIO_VIRT_BASE + page * PAGE_SIZE, bar + page * PAGE_SIZE)
                .ok()?;
        }

        // Descriptor rings (one frame each) and packet buffers.
        let rx_ring_phys = pmm::alloc_frame()?;
        let tx_ring_phys = pmm::alloc_frame()?;
        let rx_ring_virt = paging::phys_to_virt(rx_ring_phys)?;
        let tx_ring_virt = paging::phys_to_virt(tx_ring_phys)?;
        // SAFETY: both frames are freshly allocated and not used elsewhere.
        unsafe {
            ptr::write_bytes(rx_ring_virt, 0, PAGE_SIZE as usize);
            ptr::write_bytes(tx_ring_virt, 0, PAGE_SIZE as usize);
        }
        let mut rx_bufs = [0u64; RX_BUFFERS];
        for slot in rx_bufs.iter_mut() {
            let phys = pmm::alloc_frame()?;
            let virt = paging::phys_to_virt(phys)?;
            // SAFETY: fresh 4 KiB frame; zeroing clears stale packet bytes.
            unsafe {
                ptr::write_bytes(virt, 0, PAGE_SIZE as usize);
            }
            *slot = phys;
        }
        let mut tx_bufs = [0u64; TX_BUFFERS];
        for slot in tx_bufs.iter_mut() {
            let phys = pmm::alloc_frame()?;
            let virt = paging::phys_to_virt(phys)?;
            // SAFETY: fresh 4 KiB frame; zeroing avoids sending stale bytes
            // from the padding region of short frames.
            unsafe {
                ptr::write_bytes(virt, 0, PAGE_SIZE as usize);
            }
            *slot = phys;
        }

        let mut dev = Self {
            mmio: MMIO_VIRT_BASE,
            mac: [0; 6],
            link_up: false,
            rx_ring: rx_ring_virt.cast::<RxDesc>(),
            tx_ring: tx_ring_virt.cast::<TxDesc>(),
            rx_bufs,
            tx_bufs,
            rx_next: 0,
            tx_next: 0,
        };

        dev.reset();
        // Polled mode: mask every interrupt and clear pending causes.
        dev.write(REG_IMC, 0xFFFF_FFFF);
        let _ = dev.read(REG_ICR);

        // Prefer RAL/RAH (loaded by reset from the EEPROM MAC on QEMU and on
        // hardware with a valid EEPROM); fall back to EEPROM words 0..=2.
        let mut mac = mac_from_ral_rah(dev.read(REG_RAL), dev.read(REG_RAH));
        let mut have_mac = mac_is_valid(&mac);
        if !have_mac {
            if let (Some(w0), Some(w1), Some(w2)) =
                (dev.read_eeprom(0), dev.read_eeprom(1), dev.read_eeprom(2))
            {
                mac = mac_from_eeprom_words([w0, w1, w2]);
                have_mac = mac_is_valid(&mac);
            }
        }
        if !have_mac {
            return None;
        }
        dev.mac = mac;
        let (ral, rah) = mac_to_ral_rah(mac);
        dev.write(REG_RAL, ral);
        dev.write(REG_RAH, rah);

        // Clear the multicast table.
        for index in 0..128u64 {
            dev.write(REG_MTA + index * 4, 0);
        }

        // RX ring: give every descriptor its buffer.
        for (index, &phys) in rx_bufs.iter().enumerate() {
            // SAFETY: `rx_ring` points to a zeroed ring frame with
            // RX_BUFFERS entries and `index < RX_BUFFERS`.
            unsafe {
                ptr::write_volatile(&mut (*dev.rx_ring.add(index)).addr, phys);
            }
        }
        dev.write(REG_RDBAL, (rx_ring_phys & 0xFFFF_FFFF) as u32);
        dev.write(REG_RDBAH, (rx_ring_phys >> 32) as u32);
        dev.write(
            REG_RDLEN,
            (RX_BUFFERS * core::mem::size_of::<RxDesc>()) as u32,
        );
        dev.write(REG_RDH, 0);
        dev.write(REG_RDT, (RX_BUFFERS - 1) as u32);

        dev.write(REG_TDBAL, (tx_ring_phys & 0xFFFF_FFFF) as u32);
        dev.write(REG_TDBAH, (tx_ring_phys >> 32) as u32);
        dev.write(
            REG_TDLEN,
            (TX_BUFFERS * core::mem::size_of::<TxDesc>()) as u32,
        );
        dev.write(REG_TDH, 0);
        dev.write(REG_TDT, 0);

        dev.write(REG_RCTL, default_rctl());
        dev.write(REG_TCTL, default_tctl());
        dev.write(REG_TIPG, TIPG_DEFAULT);
        let ctrl = dev.read(REG_CTRL);
        dev.write(REG_CTRL, ctrl | CTRL_SLU);

        // Wait for link up (QEMU reports it almost immediately).
        let mut spins = 0u32;
        while spins < 2_000_000 {
            if dev.read(REG_STATUS) & STATUS_LU != 0 {
                dev.link_up = true;
                break;
            }
            core::hint::spin_loop();
            spins += 1;
        }
        Some(dev)
    }

    /// Receive one frame. Returns the frame length when a valid packet was
    /// copied into `out`; `None` when the RX ring is empty or the packet had
    /// errors.
    pub fn receive(&mut self, out: &mut [u8]) -> Option<usize> {
        let index = self.rx_next;
        // SAFETY: `rx_ring` is a valid ring frame; `index < RX_BUFFERS`.
        let desc = unsafe { &mut *self.rx_ring.add(index) };
        // SAFETY: descriptor fields are written by the NIC (DMA).
        let status = unsafe { ptr::read_volatile(&desc.status) };
        if status & RX_STATUS_DD == 0 {
            return None;
        }
        // SAFETY: see above.
        let errors = unsafe { ptr::read_volatile(&desc.errors) };
        // SAFETY: see above.
        let length = usize::from(unsafe { ptr::read_volatile(&desc.length) });
        let mut result = None;
        if errors & RX_ERRORS_MASK == 0 && length > 0 && length <= out.len() {
            if let Some(virt) = paging::phys_to_virt(self.rx_bufs[index]) {
                // SAFETY: the buffer holds `length` bytes written by the NIC
                // and `out` has at least `length` bytes.
                unsafe {
                    ptr::copy_nonoverlapping(virt, out.as_mut_ptr(), length);
                }
                result = Some(length);
            }
        }
        // Clear the descriptor and hand it back to the NIC.
        // SAFETY: descriptor is valid; RDT index must be in 0..RX_BUFFERS.
        unsafe {
            ptr::write_volatile(&mut desc.status, 0);
        }
        self.rx_next = (index + 1) % RX_BUFFERS;
        fence(Ordering::SeqCst);
        self.write(REG_RDT, index as u32);
        result
    }

    /// Transmit one Ethernet frame (padded to 60 bytes). Returns true when the
    /// NIC reports the descriptor done before the timeout.
    pub fn transmit(&mut self, frame: &[u8]) -> bool {
        if frame.is_empty() || frame.len() > TX_BUFFER_SIZE || frame.len() > MAX_FRAME_SIZE {
            return false;
        }
        let index = self.tx_next;
        let Some(virt) = paging::phys_to_virt(self.tx_bufs[index]) else {
            return false;
        };
        let mut length = frame.len();
        // SAFETY: buffer frame belongs to this descriptor; copying `frame`
        // and zero padding stays inside the 4 KiB frame.
        unsafe {
            ptr::copy_nonoverlapping(frame.as_ptr(), virt, frame.len());
            if length < ETH_MIN_FRAME {
                ptr::write_bytes(virt.add(length), 0, ETH_MIN_FRAME - length);
                length = ETH_MIN_FRAME;
            }
            let desc = &mut *self.tx_ring.add(index);
            ptr::write_volatile(&mut desc.addr, self.tx_bufs[index]);
            ptr::write_volatile(&mut desc.length, length as u16);
            ptr::write_volatile(&mut desc.cso, 0);
            ptr::write_volatile(&mut desc.cmd, tx_command());
            ptr::write_volatile(&mut desc.status, 0);
            ptr::write_volatile(&mut desc.css, 0);
            ptr::write_volatile(&mut desc.special, 0);
        }
        fence(Ordering::SeqCst);
        let next = (index + 1) % TX_BUFFERS;
        self.write(REG_TDT, next as u32);
        let mut spins = 0u32;
        while spins < 1_000_000 {
            // SAFETY: descriptor is valid and updated by the NIC (DMA).
            let status = unsafe { ptr::read_volatile(&(*self.tx_ring.add(index)).status) };
            if status & TX_STATUS_DD != 0 {
                self.tx_next = next;
                return true;
            }
            core::hint::spin_loop();
            spins += 1;
        }
        self.tx_next = next;
        false
    }
}
