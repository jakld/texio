//! The protocol spoken by `texpresso-xetex -texpresso` over a Unix socket.
//!
//! TeXpresso's `SERVER-PROTOCOL.md` is out of date; this follows the code
//! (`src/engine/main/texpresso_protocol.c`, `fork.c` and `src/frontend/sprotocol.c`):
//!
//! - Both sides first send a 12-byte greeting.
//! - The engine sends queries: a four-letter tag, a `u32` time and the arguments. All numbers
//!   are little-endian, strings end in NUL. Every query is answered, except `SEEN`.
//! - The "time" is the number of tokens TeX has read, not milliseconds.
//! - Output arrives through `APND` (append to a file); file id −1 is the terminal.
//! - `FORK` is a possible answer to `READ`: the engine forks, sends `CHLD` with the child's
//!   socket attached and then sleeps until the child is gone. It then repeats the `READ`.
//! - `FLSH` can be sent before any answer and makes the engine drop its input buffers.
//! - There are no SEEK or WRIT queries: reads carry their position, and `SIZE` and `MTIM`
//!   ask for a file's length and modification time.

use std::collections::VecDeque;
use std::io::{self, IoSliceMut};
use std::mem::MaybeUninit;
use std::os::fd::{AsFd, BorrowedFd, OwnedFd};
use std::os::unix::net::UnixStream;

use rustix::net::{
    RecvAncillaryBuffer, RecvAncillaryMessage, RecvFlags, SendFlags, recvmsg, send as net_send,
};

const HELLO_SERVER: &[u8; 12] = b"TEXPRESSOS01";
const HELLO_ENGINE: &[u8; 12] = b"TEXPRESSOC01";
/// Longer strings and chunks than this mean the stream is out of step.
const MAX_PAYLOAD: usize = 64 << 20;

/// Engine-side number of an open file.
pub type Fid = i32;
/// The file id of the terminal.
pub const STDOUT: Fid = -1;

/// What the engine wants to open a file as.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Kind(pub [u8; 4]);

impl Kind {
    pub const TEX: Kind = Kind(*b"TEX\0");
    pub const PICTURE: Kind = Kind(*b"PICT");

    /// Extensions the engine adds itself when a file is not found (`format_extensions`).
    pub fn extension(self) -> Option<&'static str> {
        Some(match &self.0 {
            b"TEX\0" => ".tex",
            b"TFM\0" => ".tfm",
            b"VF\0\0" => ".vf",
            b"ENC\0" => ".enc",
            b"FMAP" => ".map",
            b"TTF\0" => ".ttf",
            b"TYP1" => ".pfb",
            b"OTF\0" => ".otf",
            _ => return None,
        })
    }
}

/// Identifies one page or bounding box of a picture.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct PictureKey {
    pub kind: i32,
    pub page: i32,
}

#[derive(Debug)]
pub enum Query {
    OpenRead {
        fid: Fid,
        path: String,
        kind: Kind,
    },
    OpenWrite {
        fid: Fid,
        path: String,
    },
    Read {
        fid: Fid,
        pos: u32,
        size: u32,
    },
    Append {
        fid: Fid,
        data: Vec<u8>,
    },
    Close {
        fid: Fid,
    },
    Size {
        fid: Fid,
    },
    Mtime {
        fid: Fid,
    },
    /// The engine has used the file up to `pos`. Not answered.
    Seen {
        fid: Fid,
        pos: u32,
    },
    GetPicture {
        path: String,
        key: PictureKey,
    },
    SetPicture {
        path: String,
        key: PictureKey,
        bounds: [f32; 4],
    },
    /// The engine has forked; `socket` talks to the child.
    Child {
        pid: i32,
        socket: OwnedFd,
    },
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Answer<'a> {
    Done,
    /// The server does not have the file; the engine looks for it itself.
    Pass,
    Open(&'a str),
    Read(&'a [u8]),
    Fork,
    Size(u32),
    Mtime(u32),
    Picture([f32; 4]),
}

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("connection to the engine failed: {0}")]
    Io(#[from] io::Error),
    #[error("the engine sent an unexpected greeting")]
    Handshake,
    #[error("the engine sent an unknown query {0:?}")]
    UnknownQuery(String),
    #[error("the engine sent a malformed {0} query")]
    Malformed(&'static str),
}

/// One end of a connection: buffers input and cuts it into queries.
#[derive(Debug)]
pub struct Channel {
    socket: UnixStream,
    input: Vec<u8>,
    pos: usize,
    fds: VecDeque<OwnedFd>,
    output: Vec<u8>,
    greeted: bool,
}

impl Channel {
    /// Connection to a freshly started engine: sends the greeting and expects one.
    pub fn connect(socket: UnixStream) -> Result<Self, Error> {
        let mut c = Self::resume(socket.into());
        c.greeted = false;
        c.output.extend_from_slice(HELLO_SERVER);
        c.flush()?;
        Ok(c)
    }

    /// Connection to a forked child, which carries on without a greeting.
    pub fn resume(socket: OwnedFd) -> Self {
        Channel {
            socket: socket.into(),
            input: Vec::new(),
            pos: 0,
            fds: VecDeque::new(),
            output: Vec::new(),
            greeted: true,
        }
    }

    pub fn as_fd(&self) -> BorrowedFd<'_> {
        self.socket.as_fd()
    }

    /// Whether the greeting has arrived.
    pub fn greeted(&self) -> bool {
        self.greeted
    }

    /// Receives what is available, blocking if that is nothing. Returns `false` at the end of
    /// the stream.
    pub fn fill(&mut self) -> Result<bool, Error> {
        if self.pos > 0 {
            self.input.drain(..self.pos);
            self.pos = 0;
        }
        let mut chunk = [0u8; 16 * 1024];
        let mut space = [MaybeUninit::uninit(); rustix::cmsg_space!(ScmRights(4))];
        let mut control = RecvAncillaryBuffer::new(&mut space);
        #[cfg(any(target_os = "linux", target_os = "android"))]
        let flags = RecvFlags::CMSG_CLOEXEC;
        #[cfg(not(any(target_os = "linux", target_os = "android")))]
        let flags = RecvFlags::empty();
        let received = loop {
            match recvmsg(
                &self.socket,
                &mut [IoSliceMut::new(&mut chunk)],
                &mut control,
                flags,
            ) {
                Ok(r) => break r.bytes,
                Err(rustix::io::Errno::INTR) => {}
                // the engine was killed with data of ours unread
                Err(rustix::io::Errno::CONNRESET) => break 0,
                Err(e) => return Err(io::Error::from(e).into()),
            }
        };
        for message in control.drain() {
            if let RecvAncillaryMessage::ScmRights(fds) = message {
                for fd in fds {
                    let _ = rustix::io::fcntl_setfd(&fd, rustix::io::FdFlags::CLOEXEC);
                    self.fds.push_back(fd);
                }
            }
        }
        self.input.extend_from_slice(&chunk[..received]);
        Ok(received > 0)
    }

    /// The next complete query in the buffer, if there is one.
    pub fn next_query(&mut self) -> Result<Option<Query>, Error> {
        if !self.greeted {
            let Some(hello) = self.input.get(self.pos..self.pos + HELLO_ENGINE.len()) else {
                return Ok(None);
            };
            if hello != HELLO_ENGINE {
                return Err(Error::Handshake);
            }
            self.pos += HELLO_ENGINE.len();
            self.greeted = true;
        }
        let mut r = Reader {
            data: &self.input[self.pos..],
            pos: 0,
        };
        let query = match parse(&mut r, &mut self.fds) {
            Ok(q) => q,
            Err(Parse::Incomplete) => return Ok(None),
            Err(Parse::Bad(e)) => return Err(e),
        };
        self.pos += r.pos;
        Ok(Some(query))
    }

    pub fn answer(&mut self, answer: Answer) -> Result<(), Error> {
        let out = &mut self.output;
        match answer {
            Answer::Done => out.extend_from_slice(b"DONE"),
            Answer::Pass => out.extend_from_slice(b"PASS"),
            Answer::Fork => out.extend_from_slice(b"FORK"),
            Answer::Open(path) => {
                out.extend_from_slice(b"OPEN");
                out.extend_from_slice(&(path.len() as u32).to_le_bytes());
                out.extend_from_slice(path.as_bytes());
            }
            Answer::Read(data) => {
                out.extend_from_slice(b"READ");
                out.extend_from_slice(&(data.len() as u32).to_le_bytes());
                out.extend_from_slice(data);
            }
            Answer::Size(n) => {
                out.extend_from_slice(b"SIZE");
                out.extend_from_slice(&n.to_le_bytes());
            }
            Answer::Mtime(n) => {
                out.extend_from_slice(b"MTIM");
                out.extend_from_slice(&n.to_le_bytes());
            }
            Answer::Picture(bounds) => {
                out.extend_from_slice(b"GPIC");
                for b in bounds {
                    out.extend_from_slice(&b.to_le_bytes());
                }
            }
        }
        self.flush()
    }

    /// Makes the engine read again whatever it has buffered but not used yet.
    pub fn drop_buffers(&mut self) -> Result<(), Error> {
        self.output.extend_from_slice(b"FLSH");
        self.flush()
    }

    fn flush(&mut self) -> Result<(), Error> {
        // A dead engine must not kill the app with SIGPIPE.
        #[cfg(any(target_os = "linux", target_os = "android"))]
        let flags = SendFlags::NOSIGNAL;
        #[cfg(not(any(target_os = "linux", target_os = "android")))]
        let flags = SendFlags::empty();
        let mut rest = &self.output[..];
        while !rest.is_empty() {
            match net_send(&self.socket, rest, flags) {
                Ok(n) => rest = &rest[n..],
                Err(rustix::io::Errno::INTR) => {}
                Err(e) => {
                    self.output.clear();
                    return Err(io::Error::from(e).into());
                }
            }
        }
        self.output.clear();
        Ok(())
    }
}

enum Parse {
    Incomplete,
    Bad(Error),
}

struct Reader<'a> {
    data: &'a [u8],
    pos: usize,
}

impl<'a> Reader<'a> {
    fn bytes(&mut self, n: usize) -> Result<&'a [u8], Parse> {
        let part = self
            .data
            .get(self.pos..self.pos + n)
            .ok_or(Parse::Incomplete)?;
        self.pos += n;
        Ok(part)
    }

    fn tag(&mut self) -> Result<[u8; 4], Parse> {
        Ok(self.bytes(4)?.try_into().expect("four bytes"))
    }

    fn u32(&mut self) -> Result<u32, Parse> {
        Ok(u32::from_le_bytes(self.tag()?))
    }

    fn i32(&mut self) -> Result<i32, Parse> {
        Ok(i32::from_le_bytes(self.tag()?))
    }

    fn f32(&mut self) -> Result<f32, Parse> {
        Ok(f32::from_le_bytes(self.tag()?))
    }

    fn string(&mut self) -> Result<String, Parse> {
        let rest = &self.data[self.pos..];
        let Some(end) = rest.iter().position(|&b| b == 0) else {
            return Err(if rest.len() > MAX_PAYLOAD {
                Parse::Bad(Error::Malformed("path"))
            } else {
                Parse::Incomplete
            });
        };
        self.pos += end + 1;
        Ok(String::from_utf8_lossy(&rest[..end]).into_owned())
    }
}

fn parse(r: &mut Reader, fds: &mut VecDeque<OwnedFd>) -> Result<Query, Parse> {
    let tag = r.tag()?;
    let _tokens = r.u32()?;
    Ok(match &tag {
        b"OPRD" => Query::OpenRead {
            fid: r.i32()?,
            path: r.string()?,
            kind: Kind(r.tag()?),
        },
        b"OPWR" => {
            let fid = r.i32()?;
            let path = r.string()?;
            r.tag()?;
            Query::OpenWrite { fid, path }
        }
        b"READ" => Query::Read {
            fid: r.i32()?,
            pos: r.u32()?,
            size: r.u32()?,
        },
        b"APND" => {
            let fid = r.i32()?;
            let size = r.u32()? as usize;
            if size > MAX_PAYLOAD {
                return Err(Parse::Bad(Error::Malformed("APND")));
            }
            Query::Append {
                fid,
                data: r.bytes(size)?.to_vec(),
            }
        }
        b"CLOS" => Query::Close { fid: r.i32()? },
        b"SIZE" => Query::Size { fid: r.i32()? },
        b"MTIM" => Query::Mtime { fid: r.i32()? },
        b"SEEN" => Query::Seen {
            fid: r.i32()?,
            pos: r.u32()?,
        },
        b"GPIC" => Query::GetPicture {
            path: r.string()?,
            key: PictureKey {
                kind: r.i32()?,
                page: r.i32()?,
            },
        },
        b"SPIC" => Query::SetPicture {
            path: r.string()?,
            key: PictureKey {
                kind: r.i32()?,
                page: r.i32()?,
            },
            bounds: [r.f32()?, r.f32()?, r.f32()?, r.f32()?],
        },
        b"CHLD" => {
            let pid = r.i32()?;
            let socket = fds
                .pop_front()
                .ok_or(Parse::Bad(Error::Malformed("CHLD")))?;
            Query::Child { pid, socket }
        }
        _ => {
            return Err(Parse::Bad(Error::UnknownQuery(
                String::from_utf8_lossy(&tag).into_owned(),
            )));
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{IoSlice, Read, Write};

    fn query(tag: &[u8; 4], args: &[&[u8]]) -> Vec<u8> {
        let mut v = tag.to_vec();
        v.extend_from_slice(&7u32.to_le_bytes());
        for a in args {
            v.extend_from_slice(a);
        }
        v
    }

    #[test]
    fn greets_and_parses_split_queries() {
        let (server, mut engine) = UnixStream::pair().unwrap();
        let mut c = Channel::connect(server).unwrap();
        let mut hello = [0; 12];
        engine.read_exact(&mut hello).unwrap();
        assert_eq!(&hello, HELLO_SERVER);

        let mut bytes = HELLO_ENGINE.to_vec();
        bytes.extend(query(b"SEEN", &[&3i32.to_le_bytes(), &99u32.to_le_bytes()]));
        bytes.extend(query(
            b"OPRD",
            &[&4i32.to_le_bytes(), b"a/b.tex\0", b"TEX\0"],
        ));
        // one byte at a time: nothing may be parsed too early
        let mut got = Vec::new();
        for b in bytes {
            engine.write_all(&[b]).unwrap();
            assert!(c.fill().unwrap());
            got.extend(c.next_query().unwrap());
        }
        assert!(matches!(got[0], Query::Seen { fid: 3, pos: 99 }));
        assert!(
            matches!(&got[1], Query::OpenRead { fid: 4, path, kind } if path == "a/b.tex" && *kind == Kind::TEX)
        );
        assert_eq!(got.len(), 2);
        drop(engine);
        assert!(!c.fill().unwrap());
    }

    #[test]
    fn answers_are_encoded() {
        let (server, mut engine) = UnixStream::pair().unwrap();
        let mut c = Channel::resume(server.into());
        c.drop_buffers().unwrap();
        c.answer(Answer::Read(b"xyz")).unwrap();
        c.answer(Answer::Open("f")).unwrap();
        drop(c);
        let mut all = Vec::new();
        engine.read_to_end(&mut all).unwrap();
        assert_eq!(all, b"FLSHREAD\x03\0\0\0xyzOPEN\x01\0\0\0f");
    }

    #[test]
    fn child_sockets_are_received() {
        use rustix::net::{SendAncillaryBuffer, SendAncillaryMessage, sendmsg};
        let (server, engine) = UnixStream::pair().unwrap();
        let mut c = Channel::resume(server.into());
        let (ours, theirs) = UnixStream::pair().unwrap();
        let bytes = query(b"CHLD", &[&1234i32.to_le_bytes()]);
        let fds = [theirs.as_fd()];
        let mut space = [MaybeUninit::uninit(); rustix::cmsg_space!(ScmRights(1))];
        let mut control = SendAncillaryBuffer::new(&mut space);
        assert!(control.push(SendAncillaryMessage::ScmRights(&fds)));
        sendmsg(
            &engine,
            &[IoSlice::new(&bytes)],
            &mut control,
            SendFlags::empty(),
        )
        .unwrap();
        c.fill().unwrap();
        let Some(Query::Child { pid: 1234, socket }) = c.next_query().unwrap() else {
            panic!("no child");
        };
        (&ours).write_all(b"hi").unwrap();
        let mut buf = [0; 2];
        UnixStream::from(socket).read_exact(&mut buf).unwrap();
        assert_eq!(&buf, b"hi");
    }

    #[test]
    fn rejects_garbage() {
        let (server, mut engine) = UnixStream::pair().unwrap();
        let mut c = Channel::resume(server.into());
        engine.write_all(b"NOPE\0\0\0\0").unwrap();
        c.fill().unwrap();
        assert!(matches!(c.next_query(), Err(Error::UnknownQuery(_))));
    }
}
