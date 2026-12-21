//! Scope: The boot kernels RouterBOOT loads over TFTP, from MikroTik's `netinstall` archive;
//! not serving them (`tftp`).
//!
//! `netinstall-cli` brings no kernel files: the kernels are ELF images inside the program
//! itself, one per architecture, and the one served as `/image` is such an ELF byte for byte
//! (7.24.8, mipsbe: at offset 25102, 5216848 bytes, checked against the capture). So the
//! provisioner downloads `netinstall-<version>.tar.gz`, takes `netinstall-cli` out of it and
//! finds each ELF by its header: class, byte order and machine, its length from the end of its
//! section header table. RouterBOOT names its architecture in the BOOTP vendor class
//! (option 60), the same names `netinstall-cli` matches.
use crate::{
    Error,
    device::update::{self, Version},
};
use async_graphql::Enum;
use flate2::read::GzDecoder;
use std::{collections::HashMap, io::Read, sync::Arc};

/// An architecture RouterBOOT boots over the network, by what RouterOS 7 runs on.
#[derive(Debug, Copy, Clone, PartialEq, Eq, Hash, Enum)]
pub enum BootArch {
    Mipsbe,
    Mmips,
    Arm,
    #[graphql(name = "ARM64")]
    Arm64,
    Tile,
}

impl BootArch {
    pub const ALL: [BootArch; 5] = [
        BootArch::Mipsbe,
        BootArch::Mmips,
        BootArch::Arm,
        BootArch::Arm64,
        BootArch::Tile,
    ];

    /// The architecture of RouterBOOT's vendor class (BOOTP option 60), as `netinstall-cli`
    /// 7.24.8 knows them; `None` for one RouterOS 7 doesn't run on (`Powerboot`, `e500_boot`,
    /// `440__boot`, `smips`, `Mikroboot`, `i386`, `X86_64__boot`, `ARM64UEFI__boot`) or an
    /// unknown one.
    pub fn of_vendor_class(class: &str) -> Option<BootArch> {
        match class {
            "Mips_boot" => Some(BootArch::Mipsbe),
            "MMipsBoot" => Some(BootArch::Mmips),
            "ARM__boot" => Some(BootArch::Arm),
            "ARM64__boot" => Some(BootArch::Arm64),
            "tile_boot" => Some(BootArch::Tile),
            _ => None,
        }
    }

    /// The architecture as MikroTik's package files name it (`routeros-7.24.8-mipsbe.npk`).
    pub fn package_name(self) -> &'static str {
        match self {
            BootArch::Mipsbe => "mipsbe",
            BootArch::Mmips => "mmips",
            BootArch::Arm => "arm",
            BootArch::Arm64 => "arm64",
            BootArch::Tile => "tile",
        }
    }

    /// The ELF header fields of its boot kernel: 64 bit, little endian, `e_machine`.
    fn elf(self) -> (bool, bool, u16) {
        match self {
            BootArch::Mipsbe => (false, false, 8),
            BootArch::Mmips => (false, true, 8),
            BootArch::Arm => (false, true, 40),
            BootArch::Arm64 => (true, true, 183),
            BootArch::Tile => (true, true, 191),
        }
    }

    /// Whether the installing kernel's architecture in `DSCV` (`mips`, `arm`) is this one's.
    /// smips has no boot kernel of its own: a hAP lite (RB941-2nD) asks with `Mips_boot`,
    /// boots the mipsbe kernel and installs as `smips` (seen in production, 7.24.8).
    pub fn matches_installer(self, name: &str) -> bool {
        match self {
            BootArch::Mipsbe => matches!(name, "mips" | "mipsbe" | "smips"),
            other => name == other.package_name(),
        }
    }
}

/// The architecture in package names (`routeros-7.24.8-smips.npk`) of the installing kernel's
/// in `DSCV`; `None` for one RouterOS 7 has no packages for.
pub fn package_arch(installer: &str) -> Option<&'static str> {
    Some(match installer {
        "mips" | "mipsbe" => "mipsbe",
        "smips" => "smips",
        "mmips" => "mmips",
        "arm" => "arm",
        "arm64" => "arm64",
        "tile" => "tile",
        "ppc" => "ppc",
        "x86" => "x86",
        _ => return None,
    })
}

/// A boot kernel smaller than this is none (the small ELFs inside are helpers of a few KB).
const KERNEL_AT_LEAST: usize = 1024 * 1024;

/// The boot kernel of each architecture, from `netinstall-<version>.tar.gz`.
#[derive(Debug, Clone, Default)]
pub struct BootImages {
    pub version: Box<str>,
    pub images: HashMap<BootArch, Arc<[u8]>>,
}

impl BootImages {
    /// Downloads `netinstall-<version>.tar.gz` and takes the kernels out of it.
    pub async fn download(version: &Version) -> Result<BootImages, Error> {
        let file = format!("netinstall-{version}.tar.gz");
        let archive = update::download(version, &file).await?;
        BootImages::read(version, archive).await
    }

    /// The kernels of `archive`, read aside from the runtime (some 60 MB to unpack).
    pub async fn read(version: &Version, archive: Arc<[u8]>) -> Result<BootImages, Error> {
        let version = version.to_string().into_boxed_str();
        tokio::task::spawn_blocking(move || BootImages::from_archive(&version, &archive))
            .await
            .map_err(|error| Error::NetinstallImage(error.to_string().into()))?
    }

    /// The kernels in `netinstall-cli` of the gzipped tar `archive`.
    pub fn from_archive(version: &str, archive: &[u8]) -> Result<BootImages, Error> {
        let mut tar = Vec::new();
        GzDecoder::new(archive)
            .read_to_end(&mut tar)
            .map_err(|error| Error::NetinstallImage(format!("gzip: {error}").into()))?;
        let program = tar_file(&tar, "netinstall-cli")
            .ok_or_else(|| Error::NetinstallImage("no netinstall-cli in the archive".into()))?;
        Ok(BootImages {
            version: version.into(),
            images: kernels(program),
        })
    }

    pub fn image(&self, arch: BootArch) -> Option<Arc<[u8]>> {
        self.images.get(&arch).cloned()
    }
}

/// The file `name` (without directories) of an uncompressed ustar archive.
fn tar_file<'t>(tar: &'t [u8], name: &str) -> Option<&'t [u8]> {
    let mut at = 0;
    while at + 512 <= tar.len() {
        let header = &tar[at..at + 512];
        if header.iter().all(|byte| *byte == 0) {
            return None;
        }
        let field = |range: std::ops::Range<usize>| {
            let bytes = &header[range];
            let end = bytes.iter().position(|b| *b == 0).unwrap_or(bytes.len());
            std::str::from_utf8(&bytes[..end]).unwrap_or("").trim()
        };
        let size = usize::from_str_radix(field(124..136), 8).ok()?;
        let path = match field(345..500) {
            "" => field(0..100).to_string(),
            prefix => format!("{prefix}/{}", field(0..100)),
        };
        let data = at + 512;
        if path.rsplit('/').next() == Some(name) && header[156] != b'5' {
            return tar.get(data..data + size);
        }
        at = data + size.div_ceil(512) * 512;
    }
    None
}

/// The largest ELF of each [`BootArch`] inside `program`, the program's own header at 0 left
/// out.
fn kernels(program: &[u8]) -> HashMap<BootArch, Arc<[u8]>> {
    let mut found: HashMap<BootArch, &[u8]> = HashMap::new();
    let mut at = 1;
    while let Some(offset) = find(&program[at..], b"\x7fELF") {
        let start = at + offset;
        at = start + 4;
        let Some((wide, little, machine, length)) = elf_header(&program[start..]) else {
            continue;
        };
        if length < KERNEL_AT_LEAST || start + length > program.len() {
            continue;
        }
        let Some(arch) = BootArch::ALL
            .into_iter()
            .find(|arch| arch.elf() == (wide, little, machine))
        else {
            continue;
        };
        let image = &program[start..start + length];
        if found
            .get(&arch)
            .is_none_or(|before| before.len() < image.len())
        {
            found.insert(arch, image);
        }
    }
    found
        .into_iter()
        .map(|(arch, image)| (arch, Arc::from(image)))
        .collect()
}

fn find(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    haystack
        .windows(needle.len())
        .position(|window| window == needle)
}

/// 64 bit, little endian, `e_machine` and the length up to the end of the section header
/// table, of the ELF header at the start of `bytes`.
fn elf_header(bytes: &[u8]) -> Option<(bool, bool, u16, usize)> {
    let wide = match *bytes.get(4)? {
        1 => false,
        2 => true,
        _ => return None,
    };
    let little = match *bytes.get(5)? {
        1 => true,
        2 => false,
        _ => return None,
    };
    let u16_at = |at: usize| {
        let raw: [u8; 2] = bytes.get(at..at + 2)?.try_into().ok()?;
        Some(if little {
            u16::from_le_bytes(raw)
        } else {
            u16::from_be_bytes(raw)
        })
    };
    let u32_at = |at: usize| {
        let raw: [u8; 4] = bytes.get(at..at + 4)?.try_into().ok()?;
        Some(u64::from(if little {
            u32::from_le_bytes(raw)
        } else {
            u32::from_be_bytes(raw)
        }))
    };
    let u64_at = |at: usize| {
        let raw: [u8; 8] = bytes.get(at..at + 8)?.try_into().ok()?;
        Some(if little {
            u64::from_le_bytes(raw)
        } else {
            u64::from_be_bytes(raw)
        })
    };
    let machine = u16_at(18)?;
    let (section_headers, entry_size, entries) = if wide {
        (u64_at(40)?, u16_at(58)?, u16_at(60)?)
    } else {
        (u32_at(32)?, u16_at(46)?, u16_at(48)?)
    };
    let length = section_headers.checked_add(u64::from(entry_size) * u64::from(entries))?;
    Some((wide, little, machine, usize::try_from(length).ok()?))
}

#[cfg(test)]
mod test {
    use super::*;

    /// A 32 bit ELF header of `machine` whose section header table ends at `length`.
    pub(crate) fn elf32(little: bool, machine: u16, length: usize) -> Vec<u8> {
        let mut header = vec![0u8; 52];
        header[..4].copy_from_slice(b"\x7fELF");
        header[4] = 1;
        header[5] = if little { 1 } else { 2 };
        let u16b = |v: u16| {
            if little {
                v.to_le_bytes()
            } else {
                v.to_be_bytes()
            }
        };
        let u32b = |v: u32| {
            if little {
                v.to_le_bytes()
            } else {
                v.to_be_bytes()
            }
        };
        header[18..20].copy_from_slice(&u16b(machine));
        let shoff = u32::try_from(length - 40 * 2).unwrap();
        header[32..36].copy_from_slice(&u32b(shoff));
        header[46..48].copy_from_slice(&u16b(40));
        header[48..50].copy_from_slice(&u16b(2));
        let mut image = header;
        image.resize(length, 0xaa);
        image
    }

    fn tar_of(name: &str, data: &[u8]) -> Vec<u8> {
        let mut header = vec![0u8; 512];
        header[..name.len()].copy_from_slice(name.as_bytes());
        let size = format!("{:011o}\0", data.len());
        header[124..136].copy_from_slice(size.as_bytes());
        header[156] = b'0';
        let mut tar = header;
        tar.extend_from_slice(data);
        tar.resize(tar.len().div_ceil(512) * 512 + 1024, 0);
        tar
    }

    #[test]
    fn the_kernels_are_found_by_their_headers() {
        let mipsbe = elf32(false, 8, KERNEL_AT_LEAST + 100);
        let mmips = elf32(true, 8, KERNEL_AT_LEAST + 200);
        let helper = elf32(false, 8, 4000);
        let mut program = elf32(true, 3, 200);
        for part in [&helper, &mipsbe, &mmips] {
            program.extend_from_slice(b"padding");
            program.extend_from_slice(part);
        }
        let mut gz = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
        std::io::Write::write_all(&mut gz, &tar_of("netinstall-cli", &program)).unwrap();
        let images = BootImages::from_archive("7.24.8", &gz.finish().unwrap()).unwrap();
        assert_eq!(images.image(BootArch::Mipsbe).as_deref(), Some(&mipsbe[..]));
        assert_eq!(images.image(BootArch::Mmips).as_deref(), Some(&mmips[..]));
        assert_eq!(images.image(BootArch::Arm), None);
    }

    /// A hAP lite boots the mipsbe kernel and installs smips packages (production, 7.24.8).
    #[test]
    fn smips_boots_as_mipsbe_and_installs_its_own_packages() {
        assert_eq!(
            BootArch::of_vendor_class("Mips_boot"),
            Some(BootArch::Mipsbe)
        );
        assert!(BootArch::Mipsbe.matches_installer("smips"));
        assert!(BootArch::Mipsbe.matches_installer("mips"));
        assert!(!BootArch::Mmips.matches_installer("smips"));
        assert_eq!(package_arch("smips"), Some("smips"));
        assert_eq!(package_arch("mips"), Some("mipsbe"));
        assert_eq!(package_arch("sparc"), None);
    }

    /// The real archive, where it was downloaded (`NETINSTALL_ARCHIVE`): the mipsbe kernel is
    /// the one `netinstall-cli` 7.24.8 served.
    #[test]
    fn the_real_archive_has_the_served_kernel() {
        let Ok(path) = std::env::var("NETINSTALL_ARCHIVE") else {
            return;
        };
        let archive = std::fs::read(path).unwrap();
        let images = BootImages::from_archive("7.24.8", &archive).unwrap();
        assert_eq!(
            images.image(BootArch::Mipsbe).map(|i| i.len()),
            Some(5216848)
        );
        for arch in BootArch::ALL {
            assert!(images.image(arch).is_some(), "{arch:?}");
        }
    }
}
