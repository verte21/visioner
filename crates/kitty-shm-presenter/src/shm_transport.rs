use std::io::Write;

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use flate2::Compression;
use flate2::write::ZlibEncoder;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TransportMode {
    PosixShm,
    ZlibInline,
}

pub fn encode_zlib_kitty_upload(
    out: &mut Vec<u8>,
    image_id: u32,
    width: u32,
    height: u32,
    rgba: &[u8],
) {
    let mut encoder = ZlibEncoder::new(Vec::new(), Compression::fast());
    let _ = encoder.write_all(rgba);
    let compressed = encoder.finish().unwrap_or_default();
    let encoded = STANDARD.encode(&compressed);
    let bytes = encoded.as_bytes();
    let chunk_size = 4096usize;

    if bytes.is_empty() {
        return;
    }

    let mut offset = 0usize;
    let mut first = true;
    while offset < bytes.len() {
        let end = (offset + chunk_size).min(bytes.len());
        let more = usize::from(end < bytes.len());
        if first {
            let _ = write!(
                out,
                "\x1b_Ga=t,f=32,o=z,t=d,s={width},v={height},i={image_id},q=2,m={more};"
            );
            first = false;
        } else {
            let _ = write!(out, "\x1b_Gm={more};");
        }
        out.extend_from_slice(&bytes[offset..end]);
        out.extend_from_slice(b"\x1b\\");
        offset = end;
    }
}

#[cfg(unix)]
pub fn write_posix_shm_and_encode_upload(
    out: &mut Vec<u8>,
    image_id: u32,
    width: u32,
    height: u32,
    rgba: &[u8],
    shm_seq: u64,
) -> bool {
    use std::ffi::CString;
    let name = format!("/rex-stage-{}-{shm_seq}", std::process::id());
    let Ok(c_name) = CString::new(name.as_str()) else {
        return false;
    };
    let byte_len = rgba.len();
    if byte_len == 0 {
        return false;
    }

    // SAFETY: POSIX shm_open/ftruncate/mmap called with validated NUL-terminated name and non-zero size.
    let ok = unsafe {
        let fd = libc::shm_open(
            c_name.as_ptr(),
            libc::O_CREAT | libc::O_RDWR,
            0o600,
        );
        if fd < 0 {
            false
        } else if libc::ftruncate(fd, byte_len as libc::off_t) != 0 {
            libc::close(fd);
            libc::shm_unlink(c_name.as_ptr());
            false
        } else {
            let ptr = libc::mmap(
                std::ptr::null_mut(),
                byte_len,
                libc::PROT_WRITE,
                libc::MAP_SHARED,
                fd,
                0,
            );
            libc::close(fd);
            if ptr == libc::MAP_FAILED {
                libc::shm_unlink(c_name.as_ptr());
                false
            } else {
                std::ptr::copy_nonoverlapping(rgba.as_ptr(), ptr.cast::<u8>(), byte_len);
                libc::munmap(ptr, byte_len);
                true
            }
        }
    };

    if !ok {
        return false;
    }

    let name_b64 = STANDARD.encode(name.as_bytes());
    let _ = write!(
        out,
        "\x1b_Ga=t,f=32,t=s,s={width},v={height},i={image_id},q=2;{name_b64}\x1b\\"
    );
    true
}

#[cfg(not(unix))]
pub fn write_posix_shm_and_encode_upload(
    _out: &mut Vec<u8>,
    _image_id: u32,
    _width: u32,
    _height: u32,
    _rgba: &[u8],
    _shm_seq: u64,
) -> bool {
    false
}

pub fn encode_placement(
    out: &mut Vec<u8>,
    image_id: u32,
    placement_id: u32,
    row_1idx: u16,
    col_1idx: u16,
    sub_x: u16,
    sub_y: u16,
    z_index: i32,
) {
    let _ = write!(
        out,
        "\x1b[{row_1idx};{col_1idx}H\x1b_Ga=p,i={image_id},p={placement_id},X={sub_x},Y={sub_y},z={z_index},C=1,q=2\x1b\\"
    );
}

pub fn encode_delete_placement(out: &mut Vec<u8>, image_id: u32, placement_id: u32) {
    let _ = write!(
        out,
        "\x1b_Ga=d,d=i,i={image_id},p={placement_id},q=2\x1b\\"
    );
}

pub fn encode_delete_all(out: &mut Vec<u8>) {
    out.extend_from_slice(b"\x1b_Ga=d,d=A,q=2\x1b\\");
}
