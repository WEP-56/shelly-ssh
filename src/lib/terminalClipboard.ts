import type { Terminal } from '@xterm/xterm'
import { readClipboardText, writeClipboardText } from './clipboard'

type ShortcutAction = 'copy' | 'paste' | 'selectAll' | 'search' | 'clear' | 'scrollTop' | 'scrollBottom'

interface ShortcutBinding {
  action: ShortcutAction
  key: string
  ctrl?: boolean
  shift?: boolean
}

export interface TerminalShortcutHandlers {
  pasteText: (text: string) => void
  openSearch: () => void
  logPrefix: string
}

const SHORTCUTS: readonly ShortcutBinding[] = [
  { action: 'copy', key: 'c', ctrl: true, shift: true },
  { action: 'copy', key: 'Insert', ctrl: true },
  { action: 'paste', key: 'v', ctrl: true },
  { action: 'paste', key: 'v', ctrl: true, shift: true },
  { action: 'paste', key: 'Insert', shift: true },
  { action: 'selectAll', key: 'a', ctrl: true, shift: true },
  { action: 'search', key: 'f', ctrl: true, shift: true },
  { action: 'clear', key: 'k', ctrl: true, shift: true },
  { action: 'scrollTop', key: 'Home', ctrl: true, shift: true },
  { action: 'scrollBottom', key: 'End', ctrl: true, shift: true },
]

function matchesBinding(event: KeyboardEvent, binding: ShortcutBinding) {
  return event.key.toLowerCase() === binding.key.toLowerCase()
    && event.ctrlKey === !!binding.ctrl
    && event.shiftKey === !!binding.shift
    && !event.altKey
    && !event.metaKey
}

function consume(event: KeyboardEvent) {
  event.preventDefault()
  event.stopPropagation()
}

function copySelection(term: Terminal, logPrefix: string) {
  const text = term.getSelection()
  if (!text) return
  void writeClipboardText(text).catch(error => console.warn(`${logPrefix} copy failed`, error))
}

export function prepareTerminalPaste(term: Terminal, text: string) {
  const normalized = text.replace(/\r\n|\n/g, '\r')
  return term.modes.bracketedPasteMode
    ? `\x1b[200~${normalized}\x1b[201~`
    : normalized
}

export function attachTerminalClipboardShortcuts(term: Terminal, handlers: TerminalShortcutHandlers) {
  term.attachCustomKeyEventHandler(event => {
    if (event.type !== 'keydown') return true

    // Match Windows console behavior: Ctrl+C copies an active selection,
    // otherwise it remains the shell interrupt key.
    if (matchesBinding(event, { action: 'copy', key: 'c', ctrl: true })) {
      if (!term.hasSelection()) return true
      consume(event)
      copySelection(term, handlers.logPrefix)
      return false
    }

    const binding = SHORTCUTS.find(candidate => matchesBinding(event, candidate))
    if (!binding) return true
    consume(event)

    switch (binding.action) {
      case 'copy':
        copySelection(term, handlers.logPrefix)
        break
      case 'paste':
        void readClipboardText()
          .then(text => {
            if (text) handlers.pasteText(text)
          })
          .catch(error => console.warn(`${handlers.logPrefix} paste failed`, error))
        break
      case 'selectAll':
        term.selectAll()
        break
      case 'search':
        handlers.openSearch()
        break
      case 'clear':
        term.clear()
        break
      case 'scrollTop':
        term.scrollToTop()
        break
      case 'scrollBottom':
        term.scrollToBottom()
        break
    }
    return false
  })
}
