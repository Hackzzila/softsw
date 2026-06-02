#![no_main]
#![no_std]

extern crate alloc;

use alloc::format;
use alloc::vec::Vec;
use embedded_alloc::LlffHeap as Heap;
use pci_types::CommandRegister;
use pci_types::ConfigRegionAccess;
use pci_types::EndpointHeader;
use pci_types::PciAddress;
use pci_types::PciHeader;
use pci_types::device_type::DeviceType;
use riscv::interrupt::Interrupt;

#[global_allocator]
static HEAP: Heap = Heap::empty();

#[unsafe(no_mangle)]
extern "C" fn eh_personality() {}

#[panic_handler]
fn panic(info: &core::panic::PanicInfo) -> ! {
    println!("panic! {}", info);
    sbi_call_2(0x53525354, 0x00, 0x00000000, 0x00000000);
    loop {}
}

#[unsafe(no_mangle)]
fn ExceptionHandler(trap_frame: &mut riscv_rt::TrapFrame) {
    println!("exception");

    unsafe {
        // println!("{:?}", riscv::register::mcause::read());

        let scause = riscv::register::scause::read();

        println!("interrupt: {}", scause.interrupt());
        println!("code: {}", scause.code());
        println!("is_interrupt: {}", scause.is_interrupt());
        println!("is_exception: {}", scause.is_exception());
        println!("{:?}", scause.cause());
    }

    // ...
    sbi_call_2(0x53525354, 0x00, 0x00000000, 0x00000000);
}

unsafe extern "C" {
    static _heap_size: u8;
}

// #[unsafe(export_name = "DefaultHandler")]
#[riscv_rt::core_interrupt(Interrupt::SupervisorTimer)]
unsafe fn custom_interrupt_handler() {
    riscv::register::sip::clear_pending(Interrupt::SupervisorTimer);

    let str = b"\n\nInterrupt\n\n";
    sbi_call_3(0x4442434E, 0x00, str.len(), str as *const _ as usize, 0);
    // ...

    let time = riscv::register::time::read() + 10000000;
    sbi_call_1(0x54494D45, 0x00, time);

    sbi_call_2(0x53525354, 0x00, 0x00000000, 0x00000000);
}

// #[unsafe(no_mangle)]
// extern "C" fn main() {
#[riscv_rt::entry]
fn main(hartid: usize, dtb_ptr: usize) -> ! {
    unsafe {
        let heap_bottom = riscv_rt::heap_start() as usize;
        let heap_size = core::ptr::addr_of!(_heap_size) as usize;
        HEAP.init(heap_bottom, heap_size);
    }

    // unsafe {
    //     let time = riscv::register::time::read() + 10000000;
    //     sbi_call_1(0x54494D45, 0x00, time);
    //
    //     riscv::register::sie::set_stimer();
    //     riscv::register::sstatus::set_sie();
    // }

    println!("Hello world!");

    let fdt = unsafe { fdt::Fdt::from_ptr(dtb_ptr as *const u8).unwrap() };

    println!(
        "This is a devicetree representation of a {}",
        fdt.root().model()
    );
    println!(
        "...which is compatible with at least: {}",
        fdt.root().compatible().first()
    );
    println!("...and has {} CPU(s)", fdt.cpus().count());
    println!(
        "...and has at least one memory location at: {:#X}\n",
        fdt.memory().regions().next().unwrap().starting_address as usize
    );

    let chosen = fdt.chosen();
    if let Some(bootargs) = chosen.bootargs() {
        println!("The bootargs are: {:?}", bootargs);
    }

    if let Some(stdout) = chosen.stdout() {
        println!("It would write stdout to: {}", stdout.name);
    }

    let soc = fdt.find_node("/soc");
    println!(
        "Does it have a `/soc` node? {}",
        if soc.is_some() { "yes" } else { "no" }
    );
    if let Some(soc) = soc {
        println!("...and it has the following children:");
        for child in soc.children() {
            println!("    {}", child.name);
        }
    }

    let pci_node = fdt.find_node("/soc/pci").unwrap();
    println!("{}", pci_node.name);

    for prop in pci_node.properties() {
        println!("{}={:?}", prop.name, prop.value);
    }

    let pci_reg = pci_node.reg().unwrap().next().unwrap();

    let cfg_reader = PciConfigReader {
        base_ptr: pci_reg.starting_address as *mut u8,
    };

    unsafe {
        println!("{:?}", riscv::register::satp::read().mode());

        for bus in 0..=255 {
            for device in 0..32 {
                let addr = PciAddress::new(0, bus, device, 0);
                let mut header = PciHeader::new(addr);

                let (vendor_id, device_id) = header.id(&cfg_reader);
                if vendor_id == 0xFFFF {
                    continue;
                }

                let (rev, base_class, sub_class, interface) =
                    header.revision_and_class(&cfg_reader);

                let device_type = DeviceType::from((base_class, sub_class));

                println!(
                    "{:02x}:{:02x}.0 {:04x}:{:04x} {:?} rev={} intf={}",
                    bus, device, vendor_id, device_id, device_type, rev, interface
                );

                if vendor_id == 0x1AF4 {
                    header.update_command(&cfg_reader, |mut cmd| {
                        cmd.insert(CommandRegister::IO_ENABLE);
                        cmd.insert(CommandRegister::MEMORY_ENABLE);
                        cmd.insert(CommandRegister::BUS_MASTER_ENABLE);
                        cmd
                    });

                    let mut endpoint = EndpointHeader::from_header(header, &cfg_reader).unwrap();

                    println!("{:?}", endpoint.bar(0, &cfg_reader));
                    println!("{:?}", endpoint.bar(1, &cfg_reader));
                    println!("{:?}", endpoint.bar(2, &cfg_reader));
                    println!("{:?}", endpoint.bar(3, &cfg_reader));
                    println!("{:?}", endpoint.bar(4, &cfg_reader));
                    println!("{:?}", endpoint.bar(5, &cfg_reader));
                    println!("{:?}", endpoint.bar(6, &cfg_reader));

                    println!("{}", cfg_reader.read(addr, 0x14));
                    println!("{}", cfg_reader.read(addr, 0x1A));
                }

                // if device_id == 0x100e {
                //     header.update_command(&cfg_reader, |mut cmd| {
                //         cmd.insert(CommandRegister::IO_ENABLE);
                //         cmd.insert(CommandRegister::MEMORY_ENABLE);
                //         cmd.insert(CommandRegister::BUS_MASTER_ENABLE);
                //         cmd
                //     });
                //
                //     let mut endpoint = EndpointHeader::from_header(header, &cfg_reader).unwrap();
                //
                //     endpoint.write_bar(0, &cfg_reader, 0x40000000).unwrap();
                //
                //     let drv = DriverE1000 {
                //         base_addr: 0x40000000 as *mut _,
                //     };
                //     let mac = drv.read_mac_address();
                //     println!(
                //         "{:02x}:{:02x}:{:02x}:{:02x}:{:02x}:{:02x}",
                //         mac[0], mac[1], mac[2], mac[3], mac[4], mac[5]
                //     );
                // }
            }
        }
    }

    sbi_call_2(0x53525354, 0x00, 0x00000000, 0x00000000);

    loop {}
}

struct PciConfigReader {
    base_ptr: *mut u8,
}

impl PciConfigReader {
    fn get_ptr(&self, addr: PciAddress, offset: u16) -> *mut u32 {
        unsafe {
            self.base_ptr
                .add(
                    ((addr.bus() as usize) << 20)
                        | ((addr.device() as usize) << 15)
                        | (addr.function() as usize),
                )
                .add(offset as _) as *mut _
        }
    }
}

impl ConfigRegionAccess for PciConfigReader {
    unsafe fn read(&self, addr: PciAddress, offset: u16) -> u32 {
        unsafe { self.get_ptr(addr, offset).read_volatile() }
    }

    unsafe fn write(&self, addr: PciAddress, offset: u16, value: u32) {
        unsafe { self.get_ptr(addr, offset).write_volatile(value) }
    }
}

#[repr(packed)]
struct RxDesc {
    addr: u64,
    length: u16,
    checksum: u16,
    status: u8,
    errors: u8,
    special: u16,
}

#[repr(packed)]
struct TxDesc {
    addr: u64,
    length: u16,
    cso: u8,
    cmd: u8,
    status: u8,
    css: u8,
    special: u16,
}

struct DriverE1000 {
    base_addr: *const u8,
    rx_desc: Vec<RxDesc>,
    tx_desc: Vec<TxDesc>,
}

impl DriverE1000 {
    unsafe fn write_command(&self, addr: u16, val: u32) {
        unsafe {
            let ptr = self.base_addr.add(addr as usize) as *mut u32;
            ptr.write_volatile(val);
        }
    }

    unsafe fn read_command(&self, addr: u16) -> u32 {
        unsafe {
            let ptr = self.base_addr.add(addr as usize) as *mut u32;
            ptr.read_volatile()
        }
    }

    unsafe fn eeprom_read(&self, addr: u8) -> u32 {
        unsafe {
            self.write_command(0x0014, 1 | ((addr as u32) << 8));

            let mut i = 0;
            loop {
                let tmp = self.read_command(0x0014);
                if (tmp & (1 << 4)) != 0 {
                    let data = ((tmp >> 16) & 0xFFFF) as u16;
                    return data as u32;
                }

                i += 1;
                if i == 10 {
                    return 0;
                }
            }
        }
    }

    unsafe fn read_mac_address(&self) -> [u8; 6] {
        let mut mac = [0; 6];

        unsafe {
            let tmp = self.eeprom_read(0);
            mac[0] = (tmp & 0xFF) as u8;
            mac[1] = (tmp >> 8) as u8;
            let tmp = self.eeprom_read(1);
            mac[2] = (tmp & 0xFF) as u8;
            mac[3] = (tmp >> 8) as u8;
            let tmp = self.eeprom_read(2);
            mac[4] = (tmp & 0xFF) as u8;
            mac[5] = (tmp >> 8) as u8;
        }

        mac
    }

    unsafe fn rx_init(&mut self) {
        const E1000_NUM_RX_DESC: usize = 32;

        self.rx_desc.reserve_exact(32);

        for _ in 0..E1000_NUM_RX_DESC {
            self.rx_desc.push(RxDesc {
                addr: unsafe {
                    alloc::alloc::alloc(
                        alloc::alloc::Layout::from_size_align(8192 + 16, 1).unwrap(),
                    ) as u64
                },
                length: 0,
                checksum: 0,
                status: 0,
                errors: 0,
                special: 0,
            });
        }
    }
}

use core::arch::{asm, global_asm};

// global_asm!(include_str!("boot.S"));

#[derive(Debug)]
#[repr(C)]
pub struct SbiRet {
    pub error: usize,
    pub value: usize,
}

#[inline(always)]
fn sbi_call_1(extension: usize, function: usize, arg0: usize) -> SbiRet {
    let (error, value);
    match () {
        #[cfg(any(target_arch = "riscv32", target_arch = "riscv64"))]
        () => unsafe {
            asm!(
                "ecall",
                in("a0") arg0,
                in("a6") function, in("a7") extension,
                lateout("a0") error, lateout("a1") value,
            )
        },
        #[cfg(not(any(target_arch = "riscv32", target_arch = "riscv64")))]
        () => {
            let _ = (extension, function, arg0, arg1);
            unimplemented!("not RISC-V instruction set architecture")
        }
    };
    SbiRet { error, value }
}

#[inline(always)]
fn sbi_call_2(extension: usize, function: usize, arg0: usize, arg1: usize) -> SbiRet {
    let (error, value);
    match () {
        #[cfg(any(target_arch = "riscv32", target_arch = "riscv64"))]
        () => unsafe {
            asm!(
                "ecall",
                in("a0") arg0, in("a1") arg1,
                in("a6") function, in("a7") extension,
                lateout("a0") error, lateout("a1") value,
            )
        },
        #[cfg(not(any(target_arch = "riscv32", target_arch = "riscv64")))]
        () => {
            let _ = (extension, function, arg0, arg1);
            unimplemented!("not RISC-V instruction set architecture")
        }
    };
    SbiRet { error, value }
}

#[inline(always)]
fn sbi_call_3(extension: usize, function: usize, arg0: usize, arg1: usize, arg2: usize) -> SbiRet {
    let (error, value);
    match () {
        #[cfg(any(target_arch = "riscv32", target_arch = "riscv64"))]
        () => unsafe {
            asm!(
                "ecall",
                in("a0") arg0, in("a1") arg1, in("a2") arg2,
                in("a6") function, in("a7") extension,
                lateout("a0") error, lateout("a1") value,
            )
        },
        #[cfg(not(any(target_arch = "riscv32", target_arch = "riscv64")))]
        () => {
            let _ = (extension, function, arg0, arg1);
            unimplemented!("not RISC-V instruction set architecture")
        }
    };
    SbiRet { error, value }
}

#[macro_export]
macro_rules! print
{
	($($args:tt)+) => ({
            let str = format!($($args)+);
            sbi_call_3(0x4442434E, 0x00, str.len(), str.as_ptr() as usize, 0);
	});
}
#[macro_export]
macro_rules! println
{
	() => ({
		print!("\r\n")
	});
	($fmt:expr) => ({
		print!(concat!($fmt, "\r\n"))
	});
	($fmt:expr, $($args:tt)+) => ({
		print!(concat!($fmt, "\r\n"), $($args)+)
	});
}
