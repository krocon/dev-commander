use serde::{Deserialize, Serialize};

/// Single disassembled machine instruction returned by DAP `disassemble`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DisassemblyInstruction {
    pub address: String,
    pub opcodes: String,
    pub instruction: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub symbol: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_file: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub line: Option<u32>,
}

/// Single row in the Hex Memory Inspector table (`GuiExpert Table`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MemoryRow {
    pub address: String,
    pub hex_bytes: Vec<String>,
    pub ascii: String,
    pub changed_indices: Vec<usize>,
}

/// Complete memory inspector snapshot with formatted hex/ASCII rows and diff highlights.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HexMemorySnapshot {
    pub memory_reference: String,
    pub base_address: u64,
    pub bytes_per_row: usize,
    pub total_bytes: usize,
    pub rows: Vec<MemoryRow>,
}

/// Formats raw memory bytes into [`MemoryRow`] entries with ASCII preview and changed-byte indices.
///
/// If `bytes_per_row == 0`, defaults to 16 bytes per row.
pub fn build_hex_memory_rows(
    base_addr: u64,
    bytes: &[u8],
    prev_bytes: Option<&[u8]>,
    bytes_per_row: usize,
) -> Vec<MemoryRow> {
    let width = if bytes_per_row == 0 {
        16
    } else {
        bytes_per_row
    };
    let mut rows = Vec::with_capacity(bytes.len().div_ceil(width));

    for (chunk_idx, chunk) in bytes.chunks(width).enumerate() {
        let offset = chunk_idx.saturating_mul(width);
        let row_addr = base_addr.saturating_add(offset as u64);
        let mut hex_bytes = Vec::with_capacity(chunk.len());
        let mut ascii = String::with_capacity(chunk.len());
        let mut changed_indices = Vec::new();

        for (col_idx, &byte) in chunk.iter().enumerate() {
            hex_bytes.push(format!("{byte:02x}"));
            let ch = if (0x20..=0x7e).contains(&byte) {
                byte as char
            } else {
                '.'
            };
            ascii.push(ch);

            if let Some(prev) = prev_bytes {
                let global_idx = offset.saturating_add(col_idx);
                if prev.get(global_idx).copied() != Some(byte) {
                    changed_indices.push(col_idx);
                }
            }
        }

        rows.push(MemoryRow {
            address: format!("0x{row_addr:016x}"),
            hex_bytes,
            ascii,
            changed_indices,
        });
    }

    rows
}

/// Returns a deterministic mock disassembly listing for tests and browser preview mode.
pub fn mock_disassembly_listing() -> Vec<DisassemblyInstruction> {
    vec![
        DisassemblyInstruction {
            address: "0x0000000100003f40".to_string(),
            opcodes: "55".to_string(),
            instruction: "push   rbp".to_string(),
            symbol: Some("dc_checkout::apply_discount".to_string()),
            source_file: Some("/workspace/src/checkout.rs".to_string()),
            line: Some(1),
        },
        DisassemblyInstruction {
            address: "0x0000000100003f41".to_string(),
            opcodes: "48 89 e5".to_string(),
            instruction: "mov    rbp, rsp".to_string(),
            symbol: None,
            source_file: Some("/workspace/src/checkout.rs".to_string()),
            line: Some(1),
        },
        DisassemblyInstruction {
            address: "0x0000000100003f44".to_string(),
            opcodes: "f2 0f 59 c1".to_string(),
            instruction: "mulsd  xmm0, xmm1".to_string(),
            symbol: None,
            source_file: Some("/workspace/src/checkout.rs".to_string()),
            line: Some(2),
        },
        DisassemblyInstruction {
            address: "0x0000000100003f48".to_string(),
            opcodes: "f2 0f 5c d0".to_string(),
            instruction: "subsd  xmm2, xmm0".to_string(),
            symbol: None,
            source_file: Some("/workspace/src/checkout.rs".to_string()),
            line: Some(3),
        },
        DisassemblyInstruction {
            address: "0x0000000100003f4c".to_string(),
            opcodes: "5d c3".to_string(),
            instruction: "pop    rbp; ret".to_string(),
            symbol: None,
            source_file: Some("/workspace/src/checkout.rs".to_string()),
            line: Some(4),
        },
    ]
}

/// Returns a deterministic mock [`HexMemorySnapshot`] with changed bytes highlighted.
pub fn mock_memory_snapshot() -> HexMemorySnapshot {
    let base_address: u64 = 0x0000_7ff6_0010_4000;
    let prev = b"DevCommander\x00\x00\x01\x00state=init\x00\x00\x00\x00\x00\x00";
    let curr = b"DevCommander\x00\x00\x02\x00state=step\x00\x00\x00\x00\x00\x00";
    let bytes_per_row = 16;
    let rows = build_hex_memory_rows(base_address, curr, Some(prev), bytes_per_row);
    HexMemorySnapshot {
        memory_reference: format!("0x{base_address:016x}"),
        base_address,
        bytes_per_row,
        total_bytes: curr.len(),
        rows,
    }
}
