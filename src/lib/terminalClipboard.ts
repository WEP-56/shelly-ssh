import type { Terminal } from '@xterm/xterm'

function matchesShortcut(event: KeyboardEvent, key: string, code: string) {
  return event.ctrlKey && event.shiftKey && (event.key.toLowerCase() === key || event.code === code)
}

export function attachTerminalClipboardShortcuts(term: Terminal, logPrefix: string) {
  term.attachCustomKeyEventHandler(event => {
    if (event.type !== 'keydown') return true

    if (matchesShortcut(event, 'c', 'KeyC')) {
      if (term.hasSelection()) {
        const text = term.getSelection()
        if (text) {
          navigator.clipboard?.writeText(text).catch(err => console.warn(`${logPrefix} copy shortcut failed`, err))
        }
      }
      return false
    }

    if (matchesShortcut(event, 'v', 'KeyV')) {
      navigator.clipboard?.readText()
        .then(text => {
          if (text) term.paste(text)
        })
        .catch(err => console.warn(`${logPrefix} paste shortcut failed`, err))
      return false
    }

    return true
  })
}
