use super::*;

#[test]
fn imports_includes_wildcard_defaults_multiple_keys_and_jump_chains() {
    let dir = tempfile::tempdir().unwrap();
    let ssh = dir.path().join(".ssh");
    std::fs::create_dir(&ssh).unwrap();
    std::fs::write(
        ssh.join("included.conf"),
        "Host jump-a\n HostName 127.0.0.1\n Port 2222\nHost jump-b\n HostName 127.0.0.2\n",
    )
    .unwrap();
    std::fs::write(ssh.join("config"), "Include included.conf\nHost app other\n HostName internal.example\n User deploy\n IdentityFile ~/.ssh/first\n IdentityFile ~/.ssh/second\n ProxyJump jump-a,ops@jump-b:2200\nHost *\n User fallback\n ServerAliveInterval 17\n").unwrap();
    let report = import_file(&ssh.join("config"), dir.path(), "local-user").unwrap();
    assert!(report.warnings.is_empty(), "{:?}", report.warnings);
    let app = report
        .hosts
        .iter()
        .find(|host| host.alias == "app")
        .unwrap();
    assert_eq!(app.username, "deploy");
    assert_eq!(app.hostname, "internal.example");
    assert_eq!(app.options.keepalive_interval_secs, 17);
    assert!(app.key_path.as_ref().unwrap().ends_with("first"));
    assert_eq!(app.options.additional_key_paths.len(), 1);
    let RouteConfig::ProxyJumpChain { jump_host_ids } = &app.route else {
        panic!("expected jump chain")
    };
    assert_eq!(jump_host_ids.len(), 2);
    let second = report
        .hosts
        .iter()
        .find(|host| host.id == jump_host_ids[1])
        .unwrap();
    assert_eq!((&*second.username, second.port), ("ops", 2200));
    assert!(!report.hosts.iter().any(|host| host.alias == "*"));
    let second_report = import_file(&ssh.join("config"), dir.path(), "local-user").unwrap();
    assert_eq!(
        app.id,
        second_report
            .hosts
            .iter()
            .find(|host| host.alias == "app")
            .unwrap()
            .id
    );
}

#[test]
fn first_matching_value_wins_and_proxycommand_is_not_silently_bypassed() {
    let dir = tempfile::tempdir().unwrap();
    let config = dir.path().join("config");
    std::fs::write(&config,"Host *\n User global-first\nHost direct\n User later\nHost proxied\n ProxyCommand ssh bastion -W %h:%p\n").unwrap();
    let report = import_file(&config, dir.path(), "local").unwrap();
    assert_eq!(report.hosts.len(), 1);
    assert_eq!(report.hosts[0].username, "global-first");
    assert_eq!(report.warnings.len(), 1);
    assert!(report.warnings[0].contains("ProxyCommand"));
}

#[test]
fn jump_cycles_and_include_cycles_are_rejected() {
    let dir = tempfile::tempdir().unwrap();
    let ssh = dir.path().join(".ssh");
    std::fs::create_dir(&ssh).unwrap();
    let config = ssh.join("config");
    std::fs::write(&config, "Host a\n ProxyJump b\nHost b\n ProxyJump a\n").unwrap();
    let report = import_file(&config, dir.path(), "local").unwrap();
    assert!(report.hosts.is_empty());
    assert_eq!(report.warnings.len(), 2);
    std::fs::write(&config, "Include config\n").unwrap();
    assert!(import_file(&config, dir.path(), "local").is_err());
}

#[test]
fn parses_bracketed_ipv6_and_rejects_invalid_ports() {
    assert_eq!(
        parse_target("ssh://deploy@[::1]:2222").unwrap(),
        (Some("deploy".into()), "::1".into(), Some(2222))
    );
    assert_eq!(parse_target("::1").unwrap().1, "::1");
    for input in [
        "host:0",
        "host:70000",
        "host:no",
        "@host",
        "[::1",
        "",
        "host bad",
    ] {
        assert!(parse_target(input).is_err(), "{input}");
    }
}
