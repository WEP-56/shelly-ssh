# SHELLY-METADATA-V1
# Executed once with python3 -I -c over an SSH exec channel. No installed helper,
# server process or xattr values on the wire. This helper never publishes a file.
import errno
import hashlib
import json
import os
import stat
import sys
import uuid

LIMIT = 10 * 1024 * 1024
ATTR_LIMIT = 1024 * 1024


class Refused(Exception):
    pass


def require(condition, reason):
    if not condition:
        raise Refused(reason)


def digest(value):
    raw = json.dumps(value, separators=(",", ":"), sort_keys=True).encode("ascii")
    return hashlib.sha256(raw).hexdigest()


def identity(s):
    # Reading changes atime, so it cannot participate in the conflict stamp.
    return (s.st_dev, s.st_ino, s.st_nlink, s.st_mode, s.st_uid, s.st_gid,
            s.st_size, s.st_mtime_ns, s.st_ctime_ns)


def attributes(fd):
    names = sorted(os.fsencode(name) for name in os.listxattr(fd))
    require(len(names) <= 1024, "metadata_limit")
    values = {}
    size = 0
    for name in names:
        value = os.getxattr(fd, name)
        size += len(name) + len(value)
        require(size <= ATTR_LIMIT, "metadata_limit")
        values[name] = value
    return values


def snapshot(fd, path, expected_hash):
    before = os.fstat(fd)
    require(stat.S_ISREG(before.st_mode), "not_regular")
    require(before.st_size <= LIMIT, "size_limit")
    attrs = attributes(fd)
    h = hashlib.sha256()
    size = 0
    os.lseek(fd, 0, os.SEEK_SET)
    while True:
        block = os.read(fd, 65536)
        if not block:
            break
        size += len(block)
        require(size <= LIMIT, "size_limit")
        h.update(block)
    require(h.hexdigest() == expected_hash, "conflict")
    after = os.fstat(fd)
    require(identity(before) == identity(after), "conflict")
    require(identity(after) == identity(os.stat(path, follow_symlinks=False)), "conflict")
    require(attrs == attributes(fd), "conflict")
    mode_owner = [stat.S_IMODE(after.st_mode), after.st_uid, after.st_gid]
    attr_hash = digest([mode_owner, [(k.hex(), v.hex()) for k, v in attrs.items()]])
    return ({"fingerprint": digest([identity(after), expected_hash, attr_hash]),
             "attributes": attr_hash, "hard_links": after.st_nlink}, attrs)


def open_regular(path):
    require(path.startswith(b"/") and b"\x00" not in path, "invalid_path")
    fd = os.open(path, os.O_RDONLY | os.O_NOFOLLOW | os.O_NONBLOCK | os.O_CLOEXEC)
    try:
        require(stat.S_ISREG(os.fstat(fd).st_mode), "not_regular")
    except BaseException:
        os.close(fd)
        raise
    return fd


def run(request):
    require(sys.platform.startswith("linux") and hasattr(os, "listxattr"), "unsupported")
    path = bytes.fromhex(request["path"])
    source = open_regular(path)
    try:
        stamp, attrs = snapshot(source, path, request["hash"])
        if request["op"] == "snapshot":
            return stamp
        require(request["op"] == "prepare", "invalid_request")
        require(stamp == request["expected"], "conflict")
        require(stamp["hard_links"] == 1, "hard_links")
        # IMA/EVM signatures bind the old contents or inode metadata. Blindly
        # copying them would invalidate the new file, so leave the original alone.
        require(not any(k in attrs for k in (b"security.ima", b"security.evm")), "content_signature")
        temp = bytes.fromhex(request["temp"])
        name = os.path.basename(temp)
        require(os.path.dirname(temp) == os.path.dirname(path), "invalid_temp")
        require(name.startswith(b".shelly-") and name.endswith(b".tmp"), "invalid_temp")
        token = name[8:-4].decode("ascii")
        require(str(uuid.UUID(token)) == token, "invalid_temp")
        target = open_regular(temp)
        try:
            current, inherited = snapshot(target, temp, request["new_hash"])
            require(current["hard_links"] == 1, "invalid_temp")
            require((os.fstat(source).st_dev, os.fstat(source).st_ino) !=
                    (os.fstat(target).st_dev, os.fstat(target).st_ino), "invalid_temp")
            # SFTP restored ownership but kept mode 0600. Replace inherited ACLs
            # before enabling the source mode, so no inherited named-user entry
            # gets a temporary grant. Capabilities come last, after chmod/write.
            for name in inherited.keys() - attrs.keys():
                os.removexattr(target, name)
            acl = b"system.posix_acl_access"
            if acl in attrs:
                os.setxattr(target, acl, attrs[acl])
            os.fchmod(target, stat.S_IMODE(os.fstat(source).st_mode))
            for name, value in attrs.items():
                if name != acl:
                    os.setxattr(target, name, value)
            copied, _ = snapshot(target, temp, request["new_hash"])
            require(copied["attributes"] == stamp["attributes"], "verification")
            require(snapshot(source, path, request["hash"])[0] == stamp, "conflict")
            os.fsync(target)
            return stamp
        finally:
            os.close(target)
    finally:
        os.close(source)


try:
    result = run(json.loads(sys.argv[1]))
    print(json.dumps({"ok": True, "stamp": result}, separators=(",", ":")))
except Refused as error:
    print(json.dumps({"ok": False, "reason": str(error)}))
except OSError as error:
    # Do not print private xattr values, filenames or a command traceback.
    reason = "unsupported" if error.errno in (errno.ENOTSUP, errno.ENOSYS) else "filesystem"
    print(json.dumps({"ok": False, "reason": reason, "errno": error.errno}))
except (ValueError, KeyError, TypeError, AttributeError):
    print(json.dumps({"ok": False, "reason": "invalid_request"}))
