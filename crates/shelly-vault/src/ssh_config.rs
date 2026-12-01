//! OpenSSH Host/Include 导入。使用 ssh2-config 的首次匹配规则，不执行 ProxyCommand。

use anyhow::{Context, Result, bail, ensure};
use shelly_domain::{AuthMethod, HostProfile, HostSource, RouteConfig};
use ssh2_config::{HostParams, ParseRule, SshConfig};
use std::{
    collections::{HashMap, HashSet},
    fs::File,
    io::BufReader,
    path::{Path, PathBuf},
};

#[derive(Debug, Default)]
pub struct ImportReport {
    pub hosts: Vec<HostProfile>,
    pub warnings: Vec<String>,
}

/// home 显式传入，使 Include 和 ~ 展开可测试，也避免依赖进程当前目录。
pub fn import_file(path: &Path, home: &Path, default_user: &str) -> Result<ImportReport> {
    let path = path.canonicalize().context("找不到 SSH 配置文件")?;
    let config = SshConfig::default()
        .home_dir(home)
        .parse(
            &mut BufReader::new(File::open(&path)?),
            ParseRule::ALLOW_UNSUPPORTED_FIELDS,
        )
        .context("解析 SSH 配置失败")?;
    let mut aliases = Vec::new();
    for host in config.get_hosts() {
        for clause in &host.pattern {
            if !clause.negated
                && !clause.pattern.contains(['*', '?'])
                && !aliases.contains(&clause.pattern)
            {
                aliases.push(clause.pattern.clone());
            }
        }
    }
    let mut report = ImportReport::default();
    let mut done = HashSet::new();
    for alias in aliases {
        let mut resolved = HashMap::new();
        match resolve(
            &config,
            &path,
            home,
            default_user,
            &alias,
            &mut Vec::new(),
            &mut resolved,
        ) {
            Ok(host) => {
                if done.insert(host.id.clone()) {
                    report.hosts.push(host);
                }
                let mut jumps: Vec<_> = resolved.into_values().collect();
                jumps.sort_by(|a, b| a.id.cmp(&b.id));
                for jump in jumps {
                    if done.insert(jump.id.clone()) {
                        report.hosts.push(jump);
                    }
                }
            }
            Err(error) => report.warnings.push(format!("{alias}: {error:#}")),
        }
    }
    Ok(report)
}

fn extra<'a>(params: &'a HostParams, name: &str) -> Option<&'a str> {
    params
        .unsupported_fields
        .iter()
        .find(|(key, _)| key.eq_ignore_ascii_case(name))
        .and_then(|(_, args)| args.first().map(String::as_str))
}

fn resolve(
    config: &SshConfig,
    path: &Path,
    home: &Path,
    default_user: &str,
    spec: &str,
    visiting: &mut Vec<String>,
    resolved: &mut HashMap<String, HostProfile>,
) -> Result<HostProfile> {
    if let Some(host) = resolved.get(spec) {
        return Ok(host.clone());
    }
    ensure!(visiting.len() < 16, "跳板链超过 16 层");
    ensure!(
        !visiting.iter().any(|item| item == spec),
        "跳板链循环引用: {spec}"
    );
    visiting.push(spec.to_string());
    let (explicit_user, alias, explicit_port) = parse_target(spec)?;
    let params = config.query(&alias);
    for name in [
        "ProxyCommand",
        "HostKeyAlias",
        "CanonicalizeHostname",
        "RemoteCommand",
    ] {
        if let Some(value) = extra(&params, name) {
            ensure!(
                matches!(value, "none" | "no"),
                "暂不支持 {name}，请手动配置此主机"
            );
        }
    }
    ensure!(
        params.certificate_file.is_none(),
        "暂不支持 CertificateFile，请手动配置此主机"
    );
    let mut host = HostProfile {
        id: stable_id(path, spec),
        alias: spec.into(),
        group: "SSH Config".into(),
        hostname: params.host_name.clone().unwrap_or_else(|| alias.clone()),
        username: explicit_user
            .or_else(|| params.user.clone())
            .unwrap_or_else(|| default_user.to_string()),
        port: explicit_port.or(params.port).unwrap_or(22),
        source: HostSource::SshConfig {
            path: path.to_string_lossy().into_owned(),
            alias: spec.into(),
        },
        ..HostProfile::default()
    };
    ensure!(host.port > 0, "端口不能为 0");
    host.hostname = expand_tokens(
        &host.hostname,
        &alias,
        &alias,
        &host.username,
        host.port,
        home,
    )?;
    ensure!(
        !host.hostname.is_empty() && !host.hostname.chars().any(char::is_whitespace),
        "主机地址无效"
    );
    let mut keys = Vec::new();
    for key in params.identity_file.clone().unwrap_or_default() {
        let key = key.to_string_lossy();
        if key == "none" {
            continue;
        }
        keys.push(expand_path(&key, home, &host, &alias)?);
    }
    host.key_path = keys.first().cloned();
    host.options.additional_key_paths = keys.into_iter().skip(1).collect();
    host.options.identities_only = extra(&params, "IdentitiesOnly") == Some("yes");
    host.options.agent_socket = extra(&params, "IdentityAgent")
        .map(|agent| {
            if agent == "none" || agent == "SSH_AUTH_SOCK" {
                Ok(agent.into())
            } else {
                expand_path(agent, home, &host, &alias)
            }
        })
        .transpose()?;
    host.options.connect_timeout_secs = params
        .connect_timeout
        .map(|time| time.as_secs())
        .unwrap_or(30)
        .max(1);
    host.options.keepalive_interval_secs = params
        .server_alive_interval
        .map(|time| time.as_secs())
        .unwrap_or(30);
    host.options.keepalive_max = extra(&params, "ServerAliveCountMax")
        .map(str::parse)
        .transpose()?
        .unwrap_or(3);
    host.auth_method = if params.pubkey_authentication == Some(false) {
        AuthMethod::Password
    } else if host.key_path.is_some()
        || host.options.identities_only
        || host.options.agent_socket.as_deref() == Some("none")
    {
        AuthMethod::PrivateKey
    } else {
        AuthMethod::SshAgent
    };
    if let Some(jumps) = &params.proxy_jump {
        let mut ids = Vec::new();
        for jump in jumps.iter().filter(|jump| jump.as_str() != "none") {
            let proxy = resolve(config, path, home, default_user, jump, visiting, resolved)?;
            ids.push(proxy.id.clone());
            resolved.insert(jump.clone(), proxy);
        }
        host.route = match ids.len() {
            0 => RouteConfig::Direct,
            1 => RouteConfig::ProxyJump {
                jump_host_id: ids.remove(0),
            },
            _ => RouteConfig::ProxyJumpChain { jump_host_ids: ids },
        };
    }
    visiting.pop();
    Ok(host)
}

fn stable_id(path: &Path, alias: &str) -> String {
    let key = format!("{}\0{alias}", path.to_string_lossy());
    format!(
        "sshcfg:{}",
        uuid::Uuid::new_v5(&uuid::Uuid::NAMESPACE_URL, key.as_bytes())
    )
}

pub fn parse_target(raw: &str) -> Result<(Option<String>, String, Option<u16>)> {
    let raw = raw.trim().strip_prefix("ssh://").unwrap_or(raw.trim());
    ensure!(
        !raw.is_empty() && !raw.chars().any(char::is_whitespace),
        "SSH 地址不能为空或包含空白"
    );
    let (user, target) = match raw.rsplit_once('@') {
        Some((user, host)) => {
            ensure!(!user.is_empty(), "用户名不能为空");
            (Some(user.to_string()), host)
        }
        None => (None, raw),
    };
    let (host, port) = if let Some(ipv6) = target.strip_prefix('[') {
        let (host, rest) = ipv6.split_once(']').context("IPv6 地址缺少右方括号")?;
        let port = if rest.is_empty() {
            None
        } else {
            Some(
                rest.strip_prefix(':')
                    .context("IPv6 端口格式无效")?
                    .parse::<u16>()?,
            )
        };
        (host, port)
    } else if target.matches(':').count() == 1 {
        let (host, port) = target.split_once(':').expect("single colon");
        (host, Some(port.parse::<u16>()?))
    } else {
        (target, None)
    };
    ensure!(
        !host.is_empty() && !host.contains(['/', '\\', '*', '?', '[', ']']),
        "SSH 主机名无效"
    );
    ensure!(port != Some(0), "端口不能为 0");
    Ok((user, host.to_string(), port))
}

fn expand_path(raw: &str, home: &Path, host: &HostProfile, alias: &str) -> Result<String> {
    let value = expand_tokens(raw, alias, &host.hostname, &host.username, host.port, home)?;
    let path = if value == "~" {
        home.to_path_buf()
    } else if let Some(tail) = value
        .strip_prefix("~/")
        .or_else(|| value.strip_prefix("~\\"))
    {
        home.join(tail)
    } else {
        PathBuf::from(&value)
    };
    ensure!(
        !value.starts_with('~')
            || value == "~"
            || value.starts_with("~/")
            || value.starts_with("~\\"),
        "暂不支持其他用户的 ~ 路径"
    );
    Ok(path.to_string_lossy().into_owned())
}

fn expand_tokens(
    raw: &str,
    alias: &str,
    hostname: &str,
    user: &str,
    port: u16,
    home: &Path,
) -> Result<String> {
    let mut out = String::new();
    let mut chars = raw.chars();
    while let Some(ch) = chars.next() {
        if ch != '%' {
            out.push(ch);
            continue;
        }
        match chars.next() {
            Some('%') => out.push('%'),
            Some('n') => out.push_str(alias),
            Some('h') => out.push_str(hostname),
            Some('r') => out.push_str(user),
            Some('p') => out.push_str(&port.to_string()),
            Some('d') => out.push_str(&home.to_string_lossy()),
            token => bail!("暂不支持 SSH 配置中的 %{token:?} 替换"),
        }
    }
    Ok(out)
}

#[cfg(test)]
#[path = "tests/ssh_config.rs"]
mod tests;
