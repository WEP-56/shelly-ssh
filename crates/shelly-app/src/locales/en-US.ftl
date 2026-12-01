## Common
app-title = Shelly
common-close = Close
common-cancel = Cancel
common-save = Save
common-upload = Upload file
common-new-file = New file
common-remote = Remote
common-unsaved = Unsaved changes
common-download = Download

## Host Rail
rail-hide = Hide hosts (Ctrl+\)
rail-show = Show hosts (Ctrl+\)
rail-new-host = New Host
rail-filter = Filter
rail-empty = No matching hosts
group-Production = Production
group-Lab = Lab
group-Quick = Quick
group-General = General

## Native Titlebar
title-quick-connect = Quick connect (Ctrl+K)
title-quick-jump = Command palette (Ctrl+K)
title-split-pane = Split terminal (Ctrl+D)
title-files = Files SFTP (Ctrl+E)
title-remote-ide = Remote IDE mode (Ctrl+I)
title-exit-ide = Exit IDE mode (Ctrl+I)
title-snippets = Snippets
title-preferences = Preferences (Ctrl+,)
title-minimize = Minimize
title-maximize = Maximize
title-restore = Restore

## Snippets
snippets-title = Snippets
snippet-s-1 = Disk usage
snippet-s-2 = Containers
snippet-s-3 = Load & uptime
snippet-s-4 = Nginx errors
snippet-s-5 = Listening ports

## Context Menus
menu-new-tab = New Tab
menu-edit-host = Edit Host…
menu-duplicate = Duplicate
menu-remove = Remove
menu-remove-title = Remove “{ $alias }”?
menu-remove-desc = Only the saved profile is removed. Active sessions stay open.
menu-copy-host = Copy Host Address
menu-paste = Paste Clipboard
menu-split = Split Pane
menu-close-split = Close Split
menu-clear-buffer = Clear Buffer
menu-reconnect = Reconnect
menu-open-editor = Open in Remote IDE
menu-open-terminal = Cat in Terminal

## Files & SFTP
files-title = Files
files-explorer = Explorer
files-close = Close files
files-new-file = New file
files-created = Created { $file } on { $host }
files-uploaded = Uploaded to { $host }
files-downloaded = Downloaded { $file }

## Terminal
terminal-no-session = No active session
terminal-no-session-desc = Connect to a host from the left rail or press Ctrl+K
terminal-connect-host = Connect to a host (Ctrl+K)
terminal-reconnect = Reconnect
terminal-handshake = handshake
terminal-title = Terminal
terminal-split = Split terminal (Ctrl+D)
terminal-clear = Clear buffer (Ctrl+L)
terminal-expand = Expand height
terminal-restore = Restore height
terminal-collapse = Collapse terminal
terminal-show = Show terminal

## Remote Editor
editor-no-file = No file open
editor-no-file-desc = Select a file from the Explorer on the left to edit remotely
editor-save = Save file (Ctrl+S)
editor-ln-col = Ln { $line }, Col { $col }

## Preferences
prefs-title = Preferences
prefs-tab-window = Window
prefs-tab-terminal = Terminal
prefs-tab-shortcuts = Shortcuts
prefs-tab-desktop = Background
prefs-general = General
prefs-connections = Connections
prefs-about = About
prefs-search = Search settings
prefs-search-results = Search results
prefs-search-empty = No matching settings
prefs-close = Close settings
prefs-startup-group = Startup and background
prefs-exit-group = Exit
prefs-exit-note = Checks unsaved documents and running tasks before exiting.
prefs-theme-group = Theme and colors
prefs-layout-group = Layout
prefs-terminal-group = Text and cursor
prefs-import-note = Import hosts, identity files and jump hosts from an OpenSSH configuration.
prefs-vault-note = Credentials are encrypted locally. Use a master password or bind to this Windows user.
prefs-mcp-local = Local service
prefs-mcp-description = Let an AI client connect to hosts and execute commands with live output in Shelly.
prefs-mcp-profile = Exit the regular Shelly window for this profile before starting the MCP client. Use a separate profile for parallel sessions.
prefs-mcp-tools = Tools and permissions
prefs-mcp-permissions = Phase one uses saved credentials without per-command approval. Unknown host keys and missing authentication still require confirmation.
prefs-shortcuts-group = Common actions
prefs-about-description = A native Windows SSH / SFTP client and lightweight remote editor.
prefs-about-source = Distributions include matching source code and third-party licenses.
prefs-startup = Start Shelly when I sign in to Windows
prefs-startup-note = Starts in the tray for this profile. Update this setting after moving the portable folder.
prefs-close-tray = Keep running in the tray when I close the window
prefs-close-tray-note = Sessions and jobs stay connected. Use Quit Shelly to exit.
tray-show = Show Shelly
tray-quit = Quit Shelly
tray-unavailable = Tray unavailable; the window will stay accessible
prefs-appearance = Appearance
prefs-appearance-note = Archival Paper or Obsidian Dark
prefs-paper = Paper
prefs-obsidian = Obsidian
prefs-terminal-surface = Terminal surface
prefs-terminal-surface-note = Box contrast in Paper mode
prefs-ink-shell = Sumi Ink
prefs-paper-shell = Archival Paper
prefs-compact = Compact density
prefs-compact-note = Smaller controls and spacing to show more content
prefs-language = Language
prefs-language-note = Interface display language
prefs-mono-size = Mono font size
prefs-cursor-shape = Cursor shape
prefs-cursor-block = Block
prefs-cursor-bar = Bar
prefs-cursor-underline = Underline
prefs-sc-quick = Quick jump / connect
prefs-sc-rail = Toggle host rail
prefs-sc-split = Split terminal pane
prefs-sc-files = Toggle files (SFTP)
prefs-sc-ide = Remote IDE mode
prefs-sc-save = Save remote file
prefs-sc-clear = Clear terminal

## Host Dialog & Command Palette
host-new-title = New Host
host-edit-title = Edit Host
host-alias = Alias
host-group = Group
host-address = Host
host-port = Port
host-username = Username
host-auth = Auth
host-auth-key = SSH private key
host-auth-agent = SSH Agent
host-auth-password = Password
host-add-btn = Add Host
palette-placeholder = Host alias, command, or user@host…
palette-connect = Quick SSH
palette-new-host = New Host…
palette-split = Toggle Split Pane
palette-sftp = Toggle Files (SFTP)
palette-ide = Toggle Remote IDE Mode
palette-prefs = Preferences…

## Toasts
toast-updated = Updated { $alias }
toast-added = Added { $alias }
toast-duplicated = Duplicated { $alias }
toast-removed = Removed { $alias }
toast-copied = Copied to clipboard
toast-saved-file = Saved { $file } to { $host }
toast-switched-ide = Switched to Remote IDE Workspace
toast-switched-classic = Returned to Classic Terminal View

auth-title = Connection authentication
auth-host-key-note = Verify this fingerprint through a trusted channel. Continuing saves the host key; a changed key will block future connections.
auth-continue = Continue
terminal-input-full = Input queue is full or the connection has closed. Please retry.
terminal-copy-selection = Copy selection
host-import-config = Import SSH Config…
host-imported = Imported or updated { $count } hosts
host-key-path = Private key file
host-browse-key = Browse…
host-key-passphrase = Key passphrase
host-password = Login password
host-secret-optional = Leave blank to keep the saved secret or ask on connection
host-agent-socket = Agent address (optional)
host-agent-auto = Detect OpenSSH Agent / Pageant
host-route = Connection route
host-route-direct = Direct
host-route-imported = Keep imported jump chain
host-saved = Host saved
host-invalid-port = Port must be between 1 and 65535
host-jump-required = Choose a jump host
host-required-fields = Enter a host alias, address and username
files-not-ready = SFTP integration is in progress. This operation has not been performed.
vault-title = Credential vault
vault-master-password = Set master password
vault-use-dpapi = Bind to this PC
vault-lock = Lock
vault-unlock = Unlock
vault-enter-password = Enter the current master password
vault-new-password = Enter a new master password
vault-confirm-password = Confirm the new master password
vault-password-mismatch = Passwords differ or are empty
vault-updated = Vault state updated

files-loading = Loading…
files-refresh = Refresh
files-saving = Saving…
files-saved = File saved to remote host
files-unavailable = Session unavailable or file queue full; please retry
files-discard-title = Discard unsaved changes?
files-discard-description = Closing discards local edits and cancels transfers. A save in progress may already have reached the server.
files-discard-confirm = Discard and close

files-new-directory = New folder
files-rename = Rename
files-delete = Delete
files-delete-description = Deletes the remote file or empty folder permanently. Nonempty folders are not removed recursively.
files-confirm = Confirm
files-invalid-name = Enter a valid name without path separators or line breaks
files-close-before-move = Save and close documents under this path first
files-transfer-complete = File transfer complete
files-transfer-failed = Incomplete

files-quit-title = Quit with unfinished work?
files-quit-description = There are unsaved documents, active transfers or MCP jobs. Quitting disconnects the sessions; save or wait before exiting.
files-cd = Open directory in terminal
files-copy-path = Copy full path

host-sftp-sudo = Use sudo for SFTP files (takes effect after reconnect)
host-preserve-metadata = Preserve accessible ACLs and extended attributes (Linux)
host-preserve-metadata-help = Requires Python 3 and SSH commands; uses sudo when SFTP sudo is enabled. Refuses saves on hard-linked files or failed checks. Attributes hidden from this account cannot be preserved. Takes effect after reconnect.

files-export = Export local copy

editor-find = Find text
editor-find-next = Next
editor-find-prev = Previous
editor-replace = Replace
editor-replace-all = Replace all
editor-replaced = Replaced { $count } matches
editor-find-case = Match case
editor-find-word = Whole word
editor-find-regex = Regular expression
editor-find-regex-help = Regular expression; groups and multiline matches supported, lookaround and backreferences unsupported
editor-find-close = Close find (Esc)
editor-find-searching = Searching…
editor-find-replacing = Preparing replacements…
editor-find-count = { $current } / { $count }
editor-find-limited = More than { $count } matches; narrow the query
editor-find-invalid = Invalid search expression
editor-replace-help = Regex mode supports $1, { "${name}" }, \n and \t; literal mode preserves text

terminal-paste = Paste
terminal-find = Search terminal history
terminal-no-match = No matches found
terminal-clipboard-empty = Clipboard text unavailable or clipboard busy

files-connection-lost = Connection lost. Reconnect and check the destination file.
files-save-unconfirmed = Connection interrupted; the save result is unconfirmed. Local edits are preserved. Reconnect and check the remote file; you can export a local copy first.
files-reload-interrupted = Connection interrupted before reloading finished. Local content is preserved. Reconnect and try again.

files-reload = Reload from remote
files-reload-title = Discard local changes and reload?
files-reload-description = Reads the latest remote content and replaces this document. Export a local copy first to keep your edits.
files-reload-confirm = Discard and reload
files-reload-edited = Edits were made during reload. Local content was kept; review and retry.
files-reloaded = Latest remote content loaded
files-conflict = Remote content changed; local edits were kept
files-save-failed = Remote operation needs attention; local content was kept
