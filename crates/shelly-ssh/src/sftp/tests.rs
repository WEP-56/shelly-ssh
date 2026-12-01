use super::*;
use russh::{
    Channel, ChannelId,
    server::{self, Auth, Server as _},
};
use russh_sftp::{
    protocol::{Attrs, Data, File, Handle as FileHandle, Name, Status, Version},
    server::Handler,
};
use shelly_domain::{AuthMethod, HostProfile};
use shelly_vault::VaultStore;
use std::{
    collections::{BTreeMap, HashMap, HashSet},
    sync::{
        Mutex as SyncMutex,
        atomic::{AtomicUsize, Ordering},
    },
};
use tokio::io::{AsyncReadExt, AsyncWriteExt};

mod faults;
mod latency;
mod metadata;

#[derive(Clone)]
struct Node {
    bytes: Vec<u8>,
    attrs: FileAttributes,
}
impl Node {
    fn file(bytes: &[u8]) -> Self {
        Self {
            bytes: bytes.into(),
            attrs: FileAttributes {
                size: Some(bytes.len() as u64),
                permissions: Some(0o100754),
                uid: Some(1000),
                gid: Some(1001),
                mtime: Some(17),
                atime: Some(17),
                ..Default::default()
            },
        }
    }
    fn dir() -> Self {
        Self {
            bytes: Vec::new(),
            attrs: FileAttributes {
                permissions: Some(0o40755),
                ..Default::default()
            },
        }
    }
}
#[derive(Clone)]
struct Shared {
    nodes: Arc<SyncMutex<BTreeMap<String, Node>>>,
    opens: Arc<AtomicUsize>,
    reject: bool,
    atomic: bool,
    reject_publish: bool,
    sudo_password: bool,
    network: Option<Arc<latency::Network>>,
    faults: Option<Arc<faults::Faults>>,
    read_limit: u32,
    fail_write_at: Option<u64>,
    empty_read: bool,
    oversized_read: bool,
    metadata: Option<Arc<metadata::Server>>,
}
impl Default for Shared {
    fn default() -> Self {
        Self {
            nodes: Arc::new(SyncMutex::new(BTreeMap::from([
                ("/home".into(), Node::dir()),
                ("/home/sub".into(), Node::dir()),
                ("/home/a '中.sh".into(), Node::file(b"echo hello\n")),
            ]))),
            opens: Default::default(),
            reject: false,
            atomic: true,
            reject_publish: false,
            sudo_password: false,
            network: None,
            faults: None,
            read_limit: CHUNK,
            fail_write_at: None,
            empty_read: false,
            oversized_read: false,
            metadata: None,
        }
    }
}
struct Fs {
    shared: Shared,
    handles: HashMap<String, String>,
    directories: HashSet<String>,
    seq: usize,
}
impl Fs {
    fn new(shared: Shared) -> Self {
        Self {
            shared,
            handles: Default::default(),
            directories: Default::default(),
            seq: 0,
        }
    }
    fn handle(&mut self, id: u32, path: String) -> FileHandle {
        self.seq += 1;
        let handle = self.seq.to_string();
        self.handles.insert(handle.clone(), path);
        FileHandle { id, handle }
    }
    fn path(&self, handle: &str) -> Result<String, StatusCode> {
        self.handles.get(handle).cloned().ok_or(StatusCode::Failure)
    }
    fn attrs(&self, path: &str) -> Result<FileAttributes, StatusCode> {
        self.shared
            .nodes
            .lock()
            .unwrap()
            .get(path)
            .map(|n| n.attrs.clone())
            .ok_or(StatusCode::NoSuchFile)
    }
}
fn ok(id: u32) -> Status {
    Status {
        id,
        status_code: StatusCode::Ok,
        error_message: String::new(),
        language_tag: "en".into(),
    }
}
impl Handler for Fs {
    type Error = StatusCode;
    fn unimplemented(&self) -> StatusCode {
        StatusCode::OpUnsupported
    }
    async fn init(&mut self, _: u32, _: HashMap<String, String>) -> Result<Version, StatusCode> {
        let mut v = Version::new();
        if self.shared.atomic {
            v.extensions
                .insert("posix-rename@openssh.com".into(), "1".into());
        }
        Ok(v)
    }
    async fn realpath(&mut self, id: u32, path: String) -> Result<Name, StatusCode> {
        let path = match path.as_str() {
            "." => "/home".into(),
            "/home/back" => "/home".into(),
            "/home/link" => "/home/a '中.sh".into(),
            _ => path,
        };
        Ok(Name {
            id,
            files: vec![File::dummy(path)],
        })
    }
    async fn stat(&mut self, id: u32, path: String) -> Result<Attrs, StatusCode> {
        Ok(Attrs {
            id,
            attrs: self.attrs(&path)?,
        })
    }
    async fn lstat(&mut self, id: u32, path: String) -> Result<Attrs, StatusCode> {
        self.stat(id, path).await
    }
    async fn fstat(&mut self, id: u32, handle: String) -> Result<Attrs, StatusCode> {
        self.stat(id, self.path(&handle)?).await
    }
    async fn opendir(&mut self, id: u32, path: String) -> Result<FileHandle, StatusCode> {
        if !self.attrs(&path)?.is_dir() {
            return Err(StatusCode::Failure);
        }
        Ok(self.handle(id, path))
    }
    async fn readdir(&mut self, id: u32, handle: String) -> Result<Name, StatusCode> {
        if !self.directories.insert(handle.clone()) {
            return Err(StatusCode::Eof);
        }
        let path = self.path(&handle)?;
        let nodes = self.shared.nodes.lock().unwrap();
        let files = nodes
            .iter()
            .filter(|(p, _)| remote_parent(p) == path && **p != path)
            .map(|(p, n)| File::new(p.rsplit('/').next().unwrap(), n.attrs.clone()))
            .collect();
        Ok(Name { id, files })
    }
    async fn close(&mut self, id: u32, handle: String) -> Result<Status, StatusCode> {
        self.handles.remove(&handle);
        Ok(ok(id))
    }
    async fn open(
        &mut self,
        id: u32,
        path: String,
        flags: OpenFlags,
        attrs: FileAttributes,
    ) -> Result<FileHandle, StatusCode> {
        {
            let mut nodes = self.shared.nodes.lock().unwrap();
            if flags.contains(OpenFlags::CREATE) {
                if flags.contains(OpenFlags::EXCLUDE) && nodes.contains_key(&path) {
                    return Err(StatusCode::Failure);
                }
                nodes.entry(path.clone()).or_insert_with(|| {
                    let mut n = Node::file(&[]);
                    n.attrs.permissions = attrs.permissions.map(|p| p | 0o100000);
                    n
                });
            }
            if !nodes.contains_key(&path) {
                return Err(StatusCode::NoSuchFile);
            }
        }
        Ok(self.handle(id, path))
    }
    async fn read(
        &mut self,
        id: u32,
        handle: String,
        offset: u64,
        len: u32,
    ) -> Result<Data, StatusCode> {
        if self.shared.empty_read {
            return Ok(Data {
                id,
                data: Vec::new(),
            });
        }
        if self.shared.oversized_read {
            return Ok(Data {
                id,
                data: vec![0; len as usize + 1],
            });
        }
        let len = len.min(self.shared.read_limit);
        let path = self.path(&handle)?;
        let nodes = self.shared.nodes.lock().unwrap();
        let n = nodes.get(&path).ok_or(StatusCode::NoSuchFile)?;
        if offset >= n.bytes.len() as u64 {
            return Err(StatusCode::Eof);
        }
        Ok(Data {
            id,
            data: n.bytes[offset as usize..n.bytes.len().min(offset as usize + len as usize)]
                .into(),
        })
    }
    async fn write(
        &mut self,
        id: u32,
        handle: String,
        offset: u64,
        data: Vec<u8>,
    ) -> Result<Status, StatusCode> {
        if self.shared.fail_write_at.is_some_and(|at| offset >= at) {
            return Err(StatusCode::PermissionDenied);
        }
        let path = self.path(&handle)?;
        let mut nodes = self.shared.nodes.lock().unwrap();
        let n = nodes.get_mut(&path).ok_or(StatusCode::NoSuchFile)?;
        n.bytes
            .resize(n.bytes.len().max(offset as usize + data.len()), 0);
        n.bytes[offset as usize..offset as usize + data.len()].copy_from_slice(&data);
        n.attrs.size = Some(n.bytes.len() as u64);
        Ok(ok(id))
    }
    async fn fsetstat(
        &mut self,
        id: u32,
        handle: String,
        attrs: FileAttributes,
    ) -> Result<Status, StatusCode> {
        let path = self.path(&handle)?;
        let mut nodes = self.shared.nodes.lock().unwrap();
        let n = nodes.get_mut(&path).ok_or(StatusCode::NoSuchFile)?;
        if let Some(p) = attrs.permissions {
            n.attrs.permissions = Some(p | 0o100000);
        }
        if attrs.uid.is_some() {
            n.attrs.uid = attrs.uid;
        }
        if attrs.gid.is_some() {
            n.attrs.gid = attrs.gid;
        }
        Ok(ok(id))
    }
    async fn mkdir(
        &mut self,
        id: u32,
        path: String,
        _: FileAttributes,
    ) -> Result<Status, StatusCode> {
        let mut nodes = self.shared.nodes.lock().unwrap();
        if nodes.contains_key(&path) {
            return Err(StatusCode::Failure);
        }
        nodes.insert(path, Node::dir());
        Ok(ok(id))
    }
    async fn remove(&mut self, id: u32, path: String) -> Result<Status, StatusCode> {
        self.shared
            .nodes
            .lock()
            .unwrap()
            .remove(&path)
            .ok_or(StatusCode::NoSuchFile)?;
        Ok(ok(id))
    }
    async fn rmdir(&mut self, id: u32, path: String) -> Result<Status, StatusCode> {
        if self
            .shared
            .nodes
            .lock()
            .unwrap()
            .keys()
            .any(|p| remote_parent(p) == path)
        {
            return Err(StatusCode::Failure);
        }
        self.remove(id, path).await
    }
    async fn rename(&mut self, id: u32, old: String, new: String) -> Result<Status, StatusCode> {
        if self.shared.reject_publish {
            return Err(StatusCode::PermissionDenied);
        }
        let mut nodes = self.shared.nodes.lock().unwrap();
        if nodes.contains_key(&new) {
            return Err(StatusCode::Failure);
        }
        let n = nodes.remove(&old).ok_or(StatusCode::NoSuchFile)?;
        nodes.insert(new, n);
        Ok(ok(id))
    }
    async fn extended(
        &mut self,
        id: u32,
        request: String,
        data: Vec<u8>,
    ) -> Result<Packet, StatusCode> {
        if self.shared.reject_publish {
            return Err(StatusCode::PermissionDenied);
        }
        if request != "posix-rename@openssh.com" {
            return Err(StatusCode::OpUnsupported);
        }
        let mut data = data.as_slice();
        let mut paths = Vec::new();
        for _ in 0..2 {
            let n = u32::from_be_bytes(data[..4].try_into().unwrap()) as usize;
            paths.push(String::from_utf8(data[4..4 + n].to_vec()).unwrap());
            data = &data[4 + n..];
        }
        let mut nodes = self.shared.nodes.lock().unwrap();
        let n = nodes.remove(&paths[0]).ok_or(StatusCode::NoSuchFile)?;
        nodes.insert(paths[1].clone(), n);
        Ok(Packet::Status(ok(id)))
    }
}

struct Sshd {
    shared: Shared,
    channels: HashMap<ChannelId, Channel<server::Msg>>,
    shells: HashSet<ChannelId>,
}
impl server::Server for Sshd {
    type Handler = Self;
    fn new_client(&mut self, _: Option<std::net::SocketAddr>) -> Self {
        Self {
            shared: self.shared.clone(),
            channels: Default::default(),
            shells: Default::default(),
        }
    }
}
impl server::Handler for Sshd {
    type Error = anyhow::Error;
    async fn auth_password(&mut self, _: &str, _: &str) -> Result<Auth> {
        Ok(Auth::Accept)
    }
    async fn channel_open_session(
        &mut self,
        channel: Channel<server::Msg>,
        reply: server::ChannelOpenHandle,
        _: &mut server::Session,
    ) -> Result<()> {
        self.channels.insert(channel.id(), channel);
        reply.accept().await;
        Ok(())
    }
    async fn subsystem_request(
        &mut self,
        id: ChannelId,
        name: &str,
        session: &mut server::Session,
    ) -> Result<()> {
        assert_eq!(name, "sftp");
        if self.shared.reject {
            session.channel_failure(id)?;
            return Ok(());
        }
        self.shared.opens.fetch_add(1, Ordering::SeqCst);
        session.channel_success(id)?;
        let channel = self.channels.remove(&id).unwrap();
        if self.shared.faults.is_some() {
            faults::serve(channel, session.handle(), self.shared.clone()).await;
        } else {
            latency::serve(channel.into_stream(), self.shared.clone()).await;
        }
        Ok(())
    }
    async fn exec_request(
        &mut self,
        id: ChannelId,
        command: &[u8],
        session: &mut server::Session,
    ) -> Result<()> {
        let command = std::str::from_utf8(command).unwrap();
        if command.contains("SHELLY-METADATA-V1") {
            let behavior = self
                .shared
                .metadata
                .clone()
                .expect("unexpected metadata command");
            let channel = self.channels.remove(&id).unwrap();
            return metadata::serve(behavior, command, channel, session).await;
        }
        assert!(command.contains("sudo -S"));
        let start = command.find("SHELLY-SUDO-").unwrap();
        let end = start + command[start..].find(':').unwrap() + 1;
        let prompt = command[start..end].to_owned();
        let ready = prompt
            .replace("SHELLY-SUDO-", "SHELLY-READY-")
            .trim_end_matches(':')
            .to_owned();
        session.channel_success(id)?;
        if self.shared.sudo_password {
            let mid = prompt.len() / 2;
            session.extended_data(id, 1, prompt[..mid].as_bytes().to_vec())?;
            session.extended_data(id, 1, prompt[mid..].as_bytes().to_vec())?;
        }
        let mut stream = self.channels.remove(&id).unwrap().into_stream();
        let shared = self.shared.clone();
        tokio::spawn(async move {
            if shared.sudo_password {
                let mut password = Vec::new();
                loop {
                    let c = stream.read_u8().await.unwrap();
                    if c == b'\n' {
                        break;
                    }
                    password.push(c);
                }
                assert_eq!(password, b"sudo-test");
            }
            stream.write_all(ready.as_bytes()).await.unwrap();
            russh_sftp::server::run(stream, Fs::new(shared)).await;
        });
        Ok(())
    }
    async fn pty_request(
        &mut self,
        id: ChannelId,
        _: &str,
        _: u32,
        _: u32,
        _: u32,
        _: u32,
        _: &[(russh::Pty, u32)],
        session: &mut server::Session,
    ) -> Result<()> {
        self.shells.insert(id);
        session.channel_success(id)?;
        Ok(())
    }
    async fn shell_request(&mut self, id: ChannelId, session: &mut server::Session) -> Result<()> {
        session.channel_success(id)?;
        Ok(())
    }
    async fn data(
        &mut self,
        id: ChannelId,
        data: &[u8],
        session: &mut server::Session,
    ) -> Result<()> {
        if self.shells.contains(&id) {
            session.data(id, data.to_vec())?;
        }
        Ok(())
    }
    async fn channel_eof(&mut self, id: ChannelId, session: &mut server::Session) -> Result<()> {
        session.close(id)?;
        Ok(())
    }
}
struct Fixture {
    task: tokio::task::JoinHandle<()>,
    session: SshSession,
    sftp: Sftp,
    shared: Shared,
}
impl Drop for Fixture {
    fn drop(&mut self) {
        self.task.abort();
    }
}
async fn fixture(shared: Shared, elevated: bool) -> Fixture {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let host = HostProfile {
        hostname: "127.0.0.1".into(),
        port: listener.local_addr().unwrap().port(),
        username: "test".into(),
        auth_method: AuthMethod::Password,
        ..Default::default()
    };
    let mut server = Sshd {
        shared: shared.clone(),
        channels: Default::default(),
        shells: Default::default(),
    };
    let config = Arc::new(server::Config {
        keys: vec![
            russh::keys::PrivateKey::random(&mut rand::rng(), russh::keys::Algorithm::Ed25519)
                .unwrap(),
        ],
        ..Default::default()
    });
    let task = tokio::spawn(async move {
        let _ = server.run_on_socket(config, &listener).await;
    });
    let interaction = Interaction::new(|p| match p {
        crate::interaction::UserPrompt::TrustHost { reply, .. } => {
            let _ = reply.send(true);
        }
        crate::interaction::UserPrompt::Secret { reply, .. } => {
            let _ = reply.send(Some(zeroize::Zeroizing::new("sudo-test".into())));
        }
        _ => panic!("unexpected prompt"),
    });
    let session = SshSession::connect(&host, &[], VaultStore::new_ephemeral(), interaction.clone())
        .await
        .unwrap();
    let sftp = Sftp::new(&session, elevated, "test".into(), interaction);
    Fixture {
        task,
        session,
        sftp,
        shared,
    }
}

#[tokio::test]
async fn multiplexed_lazy_channel_atomic_save_and_conflict() {
    let fixture = fixture(Shared::default(), false).await;
    let sftp = &fixture.sftp;
    let (a, b) = tokio::join!(sftp.list("."), sftp.list("/home/sub"));
    assert_eq!(a.unwrap().files.len(), 2);
    assert!(b.unwrap().files.is_empty());
    assert_eq!(fixture.shared.opens.load(Ordering::SeqCst), 1);
    let linked = sftp.list("/home/back").await.unwrap();
    assert!(linked.files.iter().all(|n| n.id.starts_with("/home/back/")));
    let mut shell = fixture.session.open_shell(80, 24).await.unwrap();
    let original = sftp.read_document("/home/a '中.sh").await.unwrap();
    let saved = sftp
        .save_document(&original, b"echo updated")
        .await
        .unwrap();
    assert_eq!(saved.bytes, b"echo updated");
    assert_eq!(saved.version.permissions, original.version.permissions);
    assert_eq!(saved.version.uid, Some(1000));
    assert_eq!(saved.version.gid, Some(1001));
    assert!(
        sftp.save_document(&original, b"stale edit")
            .await
            .unwrap_err()
            .is::<SaveConflict>()
    );
    {
        let mut nodes = fixture.shared.nodes.lock().unwrap();
        let n = nodes.get_mut("/home/a '中.sh").unwrap();
        n.bytes = b"ECHO UPDATED".into();
    }
    assert!(
        sftp.save_document(&saved, b"new edit")
            .await
            .unwrap_err()
            .is::<SaveConflict>()
    );
    shell.channel.data(b"still alive".as_slice()).await.unwrap();
    tokio::time::timeout(Duration::from_secs(3), async {
        loop {
            if let Some(ChannelMsg::Data { data }) = shell.channel.wait().await {
                assert_eq!(&data[..], b"still alive");
                break;
            }
        }
    })
    .await
    .unwrap();
    let wire = sftp.wire().await.unwrap();
    wire.raw.close_session().unwrap();
    sftp.list(".").await.unwrap();
    assert_eq!(fixture.shared.opens.load(Ordering::SeqCst), 2);
}

#[tokio::test]
async fn transfers_stream_preserve_bytes_and_refuse_clobber() {
    let fixture = fixture(Shared::default(), false).await;
    let sftp = &fixture.sftp;
    let dir = tempfile::tempdir().unwrap();
    let source = dir.path().join("source.bin");
    let target = dir.path().join("target.bin");
    let bytes: Vec<u8> = (0..200_000).map(|i| (i % 251) as u8).collect();
    std::fs::write(&source, &bytes).unwrap();
    sftp.upload(&source, "/home/payload.bin", |done, total| {
        assert!(done <= total)
    })
    .await
    .unwrap();
    sftp.download("/home/payload.bin", &target, |_, _| {})
        .await
        .unwrap();
    assert_eq!(std::fs::read(&target).unwrap(), bytes);
    assert!(
        sftp.upload(&source, "/home/payload.bin", |_, _| {})
            .await
            .is_err()
    );
    assert!(
        sftp.download("/home/payload.bin", &target, |_, _| {})
            .await
            .is_err()
    );
    sftp.create_file("/home/empty").await.unwrap();
    assert!(sftp.create_file("/home/empty").await.is_err());
    sftp.rename("/home/empty", "/home/renamed").await.unwrap();
    sftp.remove("/home/renamed").await.unwrap();
    sftp.mkdir("/home/new").await.unwrap();
    sftp.remove("/home/new").await.unwrap();
    assert!(
        !fixture
            .shared
            .nodes
            .lock()
            .unwrap()
            .keys()
            .any(|p| p.contains(".shelly-"))
    );
}

#[tokio::test]
async fn unsupported_atomic_save_and_oversize_leave_remote_untouched() {
    let fixture = fixture(
        Shared {
            atomic: false,
            ..Default::default()
        },
        false,
    )
    .await;
    let original = fixture.sftp.read_document("/home/a '中.sh").await.unwrap();
    assert!(fixture.sftp.save_document(&original, b"bad").await.is_err());
    assert_eq!(
        fixture
            .sftp
            .read_document("/home/a '中.sh")
            .await
            .unwrap()
            .bytes,
        original.bytes
    );
    fixture
        .shared
        .nodes
        .lock()
        .unwrap()
        .get_mut("/home/a '中.sh")
        .unwrap()
        .attrs
        .size = Some(EDIT_LIMIT + 1);
    assert!(
        fixture
            .sftp
            .read_document("/home/a '中.sh")
            .await
            .unwrap_err()
            .to_string()
            .contains("10 MiB")
    );
}

#[tokio::test]
async fn rejected_subsystem_is_reported_and_sudo_handles_password_or_nopasswd() {
    let f = fixture(
        Shared {
            reject: true,
            ..Default::default()
        },
        false,
    )
    .await;
    assert!(
        f.sftp
            .list(".")
            .await
            .unwrap_err()
            .to_string()
            .contains("拒绝")
    );
    for password in [false, true] {
        let f = fixture(
            Shared {
                sudo_password: password,
                ..Default::default()
            },
            true,
        )
        .await;
        assert_eq!(f.sftp.list(".").await.unwrap().files.len(), 2);
    }
}

#[tokio::test]
async fn cancel_transfer_removes_temporary_file_and_keeps_original_and_channel() {
    let fixture = fixture(Shared::default(), false).await;
    let dir = tempfile::tempdir().unwrap();
    let source = dir.path().join("large.bin");
    std::fs::write(&source, vec![42u8; 4 * 1024 * 1024]).unwrap();
    let cancel = tokio_util::sync::CancellationToken::new();
    let signal = cancel.clone();
    let work = fixture
        .sftp
        .upload(&source, "/home/cancelled.bin", move |done, _| {
            if done > 0 {
                signal.cancel();
            }
        });
    tokio::select! {biased;_=cancel.cancelled()=>{}, result=work=>panic!("completed before cancellation: {result:?}")}
    tokio::time::timeout(Duration::from_secs(3), async {
        loop {
            if !fixture
                .shared
                .nodes
                .lock()
                .unwrap()
                .keys()
                .any(|p| p.contains(".shelly-"))
            {
                break;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .unwrap();
    assert!(
        !fixture
            .shared
            .nodes
            .lock()
            .unwrap()
            .contains_key("/home/cancelled.bin")
    );
    assert_eq!(
        fixture
            .sftp
            .read_document("/home/a '中.sh")
            .await
            .unwrap()
            .bytes,
        b"echo hello\n"
    );
    fixture.sftp.list(".").await.unwrap();
}

#[tokio::test]
#[ignore = "manual 256 MiB loopback streaming and concurrent terminal QA"]
async fn large_transfer_keeps_terminal_responsive() {
    let fixture = fixture(Shared::default(), false).await;
    let dir = tempfile::tempdir().unwrap();
    let source = dir.path().join("source.bin");
    let target = dir.path().join("target.bin");
    let size = 256 * 1024 * 1024u64;
    let file = std::fs::File::create(&source).unwrap();
    file.set_len(size).unwrap();
    drop(file);
    let mut shell = fixture.session.open_shell(80, 24).await.unwrap();
    let started = std::time::Instant::now();
    let transfer = async {
        fixture
            .sftp
            .upload(&source, "/home/large.bin", |_, _| {})
            .await
            .unwrap();
        fixture
            .sftp
            .download("/home/large.bin", &target, |_, _| {})
            .await
            .unwrap();
    };
    let terminal = async {
        for _ in 0..20 {
            let sent = std::time::Instant::now();
            shell.channel.data(b"ping".as_slice()).await.unwrap();
            tokio::time::timeout(Duration::from_secs(2), async {
                loop {
                    if let Some(ChannelMsg::Data { data }) = shell.channel.wait().await {
                        assert_eq!(&data[..], b"ping");
                        break;
                    }
                }
            })
            .await
            .unwrap();
            assert!(sent.elapsed() < Duration::from_secs(2));
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    };
    tokio::join!(transfer, terminal);
    assert_eq!(std::fs::metadata(target).unwrap().len(), size);
    eprintln!(
        "256 MiB upload + download with 20 terminal echoes: {:?}",
        started.elapsed()
    );
}
