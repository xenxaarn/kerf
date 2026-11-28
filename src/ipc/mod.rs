//! Opt-in local IPC: same-UID credentials, private directory, bounded nonblocking I/O.
use crate::state::CompositorState;
use anyhow::{Context, Result};
use serde::Deserialize;
use std::{
    io::{Read, Write},
    os::unix::{
        fs::{MetadataExt, PermissionsExt},
        net::{UnixListener, UnixStream},
    },
    path::PathBuf,
    time::{Duration, Instant},
};
const LIMIT: usize = 4096;
#[derive(Debug, Deserialize)]
#[serde(tag = "command", rename_all = "snake_case", deny_unknown_fields)]
pub enum Request {
    Status {},
    Workspace { number: u8 },
}
pub fn parse(bytes: &[u8]) -> Result<Request> {
    anyhow::ensure!(bytes.len() <= LIMIT, "request too large");
    let request: Request = serde_json::from_slice(bytes).context("invalid IPC JSON")?;
    if let Request::Workspace { number } = request {
        anyhow::ensure!((1..=9).contains(&number), "workspace must be 1..=9");
    }
    Ok(request)
}
struct Peer {
    stream: UnixStream,
    input: Vec<u8>,
    output: Option<Vec<u8>>,
    written: usize,
    deadline: Instant,
}
pub struct Server {
    listener: UnixListener,
    path: PathBuf,
    identity: (u64, u64),
    peers: Vec<Peer>,
}
impl Server {
    pub fn bind(socket: &std::ffi::OsStr) -> Result<Self> {
        let runtime = PathBuf::from(
            std::env::var_os("XDG_RUNTIME_DIR").context("IPC requires XDG_RUNTIME_DIR")?,
        );
        let metadata =
            std::fs::symlink_metadata(&runtime).context("inspect IPC runtime directory")?;
        let uid = smithay::reexports::rustix::process::getuid().as_raw();
        anyhow::ensure!(
            metadata.is_dir() && metadata.uid() == uid && metadata.mode() & 0o077 == 0,
            "IPC requires an owned private runtime directory"
        );
        let mut name = socket.to_owned();
        name.push(".kerf-ipc");
        anyhow::ensure!(
            std::path::Path::new(&name).components().count() == 1,
            "invalid IPC socket name"
        );
        let path = runtime.join(name);
        // Never remove an existing path, including stale sockets or symlinks.
        let listener = UnixListener::bind(&path).context("bind private IPC socket")?;
        let metadata = std::fs::symlink_metadata(&path)?;
        let server = Self {
            listener,
            path,
            identity: (metadata.dev(), metadata.ino()),
            peers: Vec::new(),
        };
        std::fs::set_permissions(&server.path, std::fs::Permissions::from_mode(0o600))?;
        server.listener.set_nonblocking(true)?;
        tracing::info!(path=?server.path,"IPC ready; same-UID clients only");
        Ok(server)
    }
    pub fn dispatch(&mut self, state: &mut CompositorState) {
        for _ in 0..16 {
            let stream = match self.listener.accept() {
                Ok((stream, _)) => stream,
                Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => break,
                Err(error) => {
                    tracing::warn!(%error,"IPC accept failed");
                    break;
                }
            };
            let uid = smithay::reexports::rustix::process::getuid();
            if self.peers.len() >= 16
                || !smithay::reexports::rustix::net::sockopt::socket_peercred(&stream)
                    .is_ok_and(|cred| cred.uid == uid)
            {
                continue;
            }
            if stream.set_nonblocking(true).is_err() {
                continue;
            }
            self.peers.push(Peer {
                stream,
                input: Vec::new(),
                output: None,
                written: 0,
                deadline: Instant::now() + Duration::from_secs(2),
            });
        }
        self.peers.retain_mut(|peer|{
            // An older partial status response must not finish after lock admission.
            if state.session_lock.is_locked() && peer.output.is_some(){return false;}
            if Instant::now()>=peer.deadline{return false;}
            if peer.output.is_none(){
                let mut buffer=[0;1024];
                // Four bounded reads per tick prevent one peer monopolizing the loop.
                for _ in 0..4 {
                    match peer.stream.read(&mut buffer){
                        Ok(0)=>return false,
                        Ok(n)=>{
                            peer.input.extend_from_slice(&buffer[..n]);
                            if peer.input.len()>LIMIT{return false;}
                            if let Some(end)=peer.input.iter().position(|byte|*byte==b'\n'){
                                let reply=match parse(&peer.input[..end]){
                                    _ if state.session_lock.is_locked()=>serde_json::json!({"ok":false,"error":"session locked"}),
                                    Ok(Request::Status {})=>serde_json::json!({"ok":true,"workspace":state.active_workspace+1,"windows":state.space.elements().count(),"native":state.native_session}),
                                    Ok(Request::Workspace{number})=>{state.switch_workspace(number);serde_json::json!({"ok":state.active_workspace+1==usize::from(number),"workspace":state.active_workspace+1})},
                                    Err(error)=>serde_json::json!({"ok":false,"error":error.to_string()}),
                                };
                                let mut output=reply.to_string().into_bytes();output.push(b'\n');peer.output=Some(output);break;
                            }
                        },
                        Err(error) if error.kind()==std::io::ErrorKind::WouldBlock=>break,
                        Err(_)=>return false,
                    }
                }
            }
            if let Some(output)=&peer.output{
                match peer.stream.write(&output[peer.written..]){
                    Ok(0)=>return false,
                    Ok(n)=>peer.written+=n,
                    Err(error) if error.kind()==std::io::ErrorKind::WouldBlock=>{},
                    Err(_)=>return false,
                }
                if peer.written==output.len(){return false;}
            }
            true
        });
    }
}
impl Drop for Server {
    fn drop(&mut self) {
        if std::fs::symlink_metadata(&self.path)
            .is_ok_and(|metadata| (metadata.dev(), metadata.ino()) == self.identity)
        {
            if let Err(error) = std::fs::remove_file(&self.path) {
                tracing::warn!(%error,"IPC socket cleanup failed");
            }
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn requests_are_strict_and_bounded() {
        assert!(parse(br#"{"command":"status"}"#).is_ok());
        assert!(parse(br#"{"command":"workspace","number":9}"#).is_ok());
        for bytes in [
            br#"{"command":"workspace","number":0}"#.as_slice(),
            br#"{"command":"status","exec":"sh"}"#,
            br#"{"command":"execute","argv":["sh"]}"#,
            b"null",
            b"{}",
        ] {
            assert!(parse(bytes).is_err());
        }
        assert!(parse(&vec![b' '; LIMIT + 1]).is_err());
    }
}
