import { useEffect, useRef, useState } from 'react'
import { Terminal } from '@xterm/xterm'
import { FitAddon } from '@xterm/addon-fit'
import { SearchAddon } from '@xterm/addon-search'
import { WebLinksAddon } from '@xterm/addon-web-links'
import { localStart, localInput, localResize, onLocalData, onLocalClosed } from '../lib/local'
import { useStore, type CustomTheme, type TerminalSettings, type ThemeMode } from '../store'
import { terminalPalette } from '../lib/theme'
import { readClipboardText, writeClipboardText } from '../lib/clipboard'
import { attachTerminalClipboardShortcuts, prepareTerminalPaste } from '../lib/terminalClipboard'
import { TerminalSearchBar } from './TerminalSearchBar'

function terminalOptions(settings: TerminalSettings, themeMode: ThemeMode, customTheme?: CustomTheme | null) {
  const palette = terminalPalette(themeMode, customTheme)
  return {
    theme: {
      background: palette.localBackground,
      foreground: palette.foreground,
      cursor: palette.cursor,
      selectionBackground: palette.selectionBackground,
    },
    fontFamily: settings.fontFamily,
    fontSize: settings.fontSize,
    lineHeight: settings.lineHeight,
    cursorStyle: settings.cursorStyle,
    cursorBlink: settings.cursorBlink,
    scrollback: settings.scrollback,
    bellStyle: settings.bell ? 'sound' as const : 'none' as const,
    rightClickSelectsWord: settings.rightClickSelectsWord,
  }
}

export function LocalTerminal({ height }: { height: number }) {
  const containerRef = useRef<HTMLDivElement>(null)
  const termRef      = useRef<Terminal | null>(null)
  const fitRef       = useRef<FitAddon | null>(null)
  const searchRef    = useRef<SearchAddon | null>(null)
  const pasteTextRef = useRef<(text: string) => void>(() => undefined)
  const [sessionId, setSessionId] = useState<string | null>(null)
  const [searchOpen, setSearchOpen] = useState(false)
  const [searchQuery, setSearchQuery] = useState('')
  const terminalSettings = useStore(s => s.terminalSettings)
  const themeMode = useStore(s => s.themeMode)
  const customTheme = useStore(s => s.customThemes.find(theme => theme.id === s.themeMode) ?? null)
  const palette = terminalPalette(themeMode, customTheme)

  // mount terminal
  useEffect(() => {
    if (!containerRef.current) return
    const state = useStore.getState()
    const customTheme = state.customThemes.find(theme => theme.id === state.themeMode) ?? null
    const term = new Terminal(terminalOptions(state.terminalSettings, state.themeMode, customTheme))
    const fit = new FitAddon()
    const search = new SearchAddon()
    term.loadAddon(fit)
    term.loadAddon(search)
    term.loadAddon(new WebLinksAddon())
    attachTerminalClipboardShortcuts(term, {
      pasteText: text => pasteTextRef.current(text),
      openSearch: () => setSearchOpen(true),
      logPrefix: '[local-terminal]',
    })
    term.open(containerRef.current)
    fit.fit()
    term.focus()
    termRef.current = term
    fitRef.current  = fit
    searchRef.current = search

    const ro = new ResizeObserver(() => fit.fit())
    ro.observe(containerRef.current)

    // start local shell
    const cols = term.cols, rows = term.rows
    localStart(cols, rows).then(id => setSessionId(id))

    return () => {
      ro.disconnect()
      term.dispose()
      searchRef.current = null
      pasteTextRef.current = () => undefined
    }
  }, [])

  useEffect(() => {
    const term = termRef.current
    if (!term) return
    term.options = terminalOptions(terminalSettings, themeMode, customTheme)
    requestAnimationFrame(() => fitRef.current?.fit())
  }, [terminalSettings, themeMode, customTheme])

  useEffect(() => {
    const el = containerRef.current
    const term = termRef.current
    if (!el || !term) return
    const onMouseUp = (event: MouseEvent) => {
      if (event.button !== 0 || !terminalSettings.copyOnSelect || !term.hasSelection()) return
      const text = term.getSelection()
      if (text) void writeClipboardText(text).catch(err => console.warn('[local-terminal] copy selection failed', err))
    }
    const onContextMenu = (event: MouseEvent) => {
      if (!terminalSettings.rightClickPaste) return
      event.preventDefault()
      event.stopPropagation()
      readClipboardText()
        .then(text => {
          if (text) pasteTextRef.current(text)
        })
        .catch(err => console.warn('[local-terminal] paste failed', err))
    }
    el.addEventListener('mouseup', onMouseUp)
    el.addEventListener('contextmenu', onContextMenu, { capture: true })
    return () => {
      el.removeEventListener('mouseup', onMouseUp)
      el.removeEventListener('contextmenu', onContextMenu, true)
    }
  }, [terminalSettings.copyOnSelect, terminalSettings.rightClickPaste])

  // re-fit when height changes
  useEffect(() => { fitRef.current?.fit() }, [height])

  // wire session
  useEffect(() => {
    if (!sessionId || !termRef.current) return
    const term = termRef.current

    let unData: (() => void) | null = null
    let unClosed: (() => void) | null = null

    onLocalData(e => { if (e.id === sessionId) term.write(new Uint8Array(e.data)) })
      .then(fn => { unData = fn })

    onLocalClosed(id => { if (id === sessionId) { setSessionId(null); term.writeln('\r\n\x1b[33m[terminal closed]\x1b[0m') } })
      .then(fn => { unClosed = fn })

    const d1 = term.onData(data => localInput(sessionId, Array.from(new TextEncoder().encode(data))))
    const d2 = term.onResize(({ cols, rows }) => localResize(sessionId, cols, rows))

    const pasteText = (text: string) => {
      if (!text) return
      const data = prepareTerminalPaste(term, text)
      localInput(sessionId, Array.from(new TextEncoder().encode(data)))
        .catch(err => console.warn('[local-terminal] paste input failed', err))
    }
    pasteTextRef.current = pasteText

    return () => {
      if (pasteTextRef.current === pasteText) pasteTextRef.current = () => undefined
      unData?.(); unClosed?.(); d1.dispose(); d2.dispose()
    }
  }, [sessionId])

  const updateSearch = (value: string) => {
    setSearchQuery(value)
    if (value) searchRef.current?.findNext(value, { incremental: true })
    else searchRef.current?.clearDecorations()
  }

  const closeSearch = () => {
    setSearchOpen(false)
    searchRef.current?.clearDecorations()
    requestAnimationFrame(() => termRef.current?.focus())
  }

  return (
    <div style={{ position:'relative', width:'100%', height:'100%', padding:`${terminalSettings.paddingY}px ${terminalSettings.paddingX}px`, background:palette.localBackground, boxSizing:'border-box' }}>
      <TerminalSearchBar
        open={searchOpen}
        value={searchQuery}
        onChange={updateSearch}
        onPrevious={() => searchQuery && searchRef.current?.findPrevious(searchQuery)}
        onNext={() => searchQuery && searchRef.current?.findNext(searchQuery)}
        onClose={closeSearch}
      />
      <div ref={containerRef} style={{ width:'100%', height:'100%' }} />
    </div>
  )
}
