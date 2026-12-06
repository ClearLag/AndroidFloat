use std::path::Path;

fn main() {
    println!("cargo:rerun-if-changed=assets/app.ico");
    println!("cargo:rerun-if-changed=assets/scrcpy-bundle.zip");

    let out_dir = std::env::var("OUT_DIR").unwrap();
    let ico_bytes = std::fs::read("assets/app.ico").expect("assets/app.ico missing");

    // Try native windres first if available on PATH
    let rc_path = format!("{}/app.rc", out_dir);
    let res_path = format!("{}/app.res", out_dir);
    let ico_abs = std::fs::canonicalize("assets/app.ico")
        .unwrap()
        .to_string_lossy()
        .replace('\\', "/");
    let ico_clean = ico_abs
        .trim_start_matches("//?/")
        .trim_start_matches("\\\\?\\");
    std::fs::write(&rc_path, format!("1 ICON \"{}\"\n", ico_clean)).unwrap();

    for tool in ["x86_64-w64-mingw32-windres", "windres", "llvm-windres"] {
        if let Ok(status) = std::process::Command::new(tool)
            .args([&rc_path, "-O", "coff", "-o", &res_path])
            .status()
        {
            if status.success() {
                println!("cargo:rustc-link-arg={}", res_path);
                return;
            }
        }
    }

    // Fallback: pure-Rust x86_64 COFF .rsrc object generator (zero external tools needed)
    let obj_path = format!("{}/app_icon.o", out_dir);
    let coff = build_icon_coff_x64(&ico_bytes);
    std::fs::write(Path::new(&obj_path), coff).expect("failed to write app_icon.o");
    println!("cargo:rustc-link-arg={}", obj_path);
}

/// Builds a valid x86_64 COFF object file containing a `.rsrc` section with
/// RT_ICON (3) entries and RT_GROUP_ICON (14, ID=1) parsed directly from an `.ico` file.
fn build_icon_coff_x64(ico: &[u8]) -> Vec<u8> {
    assert!(ico.len() >= 6, "invalid .ico file");
    let count = u16::from_le_bytes([ico[4], ico[5]]) as usize;
    assert!(count > 0 && ico.len() >= 6 + count * 16, "truncated .ico directory");

    // Parse ICO entries and build GRPICONDIR payload
    let mut images: Vec<&[u8]> = Vec::with_capacity(count);
    let mut grp_icon: Vec<u8> = Vec::with_capacity(6 + count * 14);
    grp_icon.extend_from_slice(&ico[0..6]); // idReserved, idType, idCount

    for i in 0..count {
        let off = 6 + i * 16;
        let bytes_in_res = u32::from_le_bytes([ico[off + 8], ico[off + 9], ico[off + 10], ico[off + 11]]) as usize;
        let img_offset = u32::from_le_bytes([ico[off + 12], ico[off + 13], ico[off + 14], ico[off + 15]]) as usize;
        images.push(&ico[img_offset..img_offset + bytes_in_res]);

        // GRPICONDIRENTRY: first 12 bytes identical to ICONDIRENTRY, followed by u16 nID (1-based)
        grp_icon.extend_from_slice(&ico[off..off + 12]);
        grp_icon.extend_from_slice(&((i + 1) as u16).to_le_bytes());
    }

    // Layout `.rsrc` section:
    //   1. Root directory (2 entries: RT_ICON=3, RT_GROUP_ICON=14) -> 16 + 2*8 = 32 bytes
    //   2. RT_ICON type dir (count entries: ID 1..=count) -> 16 + count*8 bytes
    //   3. RT_GROUP_ICON type dir (1 entry: ID 1) -> 16 + 8 = 24 bytes
    //   4. Lang dirs (count + 1 dirs, each 1 entry: lang 0x0409) -> (count + 1) * 24 bytes
    //   5. Data entries (count + 1 entries, each 16 bytes) -> (count + 1) * 16 bytes
    //   6. Raw payload bytes (4-byte aligned): image[0..count], then grp_icon
    let root_off = 0usize;
    let rt_icon_dir_off = root_off + 16 + 2 * 8;
    let rt_grp_dir_off = rt_icon_dir_off + 16 + count * 8;
    let lang_dirs_off = rt_grp_dir_off + 16 + 8;
    let data_entries_off = lang_dirs_off + (count + 1) * 24;
    let payload_start = data_entries_off + (count + 1) * 16;

    let mut rsrc: Vec<u8> = Vec::new();
    let push_u16 = |v: &mut Vec<u8>, x: u16| v.extend_from_slice(&x.to_le_bytes());
    let push_u32 = |v: &mut Vec<u8>, x: u32| v.extend_from_slice(&x.to_le_bytes());
    let push_dir_hdr = |v: &mut Vec<u8>, id_entries: u16| {
        push_u32(v, 0); // Characteristics
        push_u32(v, 0); // TimeDateStamp
        push_u16(v, 0); // MajorVersion
        push_u16(v, 0); // MinorVersion
        push_u16(v, 0); // NumberOfNamedEntries
        push_u16(v, id_entries);
    };

    // 1. Root directory
    push_dir_hdr(&mut rsrc, 2);
    push_u32(&mut rsrc, 3); // RT_ICON
    push_u32(&mut rsrc, 0x8000_0000 | (rt_icon_dir_off as u32));
    push_u32(&mut rsrc, 14); // RT_GROUP_ICON
    push_u32(&mut rsrc, 0x8000_0000 | (rt_grp_dir_off as u32));

    // 2. RT_ICON directory
    debug_assert_eq!(rsrc.len(), rt_icon_dir_off);
    push_dir_hdr(&mut rsrc, count as u16);
    for i in 0..count {
        push_u32(&mut rsrc, (i + 1) as u32);
        push_u32(&mut rsrc, 0x8000_0000 | ((lang_dirs_off + i * 24) as u32));
    }

    // 3. RT_GROUP_ICON directory
    debug_assert_eq!(rsrc.len(), rt_grp_dir_off);
    push_dir_hdr(&mut rsrc, 1);
    push_u32(&mut rsrc, 1);
    push_u32(&mut rsrc, 0x8000_0000 | ((lang_dirs_off + count * 24) as u32));

    // 4. Language directories (0x0409 = en-US)
    debug_assert_eq!(rsrc.len(), lang_dirs_off);
    for i in 0..=count {
        push_dir_hdr(&mut rsrc, 1);
        push_u32(&mut rsrc, 0x0409);
        push_u32(&mut rsrc, (data_entries_off + i * 16) as u32);
    }

    // Precompute payload offsets (4-byte aligned)
    let mut payload_offsets: Vec<(u32, u32)> = Vec::with_capacity(count + 1);
    let mut cur = payload_start;
    for img in &images {
        payload_offsets.push((cur as u32, img.len() as u32));
        cur = (cur + img.len() + 3) & !3;
    }
    payload_offsets.push((cur as u32, grp_icon.len() as u32));

    // 5. Data entries + record relocation offsets (each OffsetToData field needs IMAGE_REL_AMD64_ADDR32NB)
    debug_assert_eq!(rsrc.len(), data_entries_off);
    let mut reloc_vaddrs: Vec<u32> = Vec::with_capacity(count + 1);
    for (data_rva, data_len) in &payload_offsets {
        reloc_vaddrs.push(rsrc.len() as u32);
        push_u32(&mut rsrc, *data_rva); // offset relative to .rsrc; linker adds .rsrc RVA via relocation
        push_u32(&mut rsrc, *data_len);
        push_u32(&mut rsrc, 0); // CodePage
        push_u32(&mut rsrc, 0); // Reserved
    }

    // 6. Payloads
    debug_assert_eq!(rsrc.len(), payload_start);
    for img in &images {
        rsrc.extend_from_slice(img);
        while rsrc.len() % 4 != 0 {
            rsrc.push(0);
        }
    }
    rsrc.extend_from_slice(&grp_icon);
    while rsrc.len() % 4 != 0 {
        rsrc.push(0);
    }

    // Assemble x86_64 COFF object file:
    //   COFF File Header (20 bytes)
    //   Section Header `.rsrc` (40 bytes)
    //   `.rsrc` raw data (rsrc.len() bytes)
    //   Relocation table (reloc_vaddrs.len() * 10 bytes)
    //   Symbol table (1 symbol: `.rsrc` section symbol, 18 bytes)
    //   String table (4 bytes: size = 4)
    let raw_data_ptr = 20u32 + 40u32;
    let reloc_ptr = raw_data_ptr + rsrc.len() as u32;
    let symtab_ptr = reloc_ptr + (reloc_vaddrs.len() as u32) * 10;

    let mut coff: Vec<u8> = Vec::with_capacity(symtab_ptr as usize + 22);
    // COFF Header
    push_u16(&mut coff, 0x8664); // IMAGE_FILE_MACHINE_AMD64
    push_u16(&mut coff, 1); // NumberOfSections
    push_u32(&mut coff, 0); // TimeDateStamp
    push_u32(&mut coff, symtab_ptr); // PointerToSymbolTable
    push_u32(&mut coff, 1); // NumberOfSymbols
    push_u16(&mut coff, 0); // SizeOfOptionalHeader
    push_u16(&mut coff, 0x0004); // IMAGE_FILE_LINE_NUMS_STRIPPED

    // Section Header: `.rsrc`
    coff.extend_from_slice(b".rsrc\0\0\0");
    push_u32(&mut coff, 0); // VirtualSize
    push_u32(&mut coff, 0); // VirtualAddress
    push_u32(&mut coff, rsrc.len() as u32); // SizeOfRawData
    push_u32(&mut coff, raw_data_ptr); // PointerToRawData
    push_u32(&mut coff, reloc_ptr); // PointerToRelocations
    push_u32(&mut coff, 0); // PointerToLinenumbers
    push_u16(&mut coff, reloc_vaddrs.len() as u16); // NumberOfRelocations
    push_u16(&mut coff, 0); // NumberOfLinenumbers
    push_u32(&mut coff, 0x4000_0040); // IMAGE_SCN_CNT_INITIALIZED_DATA | IMAGE_SCN_MEM_READ

    // Section raw data
    coff.extend_from_slice(&rsrc);

    // Relocations (IMAGE_REL_AMD64_ADDR32NB = 3, SymbolTableIndex = 0)
    for vaddr in reloc_vaddrs {
        push_u32(&mut coff, vaddr);
        push_u32(&mut coff, 0); // symbol index 0 = `.rsrc`
        push_u16(&mut coff, 3); // IMAGE_REL_AMD64_ADDR32NB
    }

    // Symbol table: 1 section symbol `.rsrc`
    coff.extend_from_slice(b".rsrc\0\0\0");
    push_u32(&mut coff, 0); // Value
    push_u16(&mut coff, 1); // SectionNumber (1-based)
    push_u16(&mut coff, 0); // Type
    coff.push(3); // StorageClass = IMAGE_SYM_CLASS_STATIC
    coff.push(0); // NumberOfAuxSymbols

    // Empty string table (size = 4)
    push_u32(&mut coff, 4);

    coff
}
