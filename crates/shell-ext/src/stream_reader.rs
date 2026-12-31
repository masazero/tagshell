//! Safe `std::io::Read + Seek` adapter around COM `IStream` for out-of-process shell handlers.

use core_meta::MediaFormat;
use std::io::{self, Read, Seek, SeekFrom};
use windows::Win32::System::Com::{
    IStream, STATFLAG_DEFAULT, STATSTG, STREAM_SEEK_CUR, STREAM_SEEK_END, STREAM_SEEK_SET,
};

pub struct ComStreamReader {
    stream: IStream,
    size: u64,
    format_hint: MediaFormat,
}

impl ComStreamReader {
    pub fn new(stream: IStream) -> io::Result<Self> {
        let mut stat = STATSTG::default();
        unsafe {
            stream
                .Stat(&mut stat, STATFLAG_DEFAULT)
                .map_err(|e| io::Error::other(e.to_string()))?;
        }
        let size = stat.cbSize;
        let format_hint = if !stat.pwcsName.is_null() {
            let name = unsafe { stat.pwcsName.to_string().unwrap_or_default() };
            unsafe {
                windows::Win32::System::Com::CoTaskMemFree(Some(stat.pwcsName.0 as _));
            }
            MediaFormat::from_path(std::path::Path::new(&name))
        } else {
            MediaFormat::Unknown
        };

        Ok(Self {
            stream,
            size,
            format_hint,
        })
    }

    pub fn file_size(&self) -> u64 {
        self.size
    }

    pub fn format_hint(&self) -> MediaFormat {
        self.format_hint
    }
}

impl Read for ComStreamReader {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if buf.is_empty() {
            return Ok(0);
        }
        let to_read = buf.len().min(u32::MAX as usize) as u32;
        let mut bytes_read = 0u32;
        let hr = unsafe {
            self.stream
                .Read(buf.as_mut_ptr() as *mut _, to_read, Some(&mut bytes_read))
        };
        if hr.is_err() {
            return Err(io::Error::other(hr.message()));
        }
        Ok(bytes_read as usize)
    }
}

impl Seek for ComStreamReader {
    fn seek(&mut self, pos: SeekFrom) -> io::Result<u64> {
        let (delta, origin) = match pos {
            SeekFrom::Start(off) => (off as i64, STREAM_SEEK_SET),
            SeekFrom::Current(off) => (off, STREAM_SEEK_CUR),
            SeekFrom::End(off) => (off, STREAM_SEEK_END),
        };
        let mut new_pos = 0u64;
        unsafe {
            self.stream
                .Seek(delta, origin, Some(&mut new_pos))
                .map_err(|e| io::Error::other(e.to_string()))?;
        }
        Ok(new_pos)
    }
}
