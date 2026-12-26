//! In-memory listing of archive members (`.zip`, `.tar`, `.tar.gz`/`.tgz`,
//! `.7z`, `.rar`) without extracting any files to disk.
//!
//! Each entry is emitted as `<archive_name>/<entry_path>` so searches for
//! either `rapport.pdf` or `archive.zip/rapport.pdf` match directly.

use std::fs::File;
use std::io::{BufReader, Read, Seek, SeekFrom};
use std::path::Path;

use flate2::read::GzDecoder;
use zip::ZipArchive;

use super::ExtractError;

const RAR4_MAGIC: &[u8; 7] = b"Rar!\x1a\x07\x00";
const RAR5_MAGIC: &[u8; 8] = b"Rar!\x1a\x07\x01\x00";
const SEVENZ_MAGIC: &[u8; 6] = b"7z\xbc\xaf\x27\x1c";
const ZIP_MAGIC: &[u8; 4] = b"PK\x03\x04";
const ZIP_EMPTY_MAGIC: &[u8; 4] = b"PK\x05\x06";
const GZIP_MAGIC: &[u8; 2] = &[0x1f, 0x8b];

/// Maximum number of entries listed from a single archive so a pathological
/// archive cannot monopolize a worker.
const MAX_ENTRIES: usize = 50_000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ArchiveFormat {
    Zip,
    TarGz,
    Tar,
    SevenZ,
    Rar,
}

fn detect_format(path: &Path, header: &[u8]) -> Option<ArchiveFormat> {
    if header.starts_with(RAR5_MAGIC) || header.starts_with(RAR4_MAGIC) {
        return Some(ArchiveFormat::Rar);
    }
    if header.starts_with(SEVENZ_MAGIC) {
        return Some(ArchiveFormat::SevenZ);
    }
    if header.starts_with(ZIP_MAGIC) || header.starts_with(ZIP_EMPTY_MAGIC) {
        return Some(ArchiveFormat::Zip);
    }
    if header.starts_with(GZIP_MAGIC) {
        return Some(ArchiveFormat::TarGz);
    }
    let name = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or_default()
        .to_ascii_lowercase();
    if name.ends_with(".tar.gz") || name.ends_with(".tgz") {
        Some(ArchiveFormat::TarGz)
    } else if name.ends_with(".tar") {
        Some(ArchiveFormat::Tar)
    } else if name.ends_with(".zip") {
        Some(ArchiveFormat::Zip)
    } else if name.ends_with(".7z") {
        Some(ArchiveFormat::SevenZ)
    } else if name.ends_with(".rar") {
        Some(ArchiveFormat::Rar)
    } else {
        None
    }
}

/// Read the member paths of an archive without decompressing payloads to disk.
pub fn extract_archive(path: &Path, limit: usize) -> Result<String, ExtractError> {
    let mut file = File::open(path)?;
    let mut head = [0u8; 16];
    let n = file.read(&mut head)?;
    file.seek(SeekFrom::Start(0))?;

    let format = detect_format(path, &head[..n])
        .ok_or_else(|| ExtractError::Parse("unrecognised archive format".into()))?;
    let archive_name = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("archive");

    let mut out = String::new();
    match format {
        ArchiveFormat::Zip => list_zip(file, archive_name, limit, &mut out)?,
        ArchiveFormat::Tar => list_tar(BufReader::new(file), archive_name, limit, &mut out)?,
        ArchiveFormat::TarGz => {
            let gz = GzDecoder::new(BufReader::new(file));
            list_tar(gz, archive_name, limit, &mut out)?;
        }
        ArchiveFormat::SevenZ => list_7z(path, archive_name, limit, &mut out)?,
        ArchiveFormat::Rar => list_rar(file, archive_name, limit, &mut out)?,
    }
    Ok(out)
}

fn push_entry(out: &mut String, archive_name: &str, raw_entry: &str, limit: usize) -> bool {
    let trimmed = raw_entry
        .trim_matches(['\0', '\r', '\n'])
        .trim_start_matches("./")
        .trim_start_matches(".\\")
        .trim_start_matches(['/', '\\']);
    if trimmed.is_empty() {
        return true;
    }
    let normalized = if trimmed.contains('\\') {
        std::borrow::Cow::Owned(trimmed.replace('\\', "/"))
    } else {
        std::borrow::Cow::Borrowed(trimmed)
    };
    let line_len = archive_name.len() + 1 + normalized.len() + 1;
    if !out.is_empty() && out.len() + line_len > limit {
        return false;
    }
    out.push_str(archive_name);
    out.push('/');
    out.push_str(&normalized);
    out.push('\n');
    out.len() < limit
}

fn list_zip(
    file: File,
    archive_name: &str,
    limit: usize,
    out: &mut String,
) -> Result<(), ExtractError> {
    let archive =
        ZipArchive::new(BufReader::new(file)).map_err(|e| ExtractError::Parse(e.to_string()))?;
    for i in 0..archive.len().min(MAX_ENTRIES) {
        let Some(Ok(name)) = archive.name_for_index(i) else {
            continue;
        };
        if !push_entry(out, archive_name, &name, limit) {
            break;
        }
    }
    Ok(())
}

fn list_tar<R: Read>(
    reader: R,
    archive_name: &str,
    limit: usize,
    out: &mut String,
) -> Result<(), ExtractError> {
    let mut archive = tar::Archive::new(reader);
    let entries = archive
        .entries()
        .map_err(|e| ExtractError::Parse(e.to_string()))?;
    for (idx, entry) in entries.enumerate() {
        if idx >= MAX_ENTRIES {
            break;
        }
        let entry = entry.map_err(|e| ExtractError::Parse(e.to_string()))?;
        let path = entry
            .path()
            .map_err(|e| ExtractError::Parse(e.to_string()))?;
        let path_str = path.to_string_lossy();
        if !push_entry(out, archive_name, &path_str, limit) {
            break;
        }
    }
    Ok(())
}

fn list_7z(
    path: &Path,
    archive_name: &str,
    limit: usize,
    out: &mut String,
) -> Result<(), ExtractError> {
    let archive = sevenz_rust2::Archive::open(path).map_err(|e| {
        let msg = e.to_string();
        let lower = msg.to_ascii_lowercase();
        if lower.contains("password") || lower.contains("encrypt") {
            ExtractError::Encrypted
        } else {
            ExtractError::Parse(msg)
        }
    })?;
    for entry in archive.files.iter().take(MAX_ENTRIES) {
        if entry.is_anti_item || entry.name.is_empty() {
            continue;
        }
        let name = if entry.is_directory && !entry.name.ends_with('/') {
            format!("{}/", entry.name)
        } else {
            entry.name.clone()
        };
        if !push_entry(out, archive_name, &name, limit) {
            break;
        }
    }
    Ok(())
}

fn list_rar(
    file: File,
    archive_name: &str,
    limit: usize,
    out: &mut String,
) -> Result<(), ExtractError> {
    let mut reader = BufReader::new(file);
    let mut magic = [0u8; 8];
    reader.read_exact(&mut magic[..7])?;
    if &magic[..7] == RAR4_MAGIC {
        return list_rar4(&mut reader, archive_name, limit, out);
    }
    reader.read_exact(&mut magic[7..8])?;
    if &magic == RAR5_MAGIC {
        return list_rar5(&mut reader, archive_name, limit, out);
    }
    Err(ExtractError::Parse("invalid RAR header".into()))
}

fn list_rar4<R: Read + Seek>(
    reader: &mut R,
    archive_name: &str,
    limit: usize,
    out: &mut String,
) -> Result<(), ExtractError> {
    const MHD_PASSWORD: u16 = 0x0080;
    const LONG_BLOCK: u16 = 0x8000;
    const LHD_UNICODE: u16 = 0x0200;

    let mut count = 0usize;
    loop {
        if count >= MAX_ENTRIES {
            break;
        }
        let block_start = reader.stream_position()?;
        let mut head = [0u8; 7];
        match reader.read_exact(&mut head) {
            Ok(()) => {}
            Err(e) if e.kind() == std::io::ErrorKind::UnexpectedEof => break,
            Err(e) => return Err(e.into()),
        }
        let head_type = head[2];
        let head_flags = u16::from_le_bytes([head[3], head[4]]);
        let head_size = u16::from_le_bytes([head[5], head[6]]) as u64;
        if head_size < 7 {
            break;
        }

        if head_type == 0x73 && (head_flags & MHD_PASSWORD) != 0 {
            return Err(ExtractError::Encrypted);
        }
        // End of archive marker.
        if head_type == 0x7b {
            break;
        }

        let has_add_size = (head_flags & LONG_BLOCK) != 0 || head_type == 0x74;
        let rest_len = (head_size - 7) as usize;
        let mut rest = vec![0u8; rest_len];
        reader.read_exact(&mut rest)?;

        let add_size = if has_add_size && rest.len() >= 4 {
            u32::from_le_bytes([rest[0], rest[1], rest[2], rest[3]]) as u64
        } else {
            0
        };

        if head_type == 0x74 && rest.len() >= 25 {
            // Fixed RAR4 file header layout after the 7-byte base header:
            // +0..4 PACK_SIZE, +19..21 NAME_SIZE, +25.. FILE_NAME
            let name_size = u16::from_le_bytes([rest[19], rest[20]]) as usize;
            let raw_name = &rest[25..rest.len().min(25 + name_size)];
            let name = if (head_flags & LHD_UNICODE) != 0 {
                // Unicode-encoded RAR4 names put the OEM/ASCII name before NUL;
                // fall back to it cleanly without needing the full bit-decoder.
                let prefix = raw_name.split(|&b| b == 0).next().unwrap_or(raw_name);
                String::from_utf8_lossy(prefix).into_owned()
            } else {
                String::from_utf8_lossy(raw_name).into_owned()
            };
            count += 1;
            if !push_entry(out, archive_name, &name, limit) {
                break;
            }
        }

        let next = block_start
            .checked_add(head_size)
            .and_then(|p| p.checked_add(add_size))
            .ok_or_else(|| ExtractError::Parse("RAR4 offset overflow".into()))?;
        reader.seek(SeekFrom::Start(next))?;
    }
    Ok(())
}

fn read_vint<R: Read>(reader: &mut R) -> Result<Option<u64>, ExtractError> {
    let mut value = 0u64;
    for shift in (0..64).step_by(7) {
        let mut b = [0u8; 1];
        match reader.read_exact(&mut b) {
            Ok(()) => {}
            Err(e) if shift == 0 && e.kind() == std::io::ErrorKind::UnexpectedEof => {
                return Ok(None);
            }
            Err(e) => return Err(e.into()),
        }
        value |= u64::from(b[0] & 0x7f) << shift;
        if (b[0] & 0x80) == 0 {
            return Ok(Some(value));
        }
    }
    Err(ExtractError::Parse("RAR5 vint overflow".into()))
}

fn read_vint_slice(data: &[u8], pos: &mut usize) -> Option<u64> {
    let mut value = 0u64;
    for shift in (0..64).step_by(7) {
        let &b = data.get(*pos)?;
        *pos += 1;
        value |= u64::from(b & 0x7f) << shift;
        if (b & 0x80) == 0 {
            return Some(value);
        }
    }
    None
}

fn list_rar5<R: Read + Seek>(
    reader: &mut R,
    archive_name: &str,
    limit: usize,
    out: &mut String,
) -> Result<(), ExtractError> {
    const HFL_EXTRA: u64 = 0x01;
    const HFL_DATA: u64 = 0x02;
    const FFL_MTIME: u64 = 0x02;
    const FFL_CRC32: u64 = 0x04;
    const HEAD_FILE: u64 = 2;
    const HEAD_CRYPT: u64 = 4;
    const HEAD_ENDARC: u64 = 5;

    let mut count = 0usize;
    loop {
        if count >= MAX_ENTRIES {
            break;
        }
        let mut crc = [0u8; 4];
        match reader.read_exact(&mut crc) {
            Ok(()) => {}
            Err(e) if e.kind() == std::io::ErrorKind::UnexpectedEof => break,
            Err(e) => return Err(e.into()),
        }
        let Some(header_size) = read_vint(reader)? else {
            break;
        };
        if header_size == 0 || header_size > (16 << 20) {
            break;
        }
        let body_start = reader.stream_position()?;
        let mut body = vec![0u8; header_size as usize];
        reader.read_exact(&mut body)?;

        let mut pos = 0usize;
        let Some(header_type) = read_vint_slice(&body, &mut pos) else {
            break;
        };
        let Some(flags) = read_vint_slice(&body, &mut pos) else {
            break;
        };
        if (flags & HFL_EXTRA) != 0 && read_vint_slice(&body, &mut pos).is_none() {
            break;
        }
        let data_size = if (flags & HFL_DATA) != 0 {
            match read_vint_slice(&body, &mut pos) {
                Some(sz) => sz,
                None => break,
            }
        } else {
            0
        };

        if header_type == HEAD_CRYPT {
            return Err(ExtractError::Encrypted);
        }
        if header_type == HEAD_ENDARC {
            break;
        }
        if header_type == HEAD_FILE {
            let Some(file_flags) = read_vint_slice(&body, &mut pos) else {
                break;
            };
            let _unp_size = read_vint_slice(&body, &mut pos);
            let _attrs = read_vint_slice(&body, &mut pos);
            if (file_flags & FFL_MTIME) != 0 {
                pos = pos.saturating_add(4);
            }
            if (file_flags & FFL_CRC32) != 0 {
                pos = pos.saturating_add(4);
            }
            let _comp_info = read_vint_slice(&body, &mut pos);
            let _host_os = read_vint_slice(&body, &mut pos);
            if let Some(name_len) = read_vint_slice(&body, &mut pos) {
                let end = pos.saturating_add(name_len as usize).min(body.len());
                if pos < end {
                    let name = String::from_utf8_lossy(&body[pos..end]);
                    count += 1;
                    if !push_entry(out, archive_name, &name, limit) {
                        break;
                    }
                }
            }
        }

        let next = body_start
            .checked_add(header_size)
            .and_then(|p| p.checked_add(data_size))
            .ok_or_else(|| ExtractError::Parse("RAR5 offset overflow".into()))?;
        reader.seek(SeekFrom::Start(next))?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use flate2::write::GzEncoder;
    use flate2::Compression;
    use std::io::Write;
    use tempfile::tempdir;
    use zip::write::SimpleFileOptions;
    use zip::ZipWriter;

    fn write_rar5_vint(buf: &mut Vec<u8>, mut val: u64) {
        loop {
            let byte = (val & 0x7f) as u8;
            val >>= 7;
            if val == 0 {
                buf.push(byte);
                break;
            } else {
                buf.push(byte | 0x80);
            }
        }
    }

    #[test]
    fn lists_zip_members_without_extracting() {
        let dir = tempdir().unwrap();
        let archive_path = dir.path().join("archive.zip");
        {
            let file = File::create(&archive_path).unwrap();
            let mut zip = ZipWriter::new(file);
            let opts = SimpleFileOptions::default();
            zip.start_file("docs/rapport.pdf", opts).unwrap();
            zip.write_all(b"dummy pdf bytes").unwrap();
            zip.start_file("notes.txt", opts).unwrap();
            zip.write_all(b"hello").unwrap();
            zip.finish().unwrap();
        }
        let text = extract_archive(&archive_path, 4096).unwrap();
        assert!(text.contains("archive.zip/docs/rapport.pdf"));
        assert!(text.contains("archive.zip/notes.txt"));
        assert!(!text.contains("dummy pdf bytes"));
    }

    #[test]
    fn lists_targz_members_without_extracting() {
        let dir = tempdir().unwrap();
        let archive_path = dir.path().join("bundle.tar.gz");
        {
            let file = File::create(&archive_path).unwrap();
            let gz = GzEncoder::new(file, Compression::default());
            let mut tar = tar::Builder::new(gz);
            let payload = b"secret inside tar";
            let mut header = tar::Header::new_gnu();
            header.set_size(payload.len() as u64);
            header.set_mode(0o644);
            header.set_cksum();
            tar.append_data(&mut header, "src/main.rs", &payload[..])
                .unwrap();
            let gz = tar.into_inner().unwrap();
            gz.finish().unwrap();
        }
        let text = extract_archive(&archive_path, 4096).unwrap();
        assert!(text.contains("bundle.tar.gz/src/main.rs"));
        assert!(!text.contains("secret inside tar"));
    }

    #[test]
    fn lists_rar4_and_rar5_headers() {
        let dir = tempdir().unwrap();
        // Minimal RAR5 stream with a file header for "rapport.pdf".
        let rar5_path = dir.path().join("pack5.rar");
        {
            let mut data = Vec::new();
            data.extend_from_slice(RAR5_MAGIC);
            let mut body = Vec::new();
            write_rar5_vint(&mut body, 2); // HEAD_FILE
            write_rar5_vint(&mut body, 0); // flags
            write_rar5_vint(&mut body, 0); // file_flags
            write_rar5_vint(&mut body, 123); // unp_size
            write_rar5_vint(&mut body, 0); // attrs
            write_rar5_vint(&mut body, 0); // comp_info
            write_rar5_vint(&mut body, 0); // host_os
            let name = b"docs/rapport.pdf";
            write_rar5_vint(&mut body, name.len() as u64);
            body.extend_from_slice(name);
            data.extend_from_slice(&[0u8; 4]); // CRC placeholder
            write_rar5_vint(&mut data, body.len() as u64);
            data.extend_from_slice(&body);
            std::fs::write(&rar5_path, data).unwrap();
        }
        let text5 = extract_archive(&rar5_path, 4096).unwrap();
        assert!(text5.contains("pack5.rar/docs/rapport.pdf"));

        // Minimal RAR4 stream with a file header (0x74) for "facture.txt".
        let rar4_path = dir.path().join("pack4.rar");
        {
            let mut data = Vec::new();
            data.extend_from_slice(RAR4_MAGIC);
            let name = b"facture.txt";
            let head_size = (7 + 25 + name.len()) as u16;
            data.extend_from_slice(&[0u8; 2]); // CRC
            data.push(0x74); // HEAD_TYPE = file
            data.extend_from_slice(&0u16.to_le_bytes()); // HEAD_FLAGS
            data.extend_from_slice(&head_size.to_le_bytes());
            let mut rest = vec![0u8; 25];
            rest[19..21].copy_from_slice(&(name.len() as u16).to_le_bytes());
            data.extend_from_slice(&rest);
            data.extend_from_slice(name);
            std::fs::write(&rar4_path, data).unwrap();
        }
        let text4 = extract_archive(&rar4_path, 4096).unwrap();
        assert!(text4.contains("pack4.rar/facture.txt"));
    }

    #[test]
    fn empty_7z_archive_is_parsed_cleanly() {
        let dir = tempdir().unwrap();
        let path = dir.path().join("empty.7z");
        // Valid 32-byte 7z signature header pointing to an empty next header (CRC 0, size 0).
        let mut bytes = [0u8; 32];
        bytes[..6].copy_from_slice(SEVENZ_MAGIC);
        bytes[6] = 0; // major
        bytes[7] = 4; // minor
                      // StartHeaderCRC for bytes[12..32] (all zeros = 0x5c334a08... wait, let's verify or let sevenz-rust2 test real headers).
                      // Compute IEEE CRC32 for bytes[12..32] = 20 zero bytes: 0x1E088CE6? Actually let's compute in-place!
        fn crc32(slice: &[u8]) -> u32 {
            let mut c = 0xffff_ffffu32;
            for &b in slice {
                c ^= u32::from(b);
                for _ in 0..8 {
                    c = if (c & 1) != 0 {
                        (c >> 1) ^ 0xedb8_8320
                    } else {
                        c >> 1
                    };
                }
            }
            !c
        }
        // Bytes 20..28 = NextHeaderSize (0), Bytes 28..32 = NextHeaderCRC (crc32(&[]) = 0).
        let start_crc = crc32(&bytes[12..32]);
        bytes[8..12].copy_from_slice(&start_crc.to_le_bytes());
        std::fs::write(&path, bytes).unwrap();
        let text = extract_archive(&path, 4096).unwrap();
        assert!(text.is_empty());
    }
}
