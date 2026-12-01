export type AuthMethod = 'ed25519' | 'agent' | 'password';
export type HostStatus = 'connected' | 'online' | 'idle';

export interface HostProfile {
  id: string;
  alias: string;
  group: string;
  hostname: string;
  port: number;
  username: string;
  authMethod: AuthMethod;
  latencyMs: number;
  osLabel: string;
  status: HostStatus;
}

export interface RemoteFile {
  id: string;
  name: string;
  type: 'dir' | 'file';
  size?: string;
  modified: string;
  permissions: string;
  content?: string;
  children?: RemoteFile[];
}

export interface TerminalEntry {
  id: string;
  kind: 'command' | 'output' | 'dim' | 'error' | 'accent';
  prompt?: string;
  text: string;
}

export interface TerminalPane {
  id: string;
  cwd: string;
  entries: TerminalEntry[];
  history: string[];
  connectionState: 'connecting' | 'connected' | 'disconnected';
}

export interface SessionTab {
  id: string;
  hostId: string;
  title: string;
  splitMode: boolean;
  activePane: 'primary' | 'secondary';
  primary: TerminalPane;
  secondary?: TerminalPane;
}

export interface SnippetItem {
  id: string;
  label: string;
  command: string;
}

export const INITIAL_HOSTS: HostProfile[] = [
  {
    id: 'h-tokyo',
    alias: 'prod-tokyo',
    group: 'Production',
    hostname: '10.24.8.14',
    port: 22,
    username: 'deploy',
    authMethod: 'ed25519',
    latencyMs: 18,
    osLabel: 'Debian 12.6',
    status: 'connected',
  },
  {
    id: 'h-edge',
    alias: 'api-edge',
    group: 'Production',
    hostname: '10.24.8.32',
    port: 22,
    username: 'root',
    authMethod: 'ed25519',
    latencyMs: 24,
    osLabel: 'Ubuntu 24.04',
    status: 'online',
  },
  {
    id: 'h-db',
    alias: 'db-replica',
    group: 'Production',
    hostname: '10.24.12.9',
    port: 2222,
    username: 'pgadmin',
    authMethod: 'agent',
    latencyMs: 31,
    osLabel: 'Debian 12.6',
    status: 'online',
  },
  {
    id: 'h-mac',
    alias: 'mac-mini',
    group: 'Lab',
    hostname: '192.168.1.40',
    port: 22,
    username: 'yuki',
    authMethod: 'ed25519',
    latencyMs: 4,
    osLabel: 'macOS 15.2',
    status: 'connected',
  },
  {
    id: 'h-eu',
    alias: 'staging-eu',
    group: 'Lab',
    hostname: '172.16.4.88',
    port: 22,
    username: 'ops',
    authMethod: 'password',
    latencyMs: 112,
    osLabel: 'Alpine 3.20',
    status: 'idle',
  },
];

export const INITIAL_SNIPPETS: SnippetItem[] = [
  { id: 's-1', label: 'Disk usage', command: 'df -h' },
  { id: 's-2', label: 'Containers', command: 'docker ps' },
  { id: 's-3', label: 'Load & uptime', command: 'uptime' },
  { id: 's-4', label: 'Nginx errors', command: 'cat /var/log/nginx/error.log' },
  { id: 's-5', label: 'Listening ports', command: 'ss -tlnp' },
];

export const REMOTE_FILESYSTEM: Record<string, RemoteFile[]> = {
  'h-tokyo': [
    {
      id: 'f-srv',
      name: 'srv',
      type: 'dir',
      modified: 'Today',
      permissions: 'drwxr-xr-x',
      children: [
        {
          id: 'f-compose',
          name: 'compose.yaml',
          type: 'file',
          size: '1.4 KB',
          modified: '14:20',
          permissions: '-rw-r--r--',
          content: `version: "3.9"

services:
  gateway:
    image: ghcr.io/sumi/edge:2.4.1
    container_name: tokyo-edge-ingress
    ports:
      - "80:80"
      - "443:8443"
    environment:
      - REGION=ap-northeast-1
      - CPUI_DRAWER_THREADS=4
      - LOG_FORMAT=json
    volumes:
      - /etc/nginx/certs:/etc/ssl/certs:ro
      - /var/log/sumi:/var/log/gateway
    restart: unless-stopped
    deploy:
      resources:
        limits:
          cpus: "2.0"
          memory: 512M

  redis:
    image: redis:7.2-alpine
    command: ["redis-server", "--appendonly", "yes", "--requirepass", "sumi_vault_2026"]
    restart: unless-stopped`,
        },
        {
          id: 'f-deploy',
          name: 'deploy.sh',
          type: 'file',
          size: '890 B',
          modified: 'Today',
          permissions: '-rwxr-xr-x',
          content: `#!/usr/bin/env bash
set -euo pipefail

echo "=== [Sumi Remote Deploy] Tokyo Cluster ==="
echo "Pulling latest edge containers..."
docker compose pull gateway

echo "Running health checks..."
curl -fsS http://127.0.0.1:8080/health || exit 1

echo "Zero-downtime rolling reload..."
docker compose up -d --no-deps --build gateway
echo "✓ Deploy completed successfully at $(date -u)"`,
        },
        {
          id: 'f-env',
          name: '.env.prod',
          type: 'file',
          size: '412 B',
          modified: 'Yesterday',
          permissions: '-rw-------',
          content: `NODE_ENV=production
REGION=ap-northeast-1
INSTANCE_ID=i-09f48ac1
PORT=8443
LOG_LEVEL=warn
METRICS_PORT=9090
SECRET_KEY=ed25519_sk_9481adbf29
DATABASE_URL=postgres://pgadmin:vault@10.24.12.9:2222/sumi_prod`,
        },
        {
          id: 'f-bin',
          name: 'sumi-agent',
          type: 'file',
          size: '4.2 MB',
          modified: 'Feb 18',
          permissions: '-rwxr-xr-x',
          content: '<ELF 64-bit LSB executable, x86-64, dynamically linked>',
        },
      ],
    },
    {
      id: 'f-etc',
      name: 'etc',
      type: 'dir',
      modified: 'Feb 12',
      permissions: 'drwxr-xr-x',
      children: [
        {
          id: 'f-nginx',
          name: 'nginx.conf',
          type: 'file',
          size: '2.1 KB',
          modified: 'Feb 12',
          permissions: '-rw-r--r--',
          content:
            'worker_processes auto;\nevents { worker_connections 2048; }\nhttp {\n  keepalive_timeout 65;\n  server_tokens off;\n}',
        },
      ],
    },
    {
      id: 'f-log',
      name: 'var/log',
      type: 'dir',
      modified: '09:42',
      permissions: 'drwxr-x---',
      children: [
        {
          id: 'f-err',
          name: 'error.log',
          type: 'file',
          size: '18 KB',
          modified: '09:42',
          permissions: '-rw-r-----',
          content:
            '2026/03/28 09:41:02 [notice] 1402#0: signal process started\n2026/03/28 09:42:18 [info] tls handshake completed 1.8ms',
        },
      ],
    },
    {
      id: 'f-readme',
      name: 'README.txt',
      type: 'file',
      size: '340 B',
      modified: 'Jan 29',
      permissions: '-rw-r--r--',
      content: 'Primary Tokyo ingress node.\nManaged via SSH + Ed25519 hardware key.',
    },
  ],
  'h-mac': [
    {
      id: 'm-proj',
      name: 'Projects',
      type: 'dir',
      modified: 'Today',
      permissions: 'drwxr-xr-x',
      children: [
        {
          id: 'm-cargo',
          name: 'Cargo.toml',
          type: 'file',
          size: '620 B',
          modified: 'Today',
          permissions: '-rw-r--r--',
          content: '[package]\nname = "sumi-ssh"\nversion = "0.2.0"\nedition = "2024"\n\n[dependencies]\ncpui = "0.1.1"',
        },
        {
          id: 'm-main',
          name: 'main.rs',
          type: 'file',
          size: '2.8 KB',
          modified: 'Today',
          permissions: '-rw-r--r--',
          content: 'fn main() -> Result<(), cpui::Error> {\n    cpui::run(Options::default(), Sumi::default())\n}',
        },
      ],
    },
    {
      id: 'm-ssh',
      name: '.ssh',
      type: 'dir',
      modified: 'Feb 04',
      permissions: 'drwx------',
      children: [
        {
          id: 'm-cfg',
          name: 'config',
          type: 'file',
          size: '510 B',
          modified: 'Feb 04',
          permissions: '-rw-------',
          content: 'Host prod-tokyo\n  HostName 10.24.8.14\n  User deploy\n  IdentityFile ~/.ssh/id_ed25519',
        },
      ],
    },
  ],
};

export interface EditorDocument {
  id: string;
  fileId: string;
  name: string;
  path: string;
  content: string;
  isModified: boolean;
  language: string;
}

export function getHostFiles(hostId: string): RemoteFile[] {
  return REMOTE_FILESYSTEM[hostId] ?? REMOTE_FILESYSTEM['h-tokyo'];
}

export function findRemoteFile(
  files: RemoteFile[],
  targetId: string,
  parentPath = ''
): { file: RemoteFile; fullPath: string } | null {
  for (const item of files) {
    const currentPath = parentPath ? `${parentPath}/${item.name}` : item.name;
    if (item.id === targetId) {
      return { file: item, fullPath: currentPath };
    }
    if (item.children) {
      const nested = findRemoteFile(item.children, targetId, currentPath);
      if (nested) return nested;
    }
  }
  return null;
}

export function inferLanguage(filename: string): string {
  if (filename.endsWith('.rs')) return 'Rust';
  if (filename.endsWith('.yaml') || filename.endsWith('.yml')) return 'YAML';
  if (filename.endsWith('.sh') || filename.endsWith('.bash')) return 'Shell';
  if (filename.endsWith('.conf') || filename.endsWith('.ini')) return 'Config';
  if (filename.endsWith('.toml')) return 'TOML';
  if (filename.endsWith('.json')) return 'JSON';
  if (filename.startsWith('.env')) return 'Env';
  if (filename.endsWith('.txt') || filename.endsWith('.md')) return 'Markdown';
  return 'Plain Text';
}

export function createInitialSession(host: HostProfile): SessionTab {
  const prompt = `${host.username}@${host.alias}`;
  return {
    id: `sess-${host.id}-${Date.now()}`,
    hostId: host.id,
    title: host.alias,
    splitMode: false,
    activePane: 'primary',
    primary: {
      id: `pane-${host.id}-1`,
      cwd: host.osLabel.startsWith('macOS') ? '~/Projects' : '/srv',
      connectionState: 'connected',
      history: ['uptime', 'ls -la'],
      entries: [
        {
          id: 'e-1',
          kind: 'dim',
          text: `Connected to ${host.alias} (${host.hostname}:${host.port}) · ${host.osLabel}`,
        },
        {
          id: 'e-2',
          kind: 'command',
          prompt: `${prompt}:~`,
          text: 'uptime',
        },
        {
          id: 'e-3',
          kind: 'output',
          text: ' 14:22:08 up 48 days,  6:14,  1 user,  load average: 0.14, 0.11, 0.09',
        },
      ],
    },
  };
}

export function executeVirtualCommand(
  rawCommand: string,
  host: HostProfile,
  pane: TerminalPane
): {
  nextCwd: string;
  output: TerminalEntry[];
  clear?: boolean;
  disconnect?: boolean;
} {
  const cmd = rawCommand.trim();
  const parts = cmd.split(/\s+/);
  const bin = parts[0] ?? '';
  const arg = parts[1] ?? '';

  const mk = (text: string, kind: TerminalEntry['kind'] = 'output'): TerminalEntry => ({
    id: `${Date.now()}-${Math.random().toString(36).slice(2, 6)}`,
    kind,
    text,
  });

  if (!cmd) {
    return { nextCwd: pane.cwd, output: [] };
  }

  if (bin === 'clear') {
    return { nextCwd: pane.cwd, output: [], clear: true };
  }

  if (bin === 'exit' || bin === 'logout') {
    return {
      nextCwd: pane.cwd,
      output: [mk(`Connection to ${host.hostname} closed.`, 'dim')],
      disconnect: true,
    };
  }

  if (bin === 'help') {
    return {
      nextCwd: pane.cwd,
      output: [
        mk('Available commands:', 'dim'),
        mk('  ls, pwd, cd <dir>, cat <file>, whoami, uname -a'),
        mk('  uptime, df -h, docker ps, ss -tlnp, clear, exit'),
      ],
    };
  }

  if (bin === 'whoami') {
    return { nextCwd: pane.cwd, output: [mk(host.username)] };
  }

  if (bin === 'pwd') {
    return { nextCwd: pane.cwd, output: [mk(pane.cwd)] };
  }

  if (bin === 'uname') {
    return {
      nextCwd: pane.cwd,
      output: [
        mk(
          host.osLabel.startsWith('macOS')
            ? `Darwin ${host.alias} 24.2.0 Darwin Kernel Version 24.2.0 arm64`
            : `Linux ${host.alias} 6.1.0-28-amd64 #1 SMP PREEMPT_DYNAMIC x86_64 GNU/Linux`
        ),
      ],
    };
  }

  if (bin === 'uptime') {
    return {
      nextCwd: pane.cwd,
      output: [mk(' 14:24:19 up 48 days,  6:16,  1 user,  load average: 0.12, 0.10, 0.08')],
    };
  }

  if (bin === 'df') {
    return {
      nextCwd: pane.cwd,
      output: [
        mk('Filesystem      Size  Used Avail Use% Mounted on'),
        mk('/dev/nvme0n1p1   64G   18G   43G  30% /'),
        mk('tmpfs           3.9G  1.2M  3.9G   1% /run'),
      ],
    };
  }

  if (bin === 'docker') {
    return {
      nextCwd: pane.cwd,
      output: [
        mk('CONTAINER ID   IMAGE                        STATUS          PORTS'),
        mk('8f21a904c31e   ghcr.io/sumi/edge:2.4.1      Up 14 days      0.0.0.0:443->8443/tcp'),
        mk('3c90e112b7a0   postgres:16-alpine           Up 48 days      127.0.0.1:5432->5432/tcp'),
      ],
    };
  }

  if (bin === 'ss') {
    return {
      nextCwd: pane.cwd,
      output: [
        mk('State    Recv-Q   Send-Q     Local Address:Port      Peer Address:Port'),
        mk('LISTEN   0        511              0.0.0.0:443            0.0.0.0:*'),
        mk(`LISTEN   0        128              0.0.0.0:${host.port}             0.0.0.0:*`),
      ],
    };
  }

  if (bin === 'ls') {
    const files = getHostFiles(host.id);
    if (parts.includes('-la') || parts.includes('-l')) {
      const list = files.map(
        (f) =>
          `${f.permissions}  1 ${host.username.padEnd(6)} ${host.username.padEnd(6)} ${(
            f.size ?? '4.0K'
          ).padStart(6)} ${f.modified.padEnd(9)} ${f.name}${f.type === 'dir' ? '/' : ''}`
      );
      return { nextCwd: pane.cwd, output: list.map((line) => mk(line)) };
    }
    return {
      nextCwd: pane.cwd,
      output: [
        mk(files.map((f) => (f.type === 'dir' ? `${f.name}/` : f.name)).join('   ')),
      ],
    };
  }

  if (bin === 'cd') {
    if (!arg || arg === '~') return { nextCwd: '~', output: [] };
    if (arg === '..') {
      const pieces = pane.cwd.split('/').filter(Boolean);
      pieces.pop();
      return { nextCwd: pieces.length ? `/${pieces.join('/')}` : '~', output: [] };
    }
    const next = arg.startsWith('/') ? arg : `${pane.cwd === '~' ? '' : pane.cwd}/${arg}`;
    return { nextCwd: next, output: [] };
  }

  if (bin === 'cat') {
    if (!arg) {
      return { nextCwd: pane.cwd, output: [mk('cat: missing file operand', 'error')] };
    }
    const allFiles = getHostFiles(host.id).flatMap((f) =>
      f.type === 'dir' ? f.children ?? [] : [f]
    );
    const cleanName = arg.split('/').pop();
    const match = allFiles.find((f) => f.name === cleanName || f.name === arg);
    if (match?.content) {
      return {
        nextCwd: pane.cwd,
        output: match.content.split('\n').map((l) => mk(l)),
      };
    }
    return {
      nextCwd: pane.cwd,
      output: [mk(`cat: ${arg}: No such file or directory`, 'error')],
    };
  }

  if (bin === 'ping') {
    const target = arg || host.hostname;
    return {
      nextCwd: pane.cwd,
      output: [
        mk(`PING ${target}: 56 data bytes`),
        mk(`64 bytes from ${target}: icmp_seq=0 ttl=58 time=${host.latencyMs}.2 ms`),
        mk(`64 bytes from ${target}: icmp_seq=1 ttl=58 time=${host.latencyMs}.0 ms`),
      ],
    };
  }

  return {
    nextCwd: pane.cwd,
    output: [mk(`zsh: command not found: ${bin}  (try "help")`, 'error')],
  };
}
