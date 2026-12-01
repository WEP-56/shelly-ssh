use super::*;
use shelly_domain::shell_quote;

async fn python(session: &SshSession, source: &str, args: &[&str]) -> Result<String> {
    let args = args
        .iter()
        .map(|arg| shell_quote(arg))
        .collect::<Vec<_>>()
        .join(" ");
    command(
        session,
        &format!("python3 -I -c {} {args}", shell_quote(source)),
    )
    .await
}

#[tokio::test]
#[ignore = "requires explicit Linux test host, Python 3, ACL/xattr support and pinned host key"]
async fn live_linux_metadata_save_preserves_acl_xattrs_and_refuses_changed_or_linked_files()
-> Result<()> {
    let (host, secret, fingerprints) = live_settings()?;
    let interaction = Interaction::new(move |prompt| match prompt {
        UserPrompt::TrustHost { key, reply, .. } => {
            let _ = reply.send(fingerprints.contains(&key.fingerprint));
        }
        UserPrompt::Secret { reply, .. } => {
            let _ = reply.send(Some(secret.clone()));
        }
        UserPrompt::Keyboard { reply, .. } => {
            let _ = reply.send(None);
        }
    });
    let session =
        SshSession::connect(&host, &[], VaultStore::new_ephemeral(), interaction.clone()).await?;
    let basic = Sftp::new(&session, false, host.alias.clone(), interaction.clone());
    let strict = Sftp::new(&session, false, host.alias.clone(), interaction.clone())
        .with_metadata_preservation(true);
    let root = format!("/tmp/shelly-metadata-qa-{}", uuid::Uuid::new_v4());
    basic.mkdir(&root).await?;
    eprintln!("Metadata test directory created: {root}");
    let path = format!("{root}/-deploy '中文\nfile.sh");
    let plain = format!("{root}/plain.sh");
    let link = format!("{root}/linked.sh");
    let checks: Result<()> = async {
        for file in [&path, &plain] {
            basic.create_file(file).await?;
            let doc = basic.read_document(file).await?;
            basic.save_document(&doc, b"#!/bin/sh\necho old\n").await?;
        }
        let configured = python(
            &session,
            r#"
import os, stat, struct, sys
path, plain, root = sys.argv[1:]
acl = struct.pack('<I',2) + b''.join(struct.pack('<HHI',*entry) for entry in
    [(1,7,0xffffffff),(2,6,65534),(4,5,0xffffffff),(16,5,0xffffffff),(32,4,0xffffffff)])
os.chmod(path, 0o754)
os.chmod(plain, 0o640)
os.setxattr(path, 'user.shelly-qa', b'value\x00binary\xff')
os.setxattr(path, 'system.posix_acl_access', acl)
os.setxattr(root, 'system.posix_acl_default', acl)
assert os.getxattr(path, 'system.posix_acl_access') == acl
print('ACL and binary xattr configured; default ACL on temporary directory')
"#,
            &[&path, &plain, &root],
        )
        .await?;
        eprintln!("{}", configured.trim());
        let original = strict.read_document(&path).await?;
        let saved = strict
            .save_document(&original, b"#!/bin/sh\necho updated\n")
            .await?;
        ensure!(
            saved.metadata.as_ref().unwrap().attributes
                == original.metadata.as_ref().unwrap().attributes,
            "metadata digest changed"
        );
        ensure!(
            saved.version.permissions == original.version.permissions
                && saved.version.uid == original.version.uid
                && saved.version.gid == original.version.gid,
            "mode/owner changed"
        );
        python(
            &session,
            r#"
import os, struct, sys
path = sys.argv[1]
acl = struct.pack('<I',2) + b''.join(struct.pack('<HHI',*entry) for entry in
    [(1,7,0xffffffff),(2,6,65534),(4,5,0xffffffff),(16,5,0xffffffff),(32,4,0xffffffff)])
assert os.getxattr(path,'user.shelly-qa') == b'value\x00binary\xff'
assert os.getxattr(path,'system.posix_acl_access') == acl
assert open(path,'rb').read() == b'#!/bin/sh\necho updated\n'
"#,
            &[&path],
        )
        .await?;
        eprintln!("Named POSIX ACL, binary xattr, mode, uid/gid and contents preserved");
        let no_acl = strict.read_document(&plain).await?;
        let plain_saved = strict.save_document(&no_acl, b"new plain\n").await?;
        ensure!(
            plain_saved.metadata.as_ref().unwrap().attributes
                == no_acl.metadata.as_ref().unwrap().attributes,
            "inherited ACL survived incorrectly"
        );
        eprintln!("Inherited temporary-file ACL removed for source without ACL");

        python(
            &session,
            "import os,sys; os.setxattr(sys.argv[1],'user.shelly-qa',b'changed elsewhere')",
            &[&path],
        )
        .await?;
        let error = strict
            .save_document(&saved, b"stale metadata")
            .await
            .unwrap_err();
        ensure!(
            error.is::<SaveConflict>(),
            "metadata change did not produce conflict: {error:#}"
        );
        ensure!(
            basic.read_document(&path).await?.bytes == saved.bytes,
            "conflict changed original contents"
        );
        python(
            &session,
            "import os,sys; os.link(sys.argv[1],sys.argv[2])",
            &[&path, &link],
        )
        .await?;
        let linked = strict.read_document(&path).await?;
        ensure!(
            linked.metadata.as_ref().unwrap().hard_links == 2,
            "link count not detected"
        );
        ensure!(
            strict.save_document(&linked, b"break links").await.is_err(),
            "hard-linked file replaced"
        );
        python(
            &session,
            "import os,sys; assert os.stat(sys.argv[1]).st_ino == os.stat(sys.argv[2]).st_ino",
            &[&path, &link],
        )
        .await?;
        basic.remove(&link).await?;
        eprintln!("Metadata-only conflict and hard-link protection passed");

        let elevated = Sftp::new(&session, true, host.alias.clone(), interaction.clone())
            .with_metadata_preservation(true);
        let doc = elevated.read_document(&path).await?;
        let saved = elevated.save_document(&doc, b"sudo metadata\n").await?;
        ensure!(
            saved.metadata.as_ref().unwrap().attributes
                == doc.metadata.as_ref().unwrap().attributes,
            "sudo changed metadata"
        );
        eprintln!("sudo SFTP plus metadata helper passed");
        let temp = format!("{root}/.shelly-{}.tmp", uuid::Uuid::new_v4());
        basic.create_file(&temp).await?;
        let empty = basic.read_document(&temp).await?;
        basic.save_document(&empty, b"new candidate").await?;
        let hex = |bytes: &[u8]| bytes.iter().map(|b| format!("{b:02x}")).collect::<String>();
        use sha2::{Digest, Sha256};
        let request = serde_json::json!({
            "op":"prepare", "path":hex(path.as_bytes()), "hash":hex(&saved.version.hash),
            "expected":saved.metadata, "temp":hex(temp.as_bytes()),
            "new_hash":hex(&Sha256::digest(b"new candidate")),
        })
        .to_string();
        python(
            &session,
            r#"
import contextlib, errno, io, json, os, sys
from unittest.mock import patch
script, request = sys.argv[1:]
path = bytes.fromhex(json.loads(request)['path'])
before = (open(path,'rb').read(), {k:os.getxattr(path,k) for k in os.listxattr(path)})
sys.argv = ['-c', request]
captured = io.StringIO()
with patch('os.setxattr', side_effect=PermissionError(errno.EACCES, 'test denial')):
    with contextlib.redirect_stdout(captured):
        exec(compile(script, '<metadata-helper>', 'exec'), {'__name__':'__main__'})
reply = json.loads(captured.getvalue())
assert not reply['ok'] and reply['reason'] == 'filesystem' and reply['errno'] == errno.EACCES
after = (open(path,'rb').read(), {k:os.getxattr(path,k) for k in os.listxattr(path)})
assert before == after
"#,
            &[include_str!("../sftp/metadata.py"), &request],
        )
        .await?;
        basic.remove(&temp).await?;
        eprintln!("Injected xattr copy denial leaves original content and attributes unchanged");
        Ok(())
    }
    .await;
    // Only this UUID directory and its direct, known files are touched. Await
    // any asynchronous SFTP temporary cleanup before asserting/removing it.
    for file in [&path, &plain, &link] {
        let _ = basic.remove(file).await;
    }
    let cleanup: Result<()> = async {
        let files = basic.list(&root).await?.files;
        for file in &files {
            ensure!(
                file.name.starts_with(".shelly-") && file.name.ends_with(".tmp"),
                "unexpected test directory entry"
            );
            basic.remove(&file.id).await?;
        }
        basic.remove(&root).await
    }
    .await;
    session.disconnect().await;
    eprintln!(
        "Metadata test directory cleanup: {root}: {}",
        if cleanup.is_ok() { "removed" } else { "FAILED" }
    );
    checks?;
    cleanup?;
    Ok(())
}
